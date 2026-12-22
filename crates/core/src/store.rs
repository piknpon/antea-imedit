//! Puerto de almacenamiento de imágenes y adaptador de disco.
//!
//! * La E/S va por tokio (`tokio::fs` y su pool de bloqueo); la decodificación y
//!   el redimensionado, por el [`Scheduler`] (rayon). Nunca se bloquea el reactor.
//! * Carga perezosa: [`ImageStore::info`] lee solo la cabecera; la vista previa y
//!   la imagen completa se piden aparte y se guardan en la [`ImageCache`].
//! * Una sola decodificación por archivo y huella aunque la pidan varios a la vez
//!   (*single-flight*).
//! * Recarga perezosa: [`ImageStore::fingerprint`] es barato (un `stat`); quien lo
//!   llama decide cuándo (la UI, al activarse la ventana). Nada de sondeo.
//!
//! Sin decodificación JPEG reducida, la vista previa se obtiene de la imagen
//! completa: no llega antes que ella, pero pesa mucho menos en la GPU.

use std::collections::HashMap;
use std::fmt;
use std::future::Future;
use std::io::BufReader;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use tokio::io::AsyncWriteExt;
use tokio::sync::OnceCell;

use crate::cache::{CacheKey, ImageCache, Variant};
use crate::cancel::CancelToken;
use crate::codec::{DecodeLimits, decode, preview, probe_reader};
use crate::domain::{DecodedImage, Fingerprint, ImageInfo, Size};
use crate::error::{CoreError, Result};
use crate::pool::BufferPool;
use crate::sched::{Priority, Scheduler};

pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// Puerto: lectura y escritura asíncrona de imágenes.
pub trait ImageStore: Send + Sync + fmt::Debug {
    /// Cabecera (formato, dimensiones, orientación) y huella. No decodifica píxeles.
    fn info<'a>(&'a self, path: &'a Path) -> BoxFuture<'a, Result<(ImageInfo, Fingerprint)>>;
    /// Vista previa que cabe en `bounds` (px de dispositivo).
    fn preview<'a>(
        &'a self,
        path: &'a Path,
        bounds: Size,
        prio: Priority,
        token: CancelToken,
    ) -> BoxFuture<'a, Result<Arc<DecodedImage>>>;
    /// Imagen completa, orientada.
    fn full<'a>(
        &'a self,
        path: &'a Path,
        prio: Priority,
        token: CancelToken,
    ) -> BoxFuture<'a, Result<Arc<DecodedImage>>>;
    /// Huella actual del archivo (para la recarga perezosa).
    fn fingerprint<'a>(&'a self, path: &'a Path) -> BoxFuture<'a, Result<Fingerprint>>;
    /// Olvida lo cacheado de `path` (tras detectar que cambió).
    fn invalidate(&self, path: &Path);
    /// Escribe `bytes` en `path` de forma atómica (temporal en la misma carpeta + rename).
    fn write_atomic<'a>(&'a self, path: &'a Path, bytes: Vec<u8>) -> BoxFuture<'a, Result<()>>;
}

type Flight = Arc<OnceCell<Arc<DecodedImage>>>;

/// Adaptador de disco de [`ImageStore`].
pub struct FsImageStore {
    sched: Arc<Scheduler>,
    cache: Arc<dyn ImageCache>,
    pool: Arc<dyn BufferPool>,
    limits: DecodeLimits,
    in_flight: Mutex<HashMap<CacheKey, Flight>>,
}

impl fmt::Debug for FsImageStore {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FsImageStore")
            .field("sched", &self.sched)
            .field("cache", &self.cache.stats())
            .finish()
    }
}

impl FsImageStore {
    pub fn new(
        sched: Arc<Scheduler>,
        cache: Arc<dyn ImageCache>,
        pool: Arc<dyn BufferPool>,
        limits: DecodeLimits,
    ) -> Self {
        Self {
            sched,
            cache,
            pool,
            limits,
            in_flight: Mutex::new(HashMap::new()),
        }
    }

    fn flights(&self) -> MutexGuard<'_, HashMap<CacheKey, Flight>> {
        self.in_flight.lock().unwrap_or_else(|p| p.into_inner())
    }

    async fn stat(path: &Path) -> Result<Fingerprint> {
        let md = tokio::fs::metadata(path)
            .await
            .map_err(|e| CoreError::io(path, &e))?;
        if !md.is_file() {
            return Err(CoreError::NotAFile(path.to_path_buf()));
        }
        Ok(Fingerprint::from_metadata(&md))
    }

    async fn load_full(&self, path: &Path, prio: Priority, token: CancelToken) -> Result<Arc<DecodedImage>> {
        let fingerprint = Self::stat(path).await?;
        let key = CacheKey {
            path: path.to_path_buf(),
            fingerprint,
            variant: Variant::Full,
        };
        if let Some(img) = self.cache.get(&key) {
            return Ok(img);
        }
        let flight = Arc::clone(self.flights().entry(key.clone()).or_default());
        // Si el que decodifica se cancela, otro de los que esperan toma el relevo
        // (`get_or_try_init` no guarda los errores).
        let result = flight
            .get_or_try_init(|| async {
                token.check()?;
                let bytes = tokio::fs::read(path).await.map_err(|e| CoreError::io(path, &e))?;
                token.check()?;
                let limits = self.limits.clone();
                let owned = path.to_path_buf();
                let img = self
                    .sched
                    .run(prio, token.clone(), move |ctx| {
                        decode(&owned, &bytes, &limits, ctx.token())
                    })
                    .await?;
                let img = Arc::new(img);
                self.cache.insert(key.clone(), Arc::clone(&img));
                Ok::<_, CoreError>(img)
            })
            .await
            .map(Arc::clone);
        if result.is_ok() {
            let mut flights = self.flights();
            if flights.get(&key).is_some_and(|f| Arc::ptr_eq(f, &flight)) {
                flights.remove(&key);
            }
        }
        result
    }
}

static TMP_SEQ: AtomicU64 = AtomicU64::new(0);

fn temp_path_for(path: &Path) -> Result<PathBuf> {
    let name = path.file_name().ok_or_else(|| {
        CoreError::InvalidArgument(format!("ruta sin nombre de archivo: {}", path.display()))
    })?;
    let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp = format!(
        ".{}.imedit-{}-{seq}.tmp",
        name.to_string_lossy(),
        std::process::id()
    );
    Ok(path.with_file_name(tmp))
}

async fn write_then_rename(tmp: &Path, path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let mut file = tokio::fs::File::create(tmp).await?;
    file.write_all(bytes).await?;
    file.sync_all().await?;
    drop(file);
    tokio::fs::rename(tmp, path).await
}

impl ImageStore for FsImageStore {
    fn info<'a>(&'a self, path: &'a Path) -> BoxFuture<'a, Result<(ImageInfo, Fingerprint)>> {
        Box::pin(async move {
            let fingerprint = Self::stat(path).await?;
            let owned = path.to_path_buf();
            let info = tokio::task::spawn_blocking(move || {
                let file = std::fs::File::open(&owned).map_err(|e| CoreError::io(&owned, &e))?;
                probe_reader(&owned, BufReader::with_capacity(64 * 1024, file), fingerprint.len)
            })
            .await
            .map_err(|e| CoreError::Internal(format!("lectura de cabecera: {e}")))??;
            Ok((info, fingerprint))
        })
    }

    fn preview<'a>(
        &'a self,
        path: &'a Path,
        bounds: Size,
        prio: Priority,
        token: CancelToken,
    ) -> BoxFuture<'a, Result<Arc<DecodedImage>>> {
        Box::pin(async move {
            let full = self.load_full(path, prio, token.clone()).await?;
            let fingerprint = Self::stat(path).await?;
            let key = CacheKey {
                path: path.to_path_buf(),
                fingerprint,
                variant: Variant::Preview(bounds),
            };
            if let Some(img) = self.cache.get(&key) {
                return Ok(img);
            }
            let pool = Arc::clone(&self.pool);
            let source = Arc::clone(&full);
            let img = self
                .sched
                .run(prio, token, move |ctx| {
                    ctx.check()?;
                    preview(&source, bounds, pool.as_ref())
                })
                .await?;
            // Si cabe sin reducir es el mismo `Arc` que la completa: no se guarda dos veces.
            if !Arc::ptr_eq(&img, &full) {
                self.cache.insert(key, Arc::clone(&img));
            }
            Ok(img)
        })
    }

    fn full<'a>(
        &'a self,
        path: &'a Path,
        prio: Priority,
        token: CancelToken,
    ) -> BoxFuture<'a, Result<Arc<DecodedImage>>> {
        Box::pin(self.load_full(path, prio, token))
    }

    fn fingerprint<'a>(&'a self, path: &'a Path) -> BoxFuture<'a, Result<Fingerprint>> {
        Box::pin(Self::stat(path))
    }

    fn invalidate(&self, path: &Path) {
        self.cache.remove_path(path);
        self.flights().retain(|k, _| k.path != path);
    }

    fn write_atomic<'a>(&'a self, path: &'a Path, bytes: Vec<u8>) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            let tmp = temp_path_for(path)?;
            if let Err(e) = write_then_rename(&tmp, path, &bytes).await {
                // No dejar el temporal a medias.
                let _ = tokio::fs::remove_file(&tmp).await;
                return Err(CoreError::io(path, &e));
            }
            self.invalidate(path);
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cache::LruBytes;
    use crate::pool::BoundedPool;
    use image::{ImageEncoder, Rgb, RgbImage};

    fn png(w: u32, h: u32, v: u8) -> Vec<u8> {
        let img = RgbImage::from_pixel(w, h, Rgb([v, v, v]));
        let mut out = Vec::new();
        image::codecs::png::PngEncoder::new(&mut out)
            .write_image(img.as_raw(), w, h, image::ExtendedColorType::Rgb8)
            .unwrap();
        out
    }

    fn store() -> (FsImageStore, Arc<Scheduler>, Arc<LruBytes>) {
        let sched = Arc::new(Scheduler::new(2));
        let cache = Arc::new(LruBytes::new(64 << 20));
        let s = FsImageStore::new(
            Arc::clone(&sched),
            Arc::clone(&cache) as Arc<dyn ImageCache>,
            Arc::new(BoundedPool::default()),
            DecodeLimits::default(),
        );
        (s, sched, cache)
    }

    #[tokio::test]
    async fn info_reads_header_without_decoding() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.png");
        std::fs::write(&path, png(300, 200, 1)).unwrap();
        let (s, sched, _) = store();
        let (info, fp) = s.info(&path).await.unwrap();
        assert_eq!(info.size, Size::new(300, 200));
        assert_eq!(fp.len, info.file_len);
        let st = sched.stats();
        assert!(!st.started && st.executed == 0, "sin decodificar: {st:?}");
    }

    #[tokio::test]
    async fn concurrent_full_loads_decode_once() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.png");
        std::fs::write(&path, png(256, 256, 9)).unwrap();
        let (s, sched, _) = store();
        let (a, b) = tokio::join!(
            s.full(&path, Priority::Visible, CancelToken::new()),
            s.full(&path, Priority::Visible, CancelToken::new())
        );
        let (a, b) = (a.unwrap(), b.unwrap());
        assert!(Arc::ptr_eq(&a, &b), "la misma imagen, sin duplicar");
        assert_eq!(sched.stats().executed, 1);
        // La tercera sale de la caché.
        let c = s
            .full(&path, Priority::Visible, CancelToken::new())
            .await
            .unwrap();
        assert!(Arc::ptr_eq(&a, &c));
        assert_eq!(sched.stats().executed, 1);
    }

    #[tokio::test]
    async fn preview_is_smaller_and_cached() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.png");
        std::fs::write(&path, png(400, 200, 3)).unwrap();
        let (s, _, cache) = store();
        let bounds = Size::new(100, 100);
        let p = s
            .preview(&path, bounds, Priority::Visible, CancelToken::new())
            .await
            .unwrap();
        assert_eq!(p.size(), Size::new(100, 50));
        let again = s
            .preview(&path, bounds, Priority::Visible, CancelToken::new())
            .await
            .unwrap();
        assert!(Arc::ptr_eq(&p, &again));
        assert_eq!(cache.stats().entries, 2, "completa + vista previa");
        // Si la imagen ya cabe, la vista previa es la completa (una sola entrada).
        let small = dir.path().join("b.png");
        std::fs::write(&small, png(20, 10, 3)).unwrap();
        let full = s
            .full(&small, Priority::Visible, CancelToken::new())
            .await
            .unwrap();
        let pv = s
            .preview(&small, bounds, Priority::Visible, CancelToken::new())
            .await
            .unwrap();
        assert!(Arc::ptr_eq(&full, &pv));
        assert_eq!(cache.stats().entries, 3);
    }

    #[tokio::test]
    async fn cancelled_load_does_not_decode() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.png");
        std::fs::write(&path, png(64, 64, 3)).unwrap();
        let (s, sched, _) = store();
        let t = CancelToken::new();
        t.cancel();
        let r = s.full(&path, Priority::Visible, t).await;
        assert_eq!(r.unwrap_err(), CoreError::Cancelled);
        assert_eq!(sched.stats().executed, 0);
        // Otro intento sin cancelar funciona (el error no se guardó).
        assert!(s.full(&path, Priority::Visible, CancelToken::new()).await.is_ok());
    }

    #[tokio::test]
    async fn fingerprint_changes_when_file_changes() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.png");
        std::fs::write(&path, png(10, 10, 1)).unwrap();
        let (s, _, _) = store();
        let before = s.fingerprint(&path).await.unwrap();
        std::fs::write(&path, png(20, 10, 1)).unwrap();
        assert_ne!(s.fingerprint(&path).await.unwrap(), before);
    }

    #[tokio::test]
    async fn write_atomic_replaces_and_invalidates() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.png");
        std::fs::write(&path, png(10, 10, 1)).unwrap();
        let (s, _, cache) = store();
        s.full(&path, Priority::Visible, CancelToken::new())
            .await
            .unwrap();
        s.write_atomic(&path, png(30, 30, 2)).await.unwrap();
        assert_eq!(cache.stats().entries, 0);
        let img = s
            .full(&path, Priority::Visible, CancelToken::new())
            .await
            .unwrap();
        assert_eq!(img.size(), Size::new(30, 30));
        let leftovers = std::fs::read_dir(dir.path()).unwrap().count();
        assert_eq!(leftovers, 1, "sin temporales");
    }

    #[tokio::test]
    async fn failed_write_leaves_no_temp_file() {
        let dir = tempfile::tempdir().unwrap();
        // Destino que es una carpeta no vacía: el rename falla.
        let target = dir.path().join("destino");
        std::fs::create_dir(&target).unwrap();
        std::fs::write(target.join("x"), b"x").unwrap();
        let (s, _, _) = store();
        assert!(s.write_atomic(&target, vec![1, 2, 3]).await.is_err());
        let names: Vec<_> = std::fs::read_dir(dir.path())
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        assert_eq!(names, vec![std::ffi::OsString::from("destino")]);
    }

    #[tokio::test]
    async fn errors_for_missing_and_directories() {
        let dir = tempfile::tempdir().unwrap();
        let (s, _, _) = store();
        let missing = dir.path().join("no.png");
        assert!(matches!(s.info(&missing).await, Err(CoreError::NotFound(_))));
        assert!(matches!(s.info(dir.path()).await, Err(CoreError::NotAFile(_))));
    }
}
