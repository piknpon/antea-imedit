//! Pool acotado de buffers de píxeles (`Vec<u8>`).
//!
//! Reutiliza los buffers de las transformaciones y la exportación para no pedir
//! decenas de megabytes al asignador en cada operación, pero sin retener RAM
//! indefinidamente:
//!
//! * un buffer mayor que `max_buffer_bytes` **no vuelve** al pool (se suelta);
//! * si al devolver uno se pasa de `max_total_bytes` o `max_buffers`, se sueltan
//!   los más antiguos;
//! * [`BufferPool::trim`] lo vacía (al cerrar una imagen).

use std::fmt;
use std::sync::{Arc, Mutex, MutexGuard};

/// Puerto: de dónde salen los buffers de trabajo.
pub trait BufferPool: Send + Sync + fmt::Debug {
    /// Un buffer de exactamente `len` bytes a cero (reutilizado si hay uno con capacidad).
    fn take(&self, len: usize) -> Vec<u8>;
    /// Devuelve un buffer al pool (o lo suelta si no conviene guardarlo).
    fn give(&self, buf: Vec<u8>);
    /// Suelta todo lo retenido.
    fn trim(&self);
    fn stats(&self) -> PoolStats;
}

/// Toma un buffer del pool y lo devuelve al soltarse.
pub fn take_guarded(pool: &Arc<dyn BufferPool>, len: usize) -> PooledBuf {
    PooledBuf {
        buf: Some(pool.take(len)),
        pool: Arc::clone(pool),
    }
}

/// Buffer prestado por el pool; vuelve a él al soltarse.
pub struct PooledBuf {
    buf: Option<Vec<u8>>,
    pool: Arc<dyn BufferPool>,
}

impl PooledBuf {
    pub fn as_slice(&self) -> &[u8] {
        self.buf.as_deref().unwrap_or_default()
    }

    pub fn as_mut_slice(&mut self) -> &mut [u8] {
        self.buf.as_deref_mut().unwrap_or_default()
    }

    /// Se queda con el buffer (p. ej. para convertirlo en `DecodedImage`); ya no vuelve al pool.
    pub fn detach(mut self) -> Vec<u8> {
        self.buf.take().unwrap_or_default()
    }
}

impl Drop for PooledBuf {
    fn drop(&mut self) {
        if let Some(buf) = self.buf.take() {
            self.pool.give(buf);
        }
    }
}

impl fmt::Debug for PooledBuf {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PooledBuf")
            .field("len", &self.as_slice().len())
            .finish()
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PoolStats {
    /// Peticiones servidas con un buffer reutilizado.
    pub hits: u64,
    /// Peticiones que tuvieron que reservar memoria nueva.
    pub misses: u64,
    pub retained_bytes: usize,
    pub retained_buffers: usize,
    /// Buffers soltados en vez de guardarse (demasiado grandes o por los topes).
    pub discarded: u64,
}

/// Topes del pool.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PoolLimits {
    pub max_total_bytes: usize,
    pub max_buffer_bytes: usize,
    pub max_buffers: usize,
}

impl Default for PoolLimits {
    fn default() -> Self {
        Self {
            max_total_bytes: 256 << 20,
            // ~32 MP en RGBA: lo que pase de aquí es «excepcionalmente grande».
            max_buffer_bytes: 128 << 20,
            max_buffers: 8,
        }
    }
}

#[derive(Debug, Default)]
struct Inner {
    /// Del más antiguo al más reciente.
    free: Vec<Vec<u8>>,
    retained: usize,
    stats: PoolStats,
}

/// Implementación acotada de [`BufferPool`].
#[derive(Debug)]
pub struct BoundedPool {
    limits: PoolLimits,
    inner: Mutex<Inner>,
}

impl BoundedPool {
    pub fn new(limits: PoolLimits) -> Self {
        Self {
            limits,
            inner: Mutex::new(Inner::default()),
        }
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|p| p.into_inner())
    }
}

impl Default for BoundedPool {
    fn default() -> Self {
        Self::new(PoolLimits::default())
    }
}

impl BufferPool for BoundedPool {
    fn take(&self, len: usize) -> Vec<u8> {
        let reused = {
            let mut inner = self.lock();
            // El de menor capacidad que sirva: no gastar uno enorme en algo pequeño.
            let best = inner
                .free
                .iter()
                .enumerate()
                .filter(|(_, b)| b.capacity() >= len)
                .min_by_key(|(_, b)| b.capacity())
                .map(|(i, _)| i);
            match best {
                Some(i) => {
                    let buf = inner.free.remove(i);
                    inner.retained -= buf.capacity();
                    inner.stats.hits += 1;
                    Some(buf)
                }
                None => {
                    inner.stats.misses += 1;
                    None
                }
            }
        };
        match reused {
            Some(mut buf) => {
                buf.clear();
                buf.resize(len, 0); // sin reservar: la capacidad ya alcanza
                buf
            }
            None => vec![0; len],
        }
    }

    fn give(&self, buf: Vec<u8>) {
        let cap = buf.capacity();
        let mut dropped = Vec::new();
        {
            let mut inner = self.lock();
            if cap == 0 {
                return;
            }
            if cap > self.limits.max_buffer_bytes || cap > self.limits.max_total_bytes {
                inner.stats.discarded += 1;
                dropped.push(buf);
            } else {
                inner.retained += cap;
                inner.free.push(buf);
                while inner.retained > self.limits.max_total_bytes
                    || inner.free.len() > self.limits.max_buffers
                {
                    let old = inner.free.remove(0);
                    inner.retained -= old.capacity();
                    inner.stats.discarded += 1;
                    dropped.push(old);
                }
            }
        }
        // Liberar la memoria fuera del candado.
        drop(dropped);
    }

    fn trim(&self) {
        let freed = {
            let mut inner = self.lock();
            inner.retained = 0;
            std::mem::take(&mut inner.free)
        };
        drop(freed);
    }

    fn stats(&self) -> PoolStats {
        let inner = self.lock();
        PoolStats {
            retained_bytes: inner.retained,
            retained_buffers: inner.free.len(),
            ..inner.stats
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pool(total: usize, one: usize, count: usize) -> BoundedPool {
        BoundedPool::new(PoolLimits {
            max_total_bytes: total,
            max_buffer_bytes: one,
            max_buffers: count,
        })
    }

    #[test]
    fn reuses_without_new_allocation() {
        let p = pool(1 << 20, 1 << 20, 4);
        let mut a = p.take(1000);
        a[0] = 9;
        let ptr = a.as_ptr();
        p.give(a);
        let b = p.take(800);
        assert_eq!(b.as_ptr(), ptr, "mismo buffer");
        assert_eq!(b.len(), 800);
        assert!(b.iter().all(|&x| x == 0), "llega a cero");
        let s = p.stats();
        assert_eq!((s.hits, s.misses), (1, 1));
    }

    #[test]
    fn picks_smallest_fitting_buffer() {
        let p = pool(1 << 20, 1 << 20, 4);
        p.give(Vec::with_capacity(10_000));
        p.give(Vec::with_capacity(2_000));
        assert!(p.take(1_500).capacity() < 10_000);
    }

    #[test]
    fn large_buffers_are_not_kept() {
        let p = pool(1 << 20, 1000, 4);
        p.give(vec![0; 5000]);
        let s = p.stats();
        assert_eq!((s.retained_bytes, s.discarded), (0, 1));
    }

    #[test]
    fn total_and_count_limits_drop_oldest() {
        let p = pool(3000, 2000, 2);
        p.give(Vec::with_capacity(1000));
        p.give(Vec::with_capacity(1500));
        p.give(Vec::with_capacity(1200)); // supera los 3000 B y los 2 buffers
        let s = p.stats();
        assert!(s.retained_bytes <= 3000);
        assert!(s.retained_buffers <= 2);
        assert_eq!(s.discarded, 1);
    }

    #[test]
    fn trim_releases_everything() {
        let p = pool(1 << 20, 1 << 20, 4);
        p.give(vec![0; 1000]);
        p.give(vec![0; 2000]);
        p.trim();
        let s = p.stats();
        assert_eq!((s.retained_bytes, s.retained_buffers), (0, 0));
    }

    #[test]
    fn guard_returns_buffer_and_detach_keeps_it() {
        let p: Arc<dyn BufferPool> = Arc::new(BoundedPool::default());
        {
            let mut g = take_guarded(&p, 64);
            g.as_mut_slice()[0] = 1;
        }
        assert_eq!(p.stats().retained_buffers, 1);
        let g = take_guarded(&p, 64);
        let v = g.detach();
        assert_eq!(v.len(), 64);
        assert_eq!(p.stats().retained_buffers, 0);
    }
}
