//! Token de cancelación propio (sin `tokio-util`).
//!
//! Se usa para abandonar el trabajo pendiente cuando el usuario cambia de imagen
//! rápido. Los hijos se cancelan con su padre; soltar un [`DropGuard`] cancela.

use std::pin::pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, Weak};

use tokio::sync::Notify;

use crate::error::{CoreError, Result};

#[derive(Debug, Default)]
struct Inner {
    cancelled: AtomicBool,
    notify: Notify,
    children: Mutex<Vec<Weak<Inner>>>,
}

impl Inner {
    fn cancel(&self) {
        if self.cancelled.swap(true, Ordering::AcqRel) {
            return; // ya estaba cancelado (y sus hijos también)
        }
        self.notify.notify_waiters();
        let children = std::mem::take(&mut *self.children.lock().unwrap_or_else(|p| p.into_inner()));
        for child in children.iter().filter_map(Weak::upgrade) {
            child.cancel();
        }
    }
}

/// Token clonable (todos los clones comparten estado).
#[derive(Debug, Clone, Default)]
pub struct CancelToken {
    inner: Arc<Inner>,
}

impl CancelToken {
    pub fn new() -> Self {
        Self::default()
    }

    /// Cancela este token y todos sus descendientes. Idempotente.
    pub fn cancel(&self) {
        self.inner.cancel();
    }

    pub fn is_cancelled(&self) -> bool {
        self.inner.cancelled.load(Ordering::Acquire)
    }

    /// `Err(CoreError::Cancelled)` si está cancelado: para comprobar entre fases caras.
    pub fn check(&self) -> Result<()> {
        if self.is_cancelled() {
            Err(CoreError::Cancelled)
        } else {
            Ok(())
        }
    }

    /// Espera a que se cancele. Sin carreras: se registra en `Notify` **antes**
    /// de mirar la bandera, así que una cancelación entre medias no se pierde.
    pub async fn cancelled(&self) {
        loop {
            let mut notified = pin!(self.inner.notify.notified());
            notified.as_mut().enable();
            if self.is_cancelled() {
                return;
            }
            notified.await;
        }
    }

    /// Token hijo: se cancela cuando se cancela este, pero cancelarlo no afecta al padre.
    pub fn child(&self) -> CancelToken {
        let child = CancelToken::new();
        {
            let mut children = self.inner.children.lock().unwrap_or_else(|p| p.into_inner());
            // El padre puede haberse cancelado mientras esperábamos el cerrojo.
            if !self.is_cancelled() {
                children.retain(|w| w.strong_count() > 0);
                children.push(Arc::downgrade(&child.inner));
                return child;
            }
        }
        child.cancel();
        child
    }

    /// Guarda que cancela el token al soltarse («soltar el `Request` cancela»).
    pub fn drop_guard(self) -> DropGuard {
        DropGuard { token: Some(self) }
    }
}

/// Cancela su token al soltarse, salvo que se desarme con [`DropGuard::disarm`].
#[derive(Debug)]
pub struct DropGuard {
    token: Option<CancelToken>,
}

impl DropGuard {
    /// Devuelve el token sin cancelarlo.
    pub fn disarm(mut self) -> CancelToken {
        self.token.take().unwrap_or_default()
    }
}

impl Drop for DropGuard {
    fn drop(&mut self) {
        if let Some(token) = self.token.take() {
            token.cancel();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[tokio::test]
    async fn cancel_before_waiting() {
        let t = CancelToken::new();
        t.cancel();
        assert!(t.is_cancelled());
        assert_eq!(t.check(), Err(CoreError::Cancelled));
        t.cancelled().await; // vuelve enseguida
    }

    #[tokio::test]
    async fn cancel_while_waiting() {
        let t = CancelToken::new();
        let waiter = tokio::spawn({
            let t = t.clone();
            async move { t.cancelled().await }
        });
        tokio::task::yield_now().await;
        t.cancel();
        tokio::time::timeout(Duration::from_secs(1), waiter)
            .await
            .expect("debió despertar")
            .unwrap();
    }

    #[tokio::test]
    async fn child_is_cancelled_by_parent_not_the_reverse() {
        let parent = CancelToken::new();
        let child = parent.child();
        let grandchild = child.child();
        let sibling = parent.child();
        sibling.cancel();
        assert!(!parent.is_cancelled());
        assert!(!child.is_cancelled());
        parent.cancel();
        assert!(child.is_cancelled());
        assert!(grandchild.is_cancelled());
        grandchild.cancelled().await;
        // Hijo de un padre ya cancelado: nace cancelado.
        assert!(parent.child().is_cancelled());
    }

    #[test]
    fn drop_guard_cancels_and_disarm_does_not() {
        let t = CancelToken::new();
        drop(t.clone().drop_guard());
        assert!(t.is_cancelled());

        let t = CancelToken::new();
        let back = t.clone().drop_guard().disarm();
        assert!(!t.is_cancelled());
        assert!(!back.is_cancelled());
    }

    #[test]
    fn dead_children_are_pruned() {
        let parent = CancelToken::new();
        for _ in 0..100 {
            drop(parent.child());
        }
        let len = parent.inner.children.lock().unwrap().len();
        assert!(len <= 1, "{len}");
    }

    #[tokio::test(flavor = "current_thread", start_paused = true)]
    async fn select_ends_long_task_on_cancel() {
        let t = CancelToken::new();
        let canceller = t.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(10)).await;
            canceller.cancel();
        });
        let finished = tokio::select! {
            _ = t.cancelled() => false,
            _ = tokio::time::sleep(Duration::from_secs(3600)) => true,
        };
        assert!(!finished, "la cancelación debió ganar");
    }
}
