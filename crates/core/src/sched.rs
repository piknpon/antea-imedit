//! Planificador de trabajo CPU-bound (decodificar, redimensionar, rasterizar, codificar).
//!
//! Portado de antea-view (`antea-core/src/sched.rs`), reducido:
//!
//! * Pool rayon **propio** y **perezoso**: no se crea ningún hilo hasta el primer
//!   trabajo (`imedit info` nunca arranca hilos de decodificación).
//! * Cola con prioridad `Visible > Prefetch`; dentro de la misma prioridad, **el
//!   más reciente primero** (LIFO): si el usuario cambia de imagen rápido, la que
//!   mira ahora adelanta a la de hace 200 ms.
//! * Cancelación: soltar el receptor, cancelar el [`CancelToken`] del trabajo o
//!   cerrar el planificador descarta lo que no ha empezado; lo que está en curso
//!   lo comprueba entre fases con [`JobCtx::check`].
//! * Los pánicos dentro de un trabajo se convierten en error, no tumban hilos.
//! * Nada bloquea el reactor de tokio: se encola y se espera un `oneshot`.

use std::cmp::Ordering;
use std::collections::BinaryHeap;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering as AO};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::Duration;

use tokio::sync::{Notify, oneshot};

use crate::cancel::CancelToken;
use crate::error::{CoreError, Result};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub enum Priority {
    /// Vista previa de la siguiente imagen, trabajo especulativo.
    Prefetch = 0,
    /// Lo que el usuario está mirando o acaba de pedir (también exportar).
    #[default]
    Visible = 1,
}

/// Contexto que recibe cada trabajo.
pub struct JobCtx<'a> {
    closed: &'a dyn Fn() -> bool,
    token: &'a CancelToken,
    shutdown: &'a AtomicBool,
}

impl JobCtx<'_> {
    /// `true` si nadie espera ya el resultado, se canceló su token o el
    /// planificador se está cerrando.
    pub fn is_cancelled(&self) -> bool {
        (self.closed)() || self.token.is_cancelled() || self.shutdown.load(AO::Relaxed)
    }

    /// Para llamar antes de cada fase cara.
    pub fn check(&self) -> Result<()> {
        if self.is_cancelled() {
            Err(CoreError::Cancelled)
        } else {
            Ok(())
        }
    }

    /// El token del trabajo (para pasarlo a funciones que no conocen `JobCtx`).
    pub fn token(&self) -> &CancelToken {
        self.token
    }
}

impl std::fmt::Debug for JobCtx<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("JobCtx")
            .field("cancelled", &self.is_cancelled())
            .finish()
    }
}

type Task = Box<dyn FnOnce() + Send>;

struct Job {
    prio: Priority,
    seq: u64,
    task: Task,
}

impl PartialEq for Job {
    fn eq(&self, o: &Self) -> bool {
        self.prio == o.prio && self.seq == o.seq
    }
}
impl Eq for Job {}
impl PartialOrd for Job {
    fn partial_cmp(&self, o: &Self) -> Option<Ordering> {
        Some(self.cmp(o))
    }
}
impl Ord for Job {
    fn cmp(&self, o: &Self) -> Ordering {
        // BinaryHeap es de máximos: mayor prioridad y luego mayor seq (más nuevo).
        self.prio.cmp(&o.prio).then(self.seq.cmp(&o.seq))
    }
}

#[derive(Default)]
struct State {
    queue: Mutex<BinaryHeap<Job>>,
    seq: AtomicU64,
    /// Trabajos encolados + en ejecución.
    in_flight: AtomicUsize,
    idle: Notify,
    shutdown: AtomicBool,
    executed: AtomicU64,
    skipped: AtomicU64,
}

/// Estadísticas del planificador.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SchedStats {
    pub workers: usize,
    pub started: bool,
    pub queued: usize,
    pub in_flight: usize,
    pub executed: u64,
    /// Trabajos descartados sin ejecutarse (cancelados antes de empezar).
    pub skipped: u64,
}

pub struct Scheduler {
    workers: usize,
    pool: OnceLock<rayon::ThreadPool>,
    state: Arc<State>,
}

impl std::fmt::Debug for Scheduler {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Scheduler")
            .field("workers", &self.workers)
            .field("started", &self.pool.get().is_some())
            .field("in_flight", &self.state.in_flight.load(AO::Relaxed))
            .finish()
    }
}

impl Scheduler {
    pub fn new(workers: usize) -> Self {
        Self {
            workers: workers.max(1),
            pool: OnceLock::new(),
            state: Arc::new(State::default()),
        }
    }

    /// Hilos por defecto: núcleos − 1 (deja uno a la GUI), entre 1 y 8.
    pub fn default_workers() -> usize {
        std::thread::available_parallelism()
            .map_or(1, |n| n.get().saturating_sub(1))
            .clamp(1, 8)
    }

    fn pool(&self) -> Result<&rayon::ThreadPool> {
        if let Some(p) = self.pool.get() {
            return Ok(p);
        }
        let p = rayon::ThreadPoolBuilder::new()
            .num_threads(self.workers)
            .thread_name(|i| format!("imedit-work-{i}"))
            .build()
            .map_err(|e| CoreError::Internal(format!("pool de hilos: {e}")))?;
        // Si otro hilo ganó la carrera, el nuestro se descarta (sin trabajos aún).
        Ok(self.pool.get_or_init(|| p))
    }

    /// Encola `f` y devuelve un receptor. Soltar el receptor o cancelar `token`
    /// descarta el trabajo si aún no empezó.
    pub fn submit<T, F>(
        &self,
        prio: Priority,
        token: CancelToken,
        f: F,
    ) -> Result<oneshot::Receiver<Result<T>>>
    where
        T: Send + 'static,
        F: FnOnce(&JobCtx<'_>) -> Result<T> + Send + 'static,
    {
        if self.state.shutdown.load(AO::Acquire) {
            return Err(CoreError::ShutDown);
        }
        let pool = self.pool()?;
        let (tx, rx) = oneshot::channel::<Result<T>>();
        let st = Arc::clone(&self.state);
        let task: Task = Box::new(move || {
            if tx.is_closed() || token.is_cancelled() || st.shutdown.load(AO::Relaxed) {
                st.skipped.fetch_add(1, AO::Relaxed);
                let _ = tx.send(Err(CoreError::Cancelled));
                return;
            }
            let ctx = JobCtx {
                closed: &|| tx.is_closed(),
                token: &token,
                shutdown: &st.shutdown,
            };
            let out = catch_unwind(AssertUnwindSafe(|| f(&ctx)))
                .unwrap_or_else(|_| Err(CoreError::Internal("pánico en un trabajo".into())));
            st.executed.fetch_add(1, AO::Relaxed);
            let _ = tx.send(out);
        });
        if !self.push(pool, prio, task) {
            return Err(CoreError::ShutDown);
        }
        Ok(rx)
    }

    /// Como [`Scheduler::submit`], esperando el resultado (sin bloquear el reactor).
    pub async fn run<T, F>(&self, prio: Priority, token: CancelToken, f: F) -> Result<T>
    where
        T: Send + 'static,
        F: FnOnce(&JobCtx<'_>) -> Result<T> + Send + 'static,
    {
        let rx = self.submit(prio, token, f)?;
        rx.await.unwrap_or(Err(CoreError::Cancelled))
    }

    fn push(&self, pool: &rayon::ThreadPool, prio: Priority, task: Task) -> bool {
        let seq = self.state.seq.fetch_add(1, AO::Relaxed);
        {
            // Comprobar `shutdown` bajo el mismo candado que `begin_shutdown`
            // evita encolar después de que `wait_idle` observe `in_flight == 0`.
            let mut q = lock(&self.state.queue);
            if self.state.shutdown.load(AO::Acquire) {
                return false;
            }
            self.state.in_flight.fetch_add(1, AO::AcqRel);
            q.push(Job { prio, seq, task });
        }
        // Cada `spawn` saca el trabajo más prioritario en ese momento, que no
        // tiene por qué ser el que acabamos de meter.
        let st = Arc::clone(&self.state);
        pool.spawn(move || {
            let job = lock(&st.queue).pop();
            if let Some(job) = job {
                (job.task)();
            }
            if st.in_flight.fetch_sub(1, AO::AcqRel) == 1 {
                st.idle.notify_waiters();
            }
        });
        true
    }

    pub fn stats(&self) -> SchedStats {
        SchedStats {
            workers: self.workers,
            started: self.pool.get().is_some(),
            queued: lock(&self.state.queue).len(),
            in_flight: self.state.in_flight.load(AO::Relaxed),
            executed: self.state.executed.load(AO::Relaxed),
            skipped: self.state.skipped.load(AO::Relaxed),
        }
    }

    /// Rechaza trabajos nuevos, descarta los encolados y espera (hasta `timeout`)
    /// a que terminen los que están en ejecución. `true` si quedó inactivo a tiempo.
    pub async fn shutdown(&self, timeout: Duration) -> bool {
        self.begin_shutdown();
        self.wait_idle(timeout).await
    }

    /// Parte síncrona del cierre: marca, rechaza nuevos y descarta encolados.
    pub fn begin_shutdown(&self) {
        // Soltar los trabajos fuera del candado cierra sus `oneshot::Sender`
        // (los que esperan reciben `Cancelled` al instante).
        let dropped: Vec<Job> = {
            let mut q = lock(&self.state.queue);
            self.state.shutdown.store(true, AO::Release);
            q.drain().collect()
        };
        drop(dropped);
    }

    /// Espera a que no quede ningún trabajo en ejecución.
    pub async fn wait_idle(&self, timeout: Duration) -> bool {
        let wait = async {
            loop {
                let mut notified = std::pin::pin!(self.state.idle.notified());
                notified.as_mut().enable();
                if self.state.in_flight.load(AO::Acquire) == 0 {
                    return;
                }
                notified.await;
            }
        };
        tokio::time::timeout(timeout, wait).await.is_ok()
    }

    pub fn is_shut_down(&self) -> bool {
        self.state.shutdown.load(AO::Acquire)
    }
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    // Un pánico con el candado tomado no invalida una cola de trabajos.
    m.lock().unwrap_or_else(|p| p.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    fn tok() -> CancelToken {
        CancelToken::new()
    }

    /// Ocupa el único hilo hasta que se envíe por la puerta.
    async fn block_worker(s: &Scheduler) -> (mpsc::Sender<()>, oneshot::Receiver<Result<()>>) {
        let (gate_tx, gate_rx) = mpsc::channel::<()>();
        let (started_tx, started_rx) = mpsc::channel::<()>();
        let blocker = s
            .submit(Priority::Visible, tok(), move |_| {
                started_tx.send(()).ok();
                gate_rx.recv().ok();
                Ok(())
            })
            .unwrap();
        started_rx.recv().unwrap();
        (gate_tx, blocker)
    }

    #[tokio::test]
    async fn lazy_pool_runs_and_returns() {
        let s = Scheduler::new(2);
        assert!(!s.stats().started, "perezoso: sin hilos hasta el primer trabajo");
        assert_eq!(s.run(Priority::Visible, tok(), |_| Ok(21 * 2)).await.unwrap(), 42);
        assert!(s.stats().started);
    }

    #[tokio::test]
    async fn worker_threads_are_named() {
        let s = Scheduler::new(1);
        let name = s
            .run(Priority::Visible, tok(), |_| {
                Ok(std::thread::current().name().map(str::to_owned))
            })
            .await
            .unwrap();
        assert_eq!(name.as_deref(), Some("imedit-work-0"));
    }

    #[tokio::test]
    async fn panic_becomes_error() {
        let s = Scheduler::new(1);
        let r: Result<()> = s.run(Priority::Visible, tok(), |_| panic!("x")).await;
        assert!(matches!(r, Err(CoreError::Internal(_))));
        // El hilo sigue vivo.
        assert_eq!(s.run(Priority::Visible, tok(), |_| Ok(1)).await.unwrap(), 1);
    }

    #[tokio::test]
    async fn priority_then_lifo_order() {
        let s = Scheduler::new(1);
        let (gate, blocker) = block_worker(&s).await;
        let order = Arc::new(Mutex::new(Vec::new()));
        let mut rxs = Vec::new();
        for (name, p) in [
            ("pre1", Priority::Prefetch),
            ("vis1", Priority::Visible),
            ("pre2", Priority::Prefetch),
            ("vis2", Priority::Visible),
        ] {
            let o = Arc::clone(&order);
            rxs.push(
                s.submit(p, tok(), move |_| {
                    o.lock().unwrap().push(name);
                    Ok(())
                })
                .unwrap(),
            );
        }
        gate.send(()).unwrap();
        blocker.await.unwrap().unwrap();
        for rx in rxs {
            rx.await.unwrap().unwrap();
        }
        assert_eq!(*order.lock().unwrap(), ["vis2", "vis1", "pre2", "pre1"]);
    }

    #[tokio::test]
    async fn dropped_receiver_or_cancelled_token_skips_job() {
        let s = Scheduler::new(1);
        let (gate, blocker) = block_worker(&s).await;
        let ran = Arc::new(AtomicUsize::new(0));
        let job = |ran: &Arc<AtomicUsize>| {
            let ran = Arc::clone(ran);
            move |_: &JobCtx<'_>| {
                ran.fetch_add(1, AO::SeqCst);
                Ok(())
            }
        };
        drop(s.submit(Priority::Visible, tok(), job(&ran)).unwrap());
        let token = tok();
        let rx = s.submit(Priority::Visible, token.clone(), job(&ran)).unwrap();
        token.cancel(); // el usuario cambió de imagen
        gate.send(()).unwrap();
        blocker.await.unwrap().unwrap();
        assert_eq!(rx.await.unwrap(), Err(CoreError::Cancelled));
        assert!(s.wait_idle(Duration::from_secs(5)).await);
        assert_eq!(ran.load(AO::SeqCst), 0);
        assert_eq!(s.stats().skipped, 2);
    }

    #[tokio::test]
    async fn running_job_sees_token_between_phases() {
        let s = Scheduler::new(1);
        let token = tok();
        let (started_tx, started_rx) = mpsc::channel::<()>();
        let (gate_tx, gate_rx) = mpsc::channel::<()>();
        let rx = s
            .submit(Priority::Visible, token.clone(), move |ctx| {
                started_tx.send(()).ok();
                gate_rx.recv().ok();
                ctx.check()?;
                Ok("terminó")
            })
            .unwrap();
        started_rx.recv().unwrap();
        token.cancel();
        gate_tx.send(()).unwrap();
        assert_eq!(rx.await.unwrap(), Err(CoreError::Cancelled));
    }

    #[tokio::test]
    async fn shutdown_cancels_queued_and_rejects_new() {
        let s = Scheduler::new(1);
        let (gate, blocker) = block_worker(&s).await;
        let queued = s.submit(Priority::Visible, tok(), |_| Ok(())).unwrap();
        s.begin_shutdown();
        // El encolado se cancela al instante, sin esperar al bloqueador.
        assert_eq!(
            queued.await.unwrap_or(Err(CoreError::Cancelled)),
            Err(CoreError::Cancelled)
        );
        assert!(matches!(
            s.submit(Priority::Visible, tok(), |_| Ok(())),
            Err(CoreError::ShutDown)
        ));
        gate.send(()).unwrap();
        assert!(s.wait_idle(Duration::from_secs(5)).await);
        blocker.await.unwrap().unwrap();
        assert!(s.is_shut_down());
    }

    #[test]
    fn default_workers_in_range() {
        assert!((1..=8).contains(&Scheduler::default_workers()));
    }
}
