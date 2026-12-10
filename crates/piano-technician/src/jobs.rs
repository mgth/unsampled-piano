//! Notes rendered and measured on several threads, at the lowest priority,
//! with a count of what is done and a way to stop.

use crate::partials::{self, Partials};
use crate::render::{Renderer, LAYERS, SR};
use piano_core::params::PianoModel;
use piano_core::Quality;
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Mutex;

/// What a pass has done, for a progress bar, and its stop.
#[derive(Default)]
pub struct Progress {
    /// Notes rendered and measured.
    pub done: AtomicUsize,
    /// Notes the pass expects to render (it may stop short of them).
    pub total: AtomicUsize,
    /// Set to stop the pass between two notes.
    pub cancel: AtomicBool,
    /// What it is rendering now.
    pub stage: Mutex<String>,
    /// The places as they stand (key, value), for a display that follows
    /// the pass: the best tried so far at each key, then the choice along
    /// the keyboard, then what the last render bore out.
    pub places: Mutex<Vec<(u8, f64)>>,
}

impl Progress {
    pub fn fraction(&self) -> f32 {
        let total = self.total.load(Ordering::Relaxed).max(1);
        (self.done.load(Ordering::Relaxed) as f32 / total as f32).min(1.0)
    }

    pub fn stage(&self) -> String {
        self.stage.lock().map(|s| s.clone()).unwrap_or_default()
    }

    pub fn places(&self) -> Vec<(u8, f64)> {
        self.places.lock().map(|p| p.clone()).unwrap_or_default()
    }

    pub(crate) fn set_places(&self, p: Vec<(u8, f64)>) {
        if let Ok(mut g) = self.places.lock() {
            *g = p;
        }
    }

    fn set_stage(&self, s: &str) {
        if let Ok(mut g) = self.stage.lock() {
            *g = s.to_string();
        }
    }

    fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }
}

/// The pass was stopped.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cancelled;

impl std::fmt::Display for Cancelled {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("stopped")
    }
}

impl std::error::Error for Cancelled {}

/// Nice 19 for the calling thread and the threads it starts (Linux; the
/// engine's own build threads inherit it): the instrument being played
/// keeps the processors.
pub fn low_priority() {
    #[cfg(target_os = "linux")]
    unsafe {
        let tid = libc::syscall(libc::SYS_gettid) as libc::id_t;
        libc::setpriority(libc::PRIO_PROCESS, tid, 19);
    }
}

/// The partials of `model`'s notes at `keys` and `layers` (bench layers,
/// [`LAYERS`]), keyed by (key, layer), rendered on `threads` threads.
pub fn render_partials(model: &PianoModel, quality: Quality, keys: &[u8], layers: &[u8], threads: usize, progress: &Progress, what: &str) -> Result<BTreeMap<(u8, u8), Partials>, Cancelled> {
    progress.set_stage(what);
    if progress.cancelled() {
        return Err(Cancelled);
    }
    let renderer = Renderer::new(model, quality);
    let notes: Vec<(u8, u8, u8)> = keys.iter().flat_map(|&m| LAYERS.iter().filter(|x| layers.contains(&x.0)).map(move |&(l, _, v)| (m, l, v))).collect();
    let next = AtomicUsize::new(0);
    let out = Mutex::new(BTreeMap::new());
    std::thread::scope(|s| {
        for _ in 0..threads.clamp(1, notes.len().max(1)) {
            s.spawn(|| {
                low_priority();
                loop {
                    if progress.cancelled() {
                        return;
                    }
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    let Some(&(midi, layer, velocity)) = notes.get(i) else { return };
                    let p = partials::measure(&renderer.note(midi, velocity), f64::from(SR), midi);
                    out.lock().unwrap().insert((midi, layer), p);
                    progress.done.fetch_add(1, Ordering::Relaxed);
                }
            });
        }
    });
    if progress.cancelled() {
        return Err(Cancelled);
    }
    Ok(out.into_inner().unwrap())
}
