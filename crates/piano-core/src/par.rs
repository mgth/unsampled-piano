//! Parallel map for the instrument build (off the audio thread): the note
//! table and the radiation integrals are independent per key and per mode.
//! [`Pool`]: persistent workers for the audio thread (voices in parallel).

use std::cell::UnsafeCell;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// `(0..n).map(f).collect()` over half the hardware threads, in order.
/// Items are handed out one by one (their costs differ widely: bass keys,
/// low modes). Half: an instrument is rebuilt while the piano plays, and a
/// build on every hardware thread also takes the audio thread's SMT
/// sibling, slowing it down for the build's duration.
pub fn map<T: Send, F: Fn(usize) -> T + Sync>(n: usize, f: F) -> Vec<T> {
    map_limited(n, usize::MAX, f)
}

/// A bound on the threads of the parallel maps a thread makes, for a build
/// that runs beside the instrument being played (an offline pass): at most
/// `threads` workers, each first running `init` (a lower priority: on
/// some systems a thread does not inherit its creator's).
#[derive(Clone, Copy)]
pub struct Budget {
    pub threads: usize,
    pub init: fn(),
}

thread_local! {
    static BUDGET: std::cell::Cell<Option<Budget>> = const { std::cell::Cell::new(None) };
}

/// Runs `f` with every [`map`] it makes, and every map those make, within
/// `budget`: the maps on this thread take at most `budget.threads`
/// workers, and a worker's own maps run on it alone.
pub fn with_budget<R>(budget: Budget, f: impl FnOnce() -> R) -> R {
    let before = BUDGET.replace(Some(budget));
    struct Restore(Option<Budget>);
    impl Drop for Restore {
        fn drop(&mut self) {
            BUDGET.set(self.0);
        }
    }
    let _restore = Restore(before);
    f()
}

/// `PIANO_BUILD_THREADS`, when set: the budget of the maps a thread makes
/// outside [`with_budget`] (a tool running several renderers at once keeps
/// the machine's budget with it: tools/output_level.py).
fn env_budget() -> Option<Budget> {
    fn keep_priority() {}
    static THREADS: std::sync::OnceLock<Option<usize>> = std::sync::OnceLock::new();
    THREADS
        .get_or_init(|| std::env::var("PIANO_BUILD_THREADS").ok().and_then(|v| v.parse::<usize>().ok()).filter(|&n| n > 0))
        .map(|threads| Budget { threads, init: keep_priority })
}

/// [`map`] on at most `limit` threads: for items that each hold much memory.
pub fn map_limited<T: Send, F: Fn(usize) -> T + Sync>(n: usize, limit: usize, f: F) -> Vec<T> {
    let budget = BUDGET.get().or_else(env_budget);
    let threads = std::thread::available_parallelism()
        .map_or(1, |p| (p.get() / 2).max(1))
        .min(n)
        .min(limit.max(1))
        .min(budget.map_or(usize::MAX, |b| b.threads.max(1)));
    if threads <= 1 {
        return (0..n).map(f).collect();
    }
    let next = AtomicUsize::new(0);
    let mut parts: Vec<Vec<(usize, T)>> = std::thread::scope(|s| {
        let workers: Vec<_> = (0..threads)
            .map(|_| {
                s.spawn(|| {
                    if let Some(b) = budget {
                        (b.init)();
                        BUDGET.set(Some(Budget { threads: 1, ..b }));
                    }
                    let mut out = Vec::new();
                    loop {
                        let i = next.fetch_add(1, Ordering::Relaxed);
                        if i >= n {
                            break out;
                        }
                        out.push((i, f(i)));
                    }
                })
            })
            .collect();
        workers
            .into_iter()
            .map(|w| w.join().expect("build worker panicked"))
            .collect()
    });
    let mut slots: Vec<Option<T>> = (0..n).map(|_| None).collect();
    for (i, v) in parts.iter_mut().flat_map(std::mem::take) {
        slots[i] = Some(v);
    }
    slots
        .into_iter()
        .map(|v| v.expect("every item mapped"))
        .collect()
}

/// How long an idle worker spins before parking: covers the gap between
/// the sub-blocks of one host buffer, not the wait for the next buffer.
const SPIN: Duration = Duration::from_micros(200);

type Job = *const (dyn Fn(usize) + Sync);

/// The work of one [`Pool::run`] in one word, so that an item can only be
/// claimed for the run it belongs to: generation (32 bits), item count and
/// next item (16 bits each).
fn ticket(generation: u64, n: usize, next: usize) -> u64 {
    (generation << 32) | ((n as u64) << 16) | next as u64
}

struct Shared {
    ticket: AtomicU64,
    job: UnsafeCell<Job>,
    done: AtomicUsize,
    stop: AtomicBool,
}

// SAFETY: `job` is written by the owner before the Release store of the
// run's ticket and read by a worker only after claiming an item of that
// run (Acquire); the owner does not return from `run`, so the closure stays
// alive, before every item it handed out is done.
unsafe impl Sync for Shared {}
unsafe impl Send for Shared {}

/// A fixed set of worker threads running `f(0..n)` with the calling thread,
/// items handed out one at a time. No allocation and no lock in [`Pool::run`]
/// (real-time safe apart from waking parked workers). Results must not
/// depend on which thread runs an item: each item writes its own output.
pub struct Pool {
    shared: Arc<Shared>,
    workers: Vec<JoinHandle<()>>,
    generation: u64,
}

impl Pool {
    /// `threads` counts the calling thread: `threads − 1` workers.
    pub fn new(threads: usize) -> Self {
        Self::with_init(threads, || {})
    }

    /// Like [`Self::new`]; each worker first runs `init` (e.g. to take the
    /// audio thread's real-time priority).
    pub fn with_init(threads: usize, init: impl Fn() + Send + Sync + Clone + 'static) -> Self {
        let noop: &'static (dyn Fn(usize) + Sync) = &|_| {};
        let shared = Arc::new(Shared {
            ticket: AtomicU64::new(0),
            job: UnsafeCell::new(noop as Job),
            done: AtomicUsize::new(0),
            stop: AtomicBool::new(false),
        });
        let workers = (1..threads.max(1))
            .map(|i| {
                let (sh, init) = (shared.clone(), init.clone());
                std::thread::Builder::new()
                    .name(format!("piano-voice-{i}"))
                    .spawn(move || {
                        init();
                        worker(&sh)
                    })
                    .expect("spawn voice worker")
            })
            .collect();
        Self { shared, workers, generation: 0 }
    }

    pub fn threads(&self) -> usize {
        self.workers.len() + 1
    }

    /// Runs `f(i)` for every i in 0..n (n < 65536) and returns when all are done.
    pub fn run(&mut self, n: usize, f: &(dyn Fn(usize) + Sync)) {
        assert!(n < 1 << 16);
        if n == 0 {
            return;
        }
        let sh = &*self.shared;
        self.generation = (self.generation + 1) & 0xffff_ffff;
        sh.done.store(0, Ordering::Relaxed);
        // SAFETY: the previous run's items are all done and no worker can
        // claim one of this run before the ticket below is published.
        unsafe { *sh.job.get() = std::mem::transmute::<&(dyn Fn(usize) + Sync), Job>(f) };
        sh.ticket.store(ticket(self.generation, n, 0), Ordering::Release);
        for w in &self.workers {
            w.thread().unpark();
        }
        take_items(sh, self.generation);
        while sh.done.load(Ordering::Acquire) < n {
            std::hint::spin_loop();
        }
    }
}

/// Claims and runs items of run `generation` until there are none left.
fn take_items(sh: &Shared, generation: u64) {
    loop {
        let t = sh.ticket.load(Ordering::Acquire);
        let (n, i) = (((t >> 16) & 0xffff) as usize, (t & 0xffff) as usize);
        if t >> 32 != generation || i >= n {
            return;
        }
        if sh.ticket.compare_exchange_weak(t, t + 1, Ordering::AcqRel, Ordering::Relaxed).is_ok() {
            // SAFETY: see `Shared`.
            let f = unsafe { &**sh.job.get() };
            f(i);
            sh.done.fetch_add(1, Ordering::Release);
        }
    }
}

fn worker(sh: &Shared) {
    let _ftz = crate::denormal::DenormalGuard::new();
    let mut seen = 0u64;
    loop {
        let t = Instant::now();
        let generation = loop {
            let g = sh.ticket.load(Ordering::Acquire) >> 32;
            if g != seen || sh.stop.load(Ordering::Relaxed) {
                break g;
            }
            if t.elapsed() < SPIN {
                std::hint::spin_loop();
            } else {
                std::thread::park_timeout(Duration::from_millis(50));
            }
        };
        if sh.stop.load(Ordering::Relaxed) {
            return;
        }
        seen = generation;
        take_items(sh, generation);
    }
}

impl Drop for Pool {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Relaxed);
        for w in self.workers.drain(..) {
            w.thread().unpark();
            let _ = w.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    static INITS: AtomicUsize = AtomicUsize::new(0);

    /// Within a budget, a map and the maps its items make never run more
    /// workers at once than the budget gives, each started by its `init`.
    #[test]
    fn a_budget_bounds_nested_maps() {
        let (now, most) = (AtomicUsize::new(0), AtomicUsize::new(0));
        let busy = |_| {
            let n = now.fetch_add(1, Ordering::SeqCst) + 1;
            most.fetch_max(n, Ordering::SeqCst);
            std::thread::sleep(std::time::Duration::from_millis(2));
            now.fetch_sub(1, Ordering::SeqCst);
        };
        let budget = super::Budget { threads: 2, init: || _ = INITS.fetch_add(1, Ordering::SeqCst) };
        super::with_budget(budget, || {
            super::map(16, |_| {
                super::map(4, busy);
            })
        });
        let cores = std::thread::available_parallelism().map_or(1, |p| p.get() / 2);
        assert!(most.load(Ordering::SeqCst) <= 2, "{} at once", most.load(Ordering::SeqCst));
        assert_eq!(INITS.load(Ordering::SeqCst), cores.clamp(1, 2) * usize::from(cores >= 2));
        // Outside it, as before.
        assert!(super::with_budget(budget, || 0) == 0);
    }

    #[test]
    fn keeps_order() {
        let v = super::map(1000, |i| i * i);
        assert!(v.iter().enumerate().all(|(i, &x)| x == i * i));
        assert!(super::map(0, |i| i).is_empty());
    }

    #[test]
    fn pool_runs_every_item_once() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        let mut pool = super::Pool::new(4);
        for n in [0usize, 1, 3, 100, 1000] {
            let hits: Vec<AtomicUsize> = (0..n).map(|_| AtomicUsize::new(0)).collect();
            pool.run(n, &|i| {
                hits[i].fetch_add(1, Ordering::Relaxed);
            });
            assert!(hits.iter().all(|h| h.load(Ordering::Relaxed) == 1));
        }
    }
}
