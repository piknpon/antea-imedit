//! Presupuesto global de bytes de decodificación en vuelo.
//!
//! Portado de antea-view. Limitar por número de hilos no basta: 8 hilos × una
//! foto de 50 MP son 1,2 GiB. Cada decodificación reserva sus bytes estimados
//! antes de decodificar y los libera al soltar el [`Permit`]. Una imagen mayor
//! que todo el presupuesto pasa **sola** (se acota a `cap`), así que nunca hay
//! interbloqueo.

use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::Duration;

use crate::cancel::CancelToken;
use crate::error::{CoreError, Result};

/// Presupuesto por defecto: 512 MiB de píxeles decodificándose a la vez.
pub const DEFAULT_BUDGET_BYTES: u64 = 512 << 20;

/// Cada cuánto mira el token un trabajo que espera presupuesto.
const CANCEL_POLL: Duration = Duration::from_millis(20);

#[derive(Debug)]
pub struct ByteBudget {
    cap: u64,
    used: Mutex<u64>,
    cv: Condvar,
}

impl ByteBudget {
    pub fn new(cap: u64) -> Arc<Self> {
        Arc::new(Self {
            cap: cap.max(1),
            used: Mutex::new(0),
            cv: Condvar::new(),
        })
    }

    pub fn cap(&self) -> u64 {
        self.cap
    }

    pub fn in_use(&self) -> u64 {
        *self.lock()
    }

    /// Bloquea hasta que haya sitio para `want` bytes.
    pub fn acquire(self: &Arc<Self>, want: u64) -> Permit {
        let want = want.min(self.cap);
        let mut used = self.lock();
        while *used + want > self.cap {
            used = self.cv.wait(used).unwrap_or_else(|p| p.into_inner());
        }
        *used += want;
        Permit {
            budget: Arc::clone(self),
            bytes: want,
        }
    }

    /// Como [`ByteBudget::acquire`], pero deja de esperar si se cancela `token`
    /// (el usuario cambió de imagen mientras esta esperaba su turno).
    pub fn acquire_cancellable(self: &Arc<Self>, want: u64, token: &CancelToken) -> Result<Permit> {
        let want = want.min(self.cap);
        let mut used = self.lock();
        while *used + want > self.cap {
            if token.is_cancelled() {
                return Err(CoreError::Cancelled);
            }
            used = self
                .cv
                .wait_timeout(used, CANCEL_POLL)
                .map(|(g, _)| g)
                .unwrap_or_else(|p| p.into_inner().0);
        }
        *used += want;
        Ok(Permit {
            budget: Arc::clone(self),
            bytes: want,
        })
    }

    fn lock(&self) -> MutexGuard<'_, u64> {
        self.used.lock().unwrap_or_else(|p| p.into_inner())
    }
}

/// Reserva activa; se libera al soltarse.
#[derive(Debug)]
pub struct Permit {
    budget: Arc<ByteBudget>,
    bytes: u64,
}

impl Permit {
    pub fn bytes(&self) -> u64 {
        self.bytes
    }
}

impl Drop for Permit {
    fn drop(&mut self) {
        let mut used = self.budget.lock();
        *used -= self.bytes;
        drop(used);
        self.budget.cv.notify_all();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn oversized_request_passes_alone() {
        let b = ByteBudget::new(100);
        let p = b.acquire(10_000);
        assert_eq!(p.bytes(), 100);
        assert_eq!(b.in_use(), 100);
        drop(p);
        assert_eq!(b.in_use(), 0);
    }

    #[test]
    fn blocks_until_released() {
        let b = ByteBudget::new(100);
        let p = b.acquire(80);
        let b2 = Arc::clone(&b);
        let h = std::thread::spawn(move || {
            let _q = b2.acquire(50);
            b2.in_use()
        });
        std::thread::sleep(Duration::from_millis(30));
        assert_eq!(b.in_use(), 80, "el segundo espera");
        drop(p);
        assert_eq!(h.join().unwrap(), 50);
        assert_eq!(b.in_use(), 0);
    }

    #[test]
    fn waiting_acquire_can_be_cancelled() {
        let b = ByteBudget::new(100);
        let _held = b.acquire(100);
        let token = CancelToken::new();
        let (b2, t2) = (Arc::clone(&b), token.clone());
        let h = std::thread::spawn(move || b2.acquire_cancellable(10, &t2).map(|p| p.bytes()));
        std::thread::sleep(Duration::from_millis(30));
        token.cancel();
        assert_eq!(h.join().unwrap(), Err(CoreError::Cancelled));
        assert_eq!(b.in_use(), 100);
    }
}
