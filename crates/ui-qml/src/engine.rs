//! Motor compartido y temporizador único del puente QML (portado de antea-view).
//!
//! Ambos son perezosos: arrancar el proceso no crea hilos. El temporizador único
//! evita crear un hilo del SO por cada aviso que caduca.

use std::cmp::{Ordering, Reverse};
use std::collections::BinaryHeap;
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use imedit_core::{Config, Engine};

use crate::fonts::{FcFontSource, UI_FONT_FAMILY};

static ENGINE: OnceLock<Arc<Engine>> = OnceLock::new();
static TIMER: OnceLock<TimerWorker> = OnceLock::new();

pub fn engine() -> &'static Arc<Engine> {
    ENGINE.get_or_init(|| {
        let fonts = Arc::new(FcFontSource::new(UI_FONT_FAMILY));
        Arc::new(Engine::new(Config::default()).with_font_source(fonts))
    })
}

/// Ejecuta `f` una vez tras `delay` en el único hilo temporizador del puente.
pub fn schedule_after(delay: Duration, f: impl FnOnce() + Send + 'static) {
    let worker = TIMER.get_or_init(TimerWorker::start);
    worker.schedule(Instant::now() + delay, Box::new(f));
}

/// Cierre ordenado al salir: detiene el temporizador, cancela lo pendiente y
/// espera al trabajo en curso.
pub fn shutdown() {
    if let Some(t) = TIMER.get() {
        t.stop();
    }
    if let Some(e) = ENGINE.get()
        && !e.shutdown_blocking(Duration::from_secs(2))
    {
        eprintln!("antea-imedit: algunos trabajos no terminaron a tiempo");
    }
}
struct TimerTask {
    due: Instant,
    seq: u64,
    job: Box<dyn FnOnce() + Send>,
}

impl PartialEq for TimerTask {
    fn eq(&self, other: &Self) -> bool {
        self.due == other.due && self.seq == other.seq
    }
}
impl Eq for TimerTask {}
impl PartialOrd for TimerTask {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for TimerTask {
    fn cmp(&self, other: &Self) -> Ordering {
        self.due.cmp(&other.due).then_with(|| self.seq.cmp(&other.seq))
    }
}

struct TimerState {
    heap: BinaryHeap<Reverse<TimerTask>>,
    next_seq: u64,
    stopped: bool,
}

struct TimerWorker {
    shared: std::sync::Arc<(Mutex<TimerState>, Condvar)>,
    join: Mutex<Option<JoinHandle<()>>>,
}

impl TimerWorker {
    fn start() -> Self {
        let shared = std::sync::Arc::new((
            Mutex::new(TimerState {
                heap: BinaryHeap::new(),
                next_seq: 0,
                stopped: false,
            }),
            Condvar::new(),
        ));
        let bg = std::sync::Arc::clone(&shared);
        let handle = std::thread::Builder::new()
            .name("imedit-timer".into())
            .spawn(move || run_timer(&bg))
            .ok();
        Self {
            shared,
            join: Mutex::new(handle),
        }
    }

    fn schedule(&self, due: Instant, job: Box<dyn FnOnce() + Send>) {
        let (lock, cvar) = &*self.shared;
        let mut st = lock.lock().unwrap_or_else(|p| p.into_inner());
        if st.stopped {
            return;
        }
        let seq = st.next_seq;
        st.next_seq = st.next_seq.wrapping_add(1);
        st.heap.push(Reverse(TimerTask { due, seq, job }));
        cvar.notify_one();
    }

    fn stop(&self) {
        let (lock, cvar) = &*self.shared;
        {
            let mut st = lock.lock().unwrap_or_else(|p| p.into_inner());
            st.stopped = true;
            st.heap.clear();
            cvar.notify_all();
        }
        if let Some(j) = self.join.lock().unwrap_or_else(|p| p.into_inner()).take() {
            let _ = j.join();
        }
    }
}

fn run_timer(shared: &(Mutex<TimerState>, Condvar)) {
    let (lock, cvar) = shared;
    let mut st = lock.lock().unwrap_or_else(|p| p.into_inner());
    loop {
        if st.stopped {
            break;
        }
        let Some(Reverse(next)) = st.heap.peek() else {
            st = cvar.wait(st).unwrap_or_else(|p| p.into_inner());
            continue;
        };
        let now = Instant::now();
        if next.due <= now {
            let Some(Reverse(task)) = st.heap.pop() else {
                continue;
            };
            drop(st);
            (task.job)();
            st = lock.lock().unwrap_or_else(|p| p.into_inner());
        } else {
            let wait = next.due.saturating_duration_since(now);
            let (guard, _) = cvar.wait_timeout(st, wait).unwrap_or_else(|p| p.into_inner());
            st = guard;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    #[test]
    fn shared_timer_fires_in_order() {
        let w = TimerWorker::start();
        let (tx, rx) = mpsc::channel();
        let tx1 = tx.clone();
        w.schedule(
            Instant::now() + Duration::from_millis(40),
            Box::new(move || {
                let _ = tx1.send(2);
            }),
        );
        w.schedule(
            Instant::now() + Duration::from_millis(10),
            Box::new(move || {
                let _ = tx.send(1);
            }),
        );
        assert_eq!(rx.recv_timeout(Duration::from_secs(1)).unwrap(), 1);
        assert_eq!(rx.recv_timeout(Duration::from_secs(1)).unwrap(), 2);
        w.stop();
    }
}
