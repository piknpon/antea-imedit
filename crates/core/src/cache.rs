//! Caché LRU de imágenes decodificadas, limitada por **bytes** (no por número).
//!
//! Los valores son `Arc<DecodedImage>`: la caché y quien la usa comparten el
//! mismo bitmap; desalojar una entrada no libera la imagen mientras alguien la use.

use std::collections::{BTreeMap, HashMap};
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};

use crate::domain::{DecodedImage, Fingerprint, Size};

/// Qué versión de la imagen se guarda.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Variant {
    /// Vista previa ajustada a esta caja (px de dispositivo).
    Preview(Size),
    /// Resolución completa (orientada).
    Full,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct CacheKey {
    pub path: PathBuf,
    pub fingerprint: Fingerprint,
    pub variant: Variant,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CacheStats {
    pub hits: u64,
    pub misses: u64,
    pub entries: usize,
    pub bytes: usize,
    pub capacity: usize,
    pub evictions: u64,
}

/// Puerto de la caché de imágenes.
pub trait ImageCache: Send + Sync + fmt::Debug {
    fn get(&self, key: &CacheKey) -> Option<Arc<DecodedImage>>;
    /// Guarda `img`; devuelve `false` si no cabe (mayor que toda la capacidad).
    fn insert(&self, key: CacheKey, img: Arc<DecodedImage>) -> bool;
    fn remove(&self, key: &CacheKey) -> Option<Arc<DecodedImage>>;
    /// Invalida todas las versiones de un archivo (recarga perezosa).
    fn remove_path(&self, path: &Path);
    fn clear(&self);
    fn stats(&self) -> CacheStats;
}

#[derive(Debug)]
struct Entry {
    img: Arc<DecodedImage>,
    tick: u64,
}

#[derive(Debug, Default)]
struct Inner {
    map: HashMap<CacheKey, Entry>,
    /// Orden de uso: tick → clave (el menor es el menos usado).
    order: BTreeMap<u64, CacheKey>,
    next_tick: u64,
    bytes: usize,
    hits: u64,
    misses: u64,
    evictions: u64,
}

impl Inner {
    fn touch(&mut self, key: &CacheKey) {
        let tick = self.next_tick;
        self.next_tick += 1;
        if let Some(e) = self.map.get_mut(key) {
            let old = std::mem::replace(&mut e.tick, tick);
            if let Some(k) = self.order.remove(&old) {
                self.order.insert(tick, k);
            }
        }
    }

    fn take(&mut self, key: &CacheKey) -> Option<Arc<DecodedImage>> {
        let e = self.map.remove(key)?;
        self.order.remove(&e.tick);
        self.bytes -= e.img.byte_len();
        Some(e.img)
    }
}

/// Implementación LRU por bytes ([`ImageCache`]).
#[derive(Debug)]
pub struct LruBytes {
    capacity: usize,
    inner: Mutex<Inner>,
}

impl LruBytes {
    pub fn new(capacity_bytes: usize) -> Self {
        Self {
            capacity: capacity_bytes,
            inner: Mutex::new(Inner::default()),
        }
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|p| p.into_inner())
    }
}

impl ImageCache for LruBytes {
    fn get(&self, key: &CacheKey) -> Option<Arc<DecodedImage>> {
        let mut inner = self.lock();
        match inner.map.get(key).map(|e| Arc::clone(&e.img)) {
            Some(img) => {
                inner.hits += 1;
                inner.touch(key);
                Some(img)
            }
            None => {
                inner.misses += 1;
                None
            }
        }
    }

    fn insert(&self, key: CacheKey, img: Arc<DecodedImage>) -> bool {
        let size = img.byte_len();
        if size > self.capacity {
            return false;
        }
        let mut evicted = Vec::new();
        {
            let mut inner = self.lock();
            if let Some(old) = inner.take(&key) {
                evicted.push(old);
            }
            while inner.bytes + size > self.capacity {
                let Some((_, lru)) = inner.order.pop_first() else {
                    break;
                };
                if let Some(e) = inner.map.remove(&lru) {
                    inner.bytes -= e.img.byte_len();
                    inner.evictions += 1;
                    evicted.push(e.img);
                }
            }
            let tick = inner.next_tick;
            inner.next_tick += 1;
            inner.order.insert(tick, key.clone());
            inner.map.insert(key, Entry { img, tick });
            inner.bytes += size;
        }
        // Si éramos el último dueño, la memoria se libera fuera del candado.
        drop(evicted);
        true
    }

    fn remove(&self, key: &CacheKey) -> Option<Arc<DecodedImage>> {
        self.lock().take(key)
    }

    fn remove_path(&self, path: &Path) {
        let removed: Vec<_> = {
            let mut inner = self.lock();
            let keys: Vec<CacheKey> = inner.map.keys().filter(|k| k.path == path).cloned().collect();
            keys.iter().filter_map(|k| inner.take(k)).collect()
        };
        drop(removed);
    }

    fn clear(&self) {
        let removed = {
            let mut inner = self.lock();
            inner.order.clear();
            inner.bytes = 0;
            std::mem::take(&mut inner.map)
        };
        drop(removed);
    }

    fn stats(&self) -> CacheStats {
        let inner = self.lock();
        CacheStats {
            hits: inner.hits,
            misses: inner.misses,
            entries: inner.map.len(),
            bytes: inner.bytes,
            capacity: self.capacity,
            evictions: inner.evictions,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::PixelFormat;

    /// Imagen de `bytes` bytes (RGBA de 1 px de alto).
    fn img(bytes: usize) -> Arc<DecodedImage> {
        let w = (bytes / 4) as u32;
        Arc::new(DecodedImage::new(Size::new(w, 1), PixelFormat::Rgba8, vec![0; bytes]).unwrap())
    }

    fn key(name: &str, variant: Variant) -> CacheKey {
        CacheKey {
            path: PathBuf::from(name),
            fingerprint: Fingerprint::default(),
            variant,
        }
    }

    #[test]
    fn evicts_by_bytes_in_lru_order() {
        let c = LruBytes::new(1000);
        assert!(c.insert(key("a", Variant::Full), img(400)));
        assert!(c.insert(key("b", Variant::Full), img(400)));
        assert!(c.insert(key("c", Variant::Full), img(400))); // desaloja «a»
        assert!(c.get(&key("a", Variant::Full)).is_none());
        assert!(c.get(&key("b", Variant::Full)).is_some());
        let s = c.stats();
        assert_eq!((s.entries, s.bytes, s.evictions), (2, 800, 1));
    }

    #[test]
    fn get_refreshes_position() {
        let c = LruBytes::new(1000);
        c.insert(key("a", Variant::Full), img(400));
        c.insert(key("b", Variant::Full), img(400));
        c.get(&key("a", Variant::Full)); // «a» pasa a ser la más reciente
        c.insert(key("c", Variant::Full), img(400)); // desaloja «b»
        assert!(c.get(&key("a", Variant::Full)).is_some());
        assert!(c.get(&key("b", Variant::Full)).is_none());
    }

    #[test]
    fn too_large_value_is_not_stored() {
        let c = LruBytes::new(100);
        c.insert(key("a", Variant::Full), img(40));
        assert!(!c.insert(key("big", Variant::Full), img(400)));
        assert!(c.get(&key("a", Variant::Full)).is_some(), "no desaloja nada");
    }

    #[test]
    fn evicted_arc_stays_alive_while_used() {
        let c = LruBytes::new(500);
        c.insert(key("a", Variant::Full), img(400));
        let held = c.get(&key("a", Variant::Full)).unwrap();
        c.insert(key("b", Variant::Full), img(400));
        assert!(c.get(&key("a", Variant::Full)).is_none());
        assert_eq!(held.byte_len(), 400, "quien la usa la conserva");
        assert_eq!(Arc::strong_count(&held), 1);
    }

    #[test]
    fn replacing_a_key_adjusts_bytes() {
        let c = LruBytes::new(1000);
        c.insert(key("a", Variant::Full), img(400));
        c.insert(key("a", Variant::Full), img(200));
        let s = c.stats();
        assert_eq!((s.entries, s.bytes), (1, 200));
    }

    #[test]
    fn remove_path_drops_all_variants() {
        let c = LruBytes::new(10_000);
        c.insert(key("a", Variant::Full), img(400));
        c.insert(key("a", Variant::Preview(Size::new(10, 10))), img(40));
        c.insert(key("b", Variant::Full), img(400));
        c.remove_path(Path::new("a"));
        let s = c.stats();
        assert_eq!((s.entries, s.bytes), (1, 400));
        c.clear();
        assert_eq!(c.stats().bytes, 0);
    }

    #[test]
    fn hit_and_miss_counters() {
        let c = LruBytes::new(1000);
        c.insert(key("a", Variant::Full), img(4));
        c.get(&key("a", Variant::Full));
        c.get(&key("z", Variant::Full));
        let s = c.stats();
        assert_eq!((s.hits, s.misses), (1, 1));
    }
}
