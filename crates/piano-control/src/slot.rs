//! Audio side: the engine playing now, and the engines it replaced, which
//! finish their notes. No allocation, no lock, no free: new engines arrive
//! built through a ring, replaced ones leave through another to be dropped
//! by the worker.

use std::sync::atomic::Ordering;
use std::sync::Arc;

use piano_core::par::Pool;
use piano_core::{Engine, Event, TimedEvent};
use piano_params::midi::RouteTable;

use crate::Shared;

/// Channels a slot renders at most (one per microphone).
pub const MAX_CHANNELS: usize = piano_core::mics::MAX_MICS;
/// A replaced engine plays its notes for at most this long, then fades out.
pub const RETIRE_AFTER_S: f64 = 2.0;
const FADE_S: f64 = 0.1;
/// Fade of the oldest replaced engine when more than `KEEP` are playing.
const FAST_FADE_S: f64 = 0.01;
const KEEP: usize = 2;
const SLOTS: usize = KEEP + 1;
/// A replaced engine leaves once no voice sounds and its output stayed
/// under −100 dBFS for 0.1 s (room tail included).
const QUIET_LEVEL: f32 = 1e-5;
const QUIET_S: f64 = 0.1;
const MAX_EVENTS: usize = 1024;
/// Pedals (sustain, middle, una corda) replayed into a new engine.
const PEDALS: [u8; 3] = piano_core::PEDAL_CCS;

/// What a replaced engine gets of an event: everything but the strikes,
/// which only the current engine plays. Of a strike it learns that the key
/// went down, so that the return of a key it saw released does not land
/// under the new note.
fn for_retiring(event: Event) -> Option<Event> {
    match event {
        Event::NoteOn { velocity: 0, .. } => None,
        Event::NoteOn { note, .. } => Some(Event::KeyDown { note }),
        e => Some(e),
    }
}

struct Retiring {
    engine: Box<Engine>,
    /// Samples played since it was replaced.
    age: usize,
    /// Fade-out: (samples left, length).
    fade: Option<(usize, usize)>,
    /// Samples of silence so far.
    quiet: usize,
}

pub struct EngineSlot {
    current: Box<Engine>,
    retiring: [Option<Retiring>; SLOTS],
    incoming: rtrb::Consumer<Box<Engine>>,
    /// An engine handed over directly ([`EngineSlot::inject`]).
    injected: Option<Box<Engine>>,
    reclaim: rtrb::Producer<Box<Engine>>,
    /// Replaced engines waiting for room in `reclaim`.
    unsent: [Option<Box<Engine>>; SLOTS + 1],
    params: rtrb::Consumer<Event>,
    /// The notes the interface plays ([`EngineSlot::pop_note`]).
    notes: rtrb::Consumer<Event>,
    /// MIDI learn: controllers mapped to live parameters (replaced whole
    /// from `route_updates`), and every controller received, reported to
    /// the non-real-time side.
    routes: RouteTable,
    route_updates: rtrb::Consumer<RouteTable>,
    cc_report: rtrb::Producer<(u8, u8)>,
    /// Last value of each pedal controller seen, and whether the
    /// interface holds it ([`Event::Hold`]).
    pedals: [Option<u8>; PEDALS.len()],
    pedals_held: [bool; PEDALS.len()],
    ev_new: Vec<TimedEvent>,
    ev_old: Vec<TimedEvent>,
    /// What the last block applied ([`EngineSlot::journal`]): its events
    /// from `ev_new[journal_from..]`, and whether an engine came in.
    journal_from: usize,
    swapped: bool,
    /// The engine that came in, as built afresh would be it when it came
    /// in (its live edits included, before the block's events).
    swap_model: piano_core::params::PianoModel,
    /// An engine has played on separate outputs ([`plays_apart`]).
    apart: bool,
    /// Output of each replaced engine this block (as many channels as the
    /// block's).
    out: [[Vec<f32>; MAX_CHANNELS]; SLOTS],
    /// Workers shared by the engines: lent to the current one when it plays
    /// alone, else running the engines side by side.
    pool: Option<Pool>,
    sample_rate: f64,
    shared: Arc<Shared>,
    /// The current engine's duplicate count already added to `shared`.
    doubled_seen: u32,
    /// On the engines' sum, the last stages: the compressor (live
    /// `compressor.*`, off by default), the limiter (live `limiter`), then
    /// the loudness meter.
    compressor: piano_core::dynamics::CompressorStage,
    limiter: piano_core::limiter::Limiter,
    loudness: piano_core::loudness::Loudness,
    /// The output stage's settings as they stand at the block's start
    /// (the engine's live model as of then); this block's changes apply
    /// from their own frames.
    stage: piano_core::params::PianoModel,
    /// The output's delay held at the longest look-ahead (offline).
    latency_held: bool,
    /// The engines' state for the interface: this block's, the most of
    /// every block since it was last published, and the samples since.
    observation: Box<piano_core::Observation>,
    held: Box<piano_core::Observation>,
    since_observed: usize,
}

/// The interface's live view gets the engines' state this often, held over
/// every block in between: a single look per frame would catch the board's
/// beats at random points (temporal aliasing) and miss most blows.
const OBSERVE_HZ: f64 = 60.0;

/// Whether `e` plays one output per microphone on a host with `channels`:
/// its set-up asks for it, and they fit (more than a stereo pair, which is
/// how a stereo host is told, whatever the number of microphones). The rule
/// it was built by, too ([`piano_core::EngineConfig::instrument`]).
fn plays_apart(e: &Engine, channels: usize) -> bool {
    e.per_mic() && channels > 2 && e.channels() <= channels
}

impl EngineSlot {
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn new(
        engine: Box<Engine>,
        pool: Option<Pool>,
        incoming: rtrb::Consumer<Box<Engine>>,
        reclaim: rtrb::Producer<Box<Engine>>,
        params: rtrb::Consumer<Event>,
        notes: rtrb::Consumer<Event>,
        route_updates: rtrb::Consumer<RouteTable>,
        cc_report: rtrb::Producer<(u8, u8)>,
        shared: Arc<Shared>,
    ) -> Self {
        let cfg = *engine.config();
        let stage = *engine.live_model();
        Self {
            current: engine,
            retiring: std::array::from_fn(|_| None),
            incoming,
            injected: None,
            reclaim,
            unsent: std::array::from_fn(|_| None),
            params,
            notes,
            routes: RouteTable::default(),
            route_updates,
            cc_report,
            pedals: [None; PEDALS.len()],
            pedals_held: [false; PEDALS.len()],
            ev_new: Vec::with_capacity(MAX_EVENTS),
            ev_old: Vec::with_capacity(MAX_EVENTS),
            journal_from: 0,
            swapped: false,
            swap_model: stage,
            apart: false,
            out: std::array::from_fn(|_| std::array::from_fn(|_| vec![0.0; cfg.max_block])),
            pool,
            sample_rate: cfg.sample_rate,
            shared,
            doubled_seen: 0,
            compressor: piano_core::dynamics::CompressorStage::new(cfg.sample_rate, &stage.compressor),
            limiter: piano_core::limiter::Limiter::new(cfg.sample_rate),
            loudness: piano_core::loudness::Loudness::new(cfg.sample_rate),
            stage,
            latency_held: false,
            observation: Box::default(),
            held: Box::default(),
            since_observed: 0,
        }
    }

    /// The delay the output stage will have for `model`'s settings, before
    /// any block went through it: the fixed delay if held
    /// ([`Self::hold_latency`]), else the look-ahead when the limiter is on.
    pub fn latency_for(&self, model: &piano_core::params::PianoModel) -> usize {
        if self.latency_held {
            self.limiter.latency()
        } else if model.limiter >= 0.5 {
            self.limiter.lookahead_samples(model.limiter_lookahead_ms)
        } else {
            0
        }
    }

    /// Holds the output's delay at the longest look-ahead whatever the
    /// settings and their automation (an offline render, whose host
    /// compensates one latency for the whole export), or lets it follow
    /// them again. Before the first block.
    pub fn hold_latency(&mut self, held: bool) {
        self.latency_held = held;
        let d = self.limiter.max_lookahead();
        self.limiter.set_fixed_delay(held.then_some(d));
    }

    /// The output stage back to silence, as made afresh with the settings
    /// in force, keeping its delay (fixed or not): the limiter's delay
    /// lines, pending changes and window, the compressor's detector, mix
    /// and make-up. A host resetting the processing without a reactivation
    /// (playback restarted): what was buffered before does not come out
    /// after, and no ramp under way carries over. Allocates nothing.
    pub fn reset_output_stage(&mut self) {
        let (ceiling, ahead) = self.limiter_settings();
        self.limiter.reset_to(ceiling, ahead);
        self.compressor.reset_to(&self.stage.compressor);
    }

    /// The limiter's ceiling (linear, None: off) and look-ahead (samples)
    /// for the output stage's settings as they stand.
    fn limiter_settings(&self) -> (Option<f32>, usize) {
        let st = &self.stage;
        let ceiling = (st.limiter >= 0.5).then(|| 10f32.powf(st.limiter_ceiling_db.min(0.0) as f32 / 20.0));
        (ceiling, self.limiter.lookahead_samples(st.limiter_lookahead_ms))
    }

    /// The engine new notes go to.
    pub fn current(&self) -> &Engine {
        &self.current
    }

    /// Engines playing: the current one and those finishing their notes.
    pub fn engines(&self) -> usize {
        1 + self.retiring.iter().flatten().count()
    }

    pub fn active_voices(&self) -> usize {
        self.current.active_voices() + self.retiring.iter().flatten().map(|r| r.engine.active_voices()).sum::<usize>()
    }

    /// What the last block applied, for a flight recorder: the engine that
    /// came in at its start (the model to build it from, its live edits
    /// made after the build included), and its events as the engines got
    /// them (the parameters edited, then the input, controllers mapped).
    /// Given to a fresh slot block for block, with the same engines
    /// [`EngineSlot::inject`]ed, they play the same output.
    pub fn journal(&self) -> (Option<&piano_core::params::PianoModel>, &[TimedEvent]) {
        (self.swapped.then_some(&self.swap_model), &self.ev_new[self.journal_from..])
    }

    /// Keeps a pedal's controller value, or its hold, for the next engine.
    fn remember(&mut self, event: Event) {
        match event {
            Event::Control { cc, value } => {
                if let Some(i) = PEDALS.iter().position(|&p| p == cc) {
                    self.pedals[i] = Some(value);
                }
            }
            Event::Hold { cc, down } => {
                if let Some(i) = PEDALS.iter().position(|&p| p == cc) {
                    self.pedals_held[i] = down;
                }
            }
            _ => {}
        }
    }

    /// A note (or a pedal's hold) played from the interface, for a host that reports what the
    /// piano plays (a MIDI mirror): taken here, it is the caller's to pass
    /// on in the events of [`EngineSlot::process_stereo`]. The notes left
    /// play at the start of the next block.
    pub fn pop_note(&mut self) -> Option<Event> {
        self.notes.pop().ok()
    }

    /// Takes `engine` at the next block as if the controller had rebuilt it
    /// (replays). Allocation-free, but meant for offline use.
    pub fn inject(&mut self, engine: Box<Engine>) {
        self.injected = Some(engine);
    }

    /// Audio callback time over buffer duration, for [`crate::Controller`]'s
    /// status (the maximum since it was last read).
    pub fn report_load(&self, load: f32) {
        self.shared.load.fetch_max((load * 1e4) as u32, Ordering::Relaxed);
    }

    /// Renders `left.len()` (≤ the engines' max block) samples, overwriting
    /// `left` and `right`. Events are relative to the block, in order. Note
    /// ons go to the current engine; note offs, controllers and parameters
    /// to every engine. Controllers are reported for MIDI learn, then those
    /// mapped to a live parameter become [`Event::Param`].
    pub fn process_stereo(&mut self, events: &[TimedEvent], left: &mut [f32], right: &mut [f32]) {
        self.process_channels(events, &mut [left, right]);
    }

    /// [`Self::process_stereo`] into `out`, every channel the host has (1 to
    /// [`MAX_CHANNELS`] of the same length, overwritten). Each engine, the
    /// current one and those finishing their notes, plays on the outputs it
    /// was built for ([`plays_apart`]): one per microphone, or the stereo mix
    /// in the first two; the others silent. Returns how many channels may
    /// hold sound: two until an engine plays apart, then all of them (what
    /// is left in the output stage's delay, and in the caller's filters,
    /// comes out).
    pub fn process_channels(&mut self, events: &[TimedEvent], out: &mut [&mut [f32]]) -> usize {
        let len = out.first().map_or(0, |o| o.len());
        // Checked here, on the caller's thread: the parallel path rebuilds the
        // output slices from raw pointers and `len`.
        assert!(
            !out.is_empty() && out.len() <= MAX_CHANNELS && out.iter().all(|o| o.len() == len) && len <= self.out[0][0].len(),
            "channels of different lengths, too many, or longer than the max block"
        );
        while let Ok(t) = self.route_updates.pop() {
            self.routes = t;
        }
        let mut swapped = false;
        while let Some(engine) = self.injected.take().or_else(|| self.incoming.pop().ok()) {
            let old = std::mem::replace(&mut self.current, engine);
            self.doubled_seen = 0;
            if swapped {
                // Replaced within the same block: it never played.
                self.send_back(old);
            } else {
                self.retire(old);
            }
            swapped = true;
        }
        let host = out.len();
        self.apart |= std::iter::once(&self.current).chain(self.retiring.iter().flatten().map(|r| &r.engine)).any(|e| plays_apart(e, host));
        let n_ch = if self.apart { host } else { host.min(2) };
        let (out, silent) = out.split_at_mut(n_ch);
        silent.iter_mut().for_each(|o| o.fill(0.0));

        self.ev_new.clear();
        self.ev_old.clear();
        if swapped {
            for ((&cc, v), held) in PEDALS.iter().zip(self.pedals).zip(self.pedals_held) {
                if let Some(value) = v {
                    self.ev_new.push(TimedEvent { frame: 0, event: Event::Control { cc, value } });
                }
                if held {
                    self.ev_new.push(TimedEvent { frame: 0, event: Event::Hold { cc, down: true } });
                }
            }
        }
        self.swapped = swapped;
        if swapped {
            // A new instrument brings its own output-stage settings, taken
            // before it plays this block's events (they apply at their
            // frames, in `output_stage`).
            self.stage = *self.current.live_model();
            self.swap_model = self.current.live_source();
        }
        self.journal_from = self.ev_new.len();
        while self.ev_new.len() < MAX_EVENTS / 2 {
            // Parameters, then the notes the interface plays that the
            // caller left.
            let Some(event) = self.params.pop().or_else(|_| self.notes.pop()).ok() else { break };
            self.remember(event);
            self.ev_new.push(TimedEvent { frame: 0, event });
            if let Some(event) = for_retiring(event) {
                self.ev_old.push(TimedEvent { frame: 0, event });
            }
        }
        for &e in events {
            if self.ev_new.len() == MAX_EVENTS {
                break;
            }
            if let Event::Control { cc, value } = e.event {
                let _ = self.cc_report.push((cc, value));
            }
            self.remember(e.event);
            let e = TimedEvent { frame: e.frame, event: self.routes.translate(e.event) };
            self.ev_new.push(e);
            if let Some(event) = for_retiring(e.event) {
                self.ev_old.push(TimedEvent { frame: e.frame, event });
            }
        }

        self.render(out);
        let quiet_after = (QUIET_S * self.sample_rate) as usize;
        let retire_after = (RETIRE_AFTER_S * self.sample_rate) as usize;
        let fade_len = (FADE_S * self.sample_rate) as usize;
        for i in 0..SLOTS {
            let Some(r) = self.retiring[i].as_mut() else { continue };
            let bufs = &self.out[i][..n_ch];
            let peak = bufs.iter().flat_map(|b| &b[..len]).fold(0.0f32, |m, x| m.max(x.abs()));
            let done = match r.fade {
                Some((left_n, total)) => {
                    for (o, b) in out.iter_mut().zip(bufs) {
                        for (k, (y, x)) in o.iter_mut().zip(&b[..len]).enumerate() {
                            *y += left_n.saturating_sub(k) as f32 / total as f32 * x;
                        }
                    }
                    let left_n = left_n.saturating_sub(len);
                    r.fade = Some((left_n, total));
                    left_n == 0
                }
                None => {
                    for (o, b) in out.iter_mut().zip(bufs) {
                        for (y, x) in o.iter_mut().zip(&b[..len]) {
                            *y += x;
                        }
                    }
                    r.age += len;
                    if peak < QUIET_LEVEL && r.engine.sounding_voices() == 0 {
                        r.quiet += len;
                    } else {
                        r.quiet = 0;
                    }
                    if r.age >= retire_after {
                        r.fade = Some((fade_len, fade_len));
                    }
                    r.quiet >= quiet_after
                }
            };
            if done && let Some(r) = self.retiring[i].take() {
                self.send_back(r.engine);
            }
        }
        self.output_stage(out);
        for i in 0..self.unsent.len() {
            if let Some(e) = self.unsent[i].take()
                && let Err(rtrb::PushError::Full(e)) = self.reclaim.push(e)
            {
                self.unsent[i] = Some(e);
            }
        }
        self.shared.voices.store(self.active_voices() as u32, Ordering::Relaxed);
        let d = self.current.doubled_notes();
        if d != self.doubled_seen {
            self.shared.doubled.fetch_add(d.wrapping_sub(self.doubled_seen), Ordering::Relaxed);
            self.doubled_seen = d;
        }
        self.shared.engines.store(self.engines() as u32, Ordering::Relaxed);
        self.observation.clear();
        self.current.observe(&mut self.observation);
        for r in self.retiring.iter().flatten() {
            r.engine.observe(&mut self.observation);
        }
        self.held.hold(&self.observation);
        self.since_observed += len;
        if self.since_observed as f64 >= self.sample_rate / OBSERVE_HZ {
            self.since_observed = 0;
            self.shared.observed.store(&self.held);
            self.held.clear();
        }
        n_ch
    }

    /// The compressor and the limiter on the engines' sum, each span of the
    /// block with the settings in force from its first frame (a change
    /// applies at its event's frame), then the meters: samples above full
    /// scale, the peak, the gain reductions and the loudness, for the
    /// status. Under the denormal guard: the filters' tails decay there.
    fn output_stage(&mut self, out: &mut [&mut [f32]]) {
        let _guard = piano_core::denormal::DenormalGuard::new();
        let len = out.first().map_or(0, |o| o.len());
        let n_ch = out.len();
        let (mut squeezed, mut lowest) = (0.0f64, 1.0f32);
        let mut from = 0usize;
        let mut k = 0usize;
        loop {
            // The changes at `from`, then the span up to the next one.
            while k < self.ev_new.len() {
                let e = self.ev_new[k];
                let at = (e.frame as usize).min(len);
                if at > from {
                    break;
                }
                if let Event::Param { id, value } = e.event
                    && is_stage_param(id)
                {
                    id.set(&mut self.stage, value as f64);
                }
                k += 1;
            }
            let to = if k < self.ev_new.len() { (self.ev_new[k].frame as usize).min(len) } else { len };
            if to > from {
                let mut span: [&mut [f32]; MAX_CHANNELS] = std::array::from_fn(|_| &mut [][..]);
                for (c, o) in out.iter_mut().enumerate() {
                    span[c] = &mut o[from..to];
                }
                let span = &mut span[..n_ch];
                squeezed = squeezed.max(self.compressor.process(span, &self.stage.compressor));
                let (ceiling, ahead) = self.limiter_settings();
                lowest = lowest.min(self.limiter.process_channels(span, ceiling, ahead));
                from = to;
            }
            if k >= self.ev_new.len() && from >= len {
                break;
            }
        }
        if squeezed > 0.0 {
            self.shared.compressing.fetch_max((100.0 * squeezed.min(1000.0)) as u32, Ordering::Relaxed);
        }
        if lowest < 1.0 {
            self.shared.limiting.fetch_max((-2000.0 * lowest.log10()) as u32, Ordering::Relaxed);
        }
        let (mut over, mut peak) = (0u32, 0.0f32);
        for x in out.iter().flat_map(|o| o.iter()) {
            let a = x.abs();
            peak = peak.max(a);
            over += (a > 1.0) as u32;
        }
        if over > 0 {
            self.shared.clipped.fetch_add(over, Ordering::Relaxed);
        }
        self.shared.peak.fetch_max((peak.min(400_000.0) * 1e4) as u32, Ordering::Relaxed);
        if self.shared.loudness_reset.swap(false, Ordering::Relaxed) {
            self.loudness.reset_integrated();
        }
        {
            let chans: [&[f32]; MAX_CHANNELS] = std::array::from_fn(|c| out.get(c).map_or(&[][..], |o| &o[..]));
            self.loudness.process(&chans[..out.len().min(MAX_CHANNELS)]);
        }
        let bits = |v: Option<f64>| v.map_or(f32::NAN, |v| v as f32).to_bits();
        self.shared.short_term.store(bits(self.loudness.short_term()), Ordering::Relaxed);
        self.shared.integrated.store(bits(self.loudness.integrated()), Ordering::Relaxed);
    }

    /// Renders the current engine into `left`/`right` and each replaced one
    /// into its buffers: with the pool, the current one alone uses it; with
    /// replaced ones, the engines run side by side, one per thread. Each
    /// engine's output is the same either way.
    fn render(&mut self, out: &mut [&mut [f32]]) {
        let len = out[0].len();
        let n_ch = out.len();
        let per_mic = |e: &Engine| plays_apart(e, n_ch);
        let mut busy = [0usize; SLOTS];
        let mut n = 0;
        for (i, r) in self.retiring.iter().enumerate() {
            if r.is_some() {
                busy[n] = i;
                n += 1;
            }
        }
        match self.pool.as_mut() {
            Some(pool) if n > 0 => {
                struct Ptr<T>(*mut T);
                // SAFETY: each item touches its own engine and buffers.
                unsafe impl<T> Sync for Ptr<T> {}
                let (cur, ret, bufs) = (Ptr(&mut *self.current as *mut Engine), Ptr(self.retiring.as_mut_ptr()), Ptr(self.out.as_mut_ptr()));
                let chans: [Ptr<f32>; MAX_CHANNELS] = std::array::from_fn(|c| Ptr(out.get_mut(c).map_or(std::ptr::null_mut(), |o| o.as_mut_ptr())));
                let (ev_new, ev_old, busy) = (&self.ev_new, &self.ev_old, &busy);
                pool.run(n + 1, &|k| {
                    let _ = (&cur, &ret, &bufs, &chans);
                    // SAFETY: item 0 is the current engine and the slot's
                    // output; item k the k-th replaced engine and its buffers.
                    unsafe {
                        if k == 0 {
                            let mut o: [&mut [f32]; MAX_CHANNELS] =
                                std::array::from_fn(|c| if c < n_ch { std::slice::from_raw_parts_mut(chans[c].0, len) } else { &mut [] });
                            let e = &mut *cur.0;
                            e.process_into(ev_new, &mut o[..n_ch], per_mic(e));
                        } else {
                            let i = busy[k - 1];
                            let b = &mut *bufs.0.add(i);
                            let mut o: [&mut [f32]; MAX_CHANNELS] = b.each_mut().map(|v| &mut v[..len]);
                            if let Some(e) = (*ret.0.add(i)).as_mut() {
                                let pm = per_mic(&e.engine);
                                e.engine.process_into(ev_old, &mut o[..n_ch], pm);
                            }
                        }
                    }
                });
            }
            _ => {
                let lent = self.pool.take();
                let had = self.current.swap_pool(lent);
                let pm = per_mic(&self.current);
                self.current.process_into(&self.ev_new, out, pm);
                self.pool = self.current.swap_pool(had);
                for &i in &busy[..n] {
                    let mut o: [&mut [f32]; MAX_CHANNELS] = self.out[i].each_mut().map(|v| &mut v[..len]);
                    if let Some(e) = self.retiring[i].as_mut() {
                        let pm = per_mic(&e.engine);
                        e.engine.process_into(&self.ev_old, &mut o[..n_ch], pm);
                    }
                }
            }
        }
    }

    /// The current engine was just replaced: it finishes its notes.
    fn retire(&mut self, engine: Box<Engine>) {
        let playing = self.retiring.iter().flatten().filter(|r| r.fade.is_none()).count();
        if playing >= KEEP {
            // Too many: the oldest still playing fades out quickly.
            let fast = (FAST_FADE_S * self.sample_rate) as usize;
            if let Some(oldest) =
                self.retiring.iter_mut().flatten().filter(|r| r.fade.is_none()).max_by_key(|r| r.age)
            {
                oldest.fade = Some((fast, fast));
            }
        }
        let slot = match self.retiring.iter().position(Option::is_none) {
            Some(i) => i,
            None => {
                // Every slot busy fading (swaps faster than the fades): cut
                // the one closest to the end of its fade.
                let i = (0..SLOTS)
                    .min_by_key(|&i| self.retiring[i].as_ref().and_then(|r| r.fade).map_or(usize::MAX, |f| f.0))
                    .unwrap_or(0);
                if let Some(r) = self.retiring[i].take() {
                    self.send_back(r.engine);
                }
                i
            }
        };
        self.retiring[slot] = Some(Retiring { engine, age: 0, fade: None, quiet: 0 });
    }

    /// Hands a replaced engine to the worker, which frees it.
    fn send_back(&mut self, engine: Box<Engine>) {
        if let Err(rtrb::PushError::Full(engine)) = self.reclaim.push(engine) {
            match self.unsent.iter().position(Option::is_none) {
                Some(i) => self.unsent[i] = Some(engine),
                // Unreachable in practice (the ring outsizes the slots and
                // the worker drains it): freeing here beats losing track.
                None => drop(engine),
            }
        }
    }
}

/// The live parameters of the slot's output stage (compressor, limiter).
fn is_stage_param(id: piano_core::LiveParam) -> bool {
    let p = id.path();
    p.starts_with("limiter") || p.starts_with("compressor.")
}
