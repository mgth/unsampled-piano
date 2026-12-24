//! The audio-thread side, shared by the audio backends: renders a host
//! buffer from the queued events (keyboard via midir, demo), the events the
//! backend delivers with their frame (graph MIDI input) and the MIDI file
//! playing (crate::song), and reports every event it plays (MIDI mirror). No allocation,
//! no lock.

use crate::song::SongPlayer;
use piano_control::slot::MAX_CHANNELS;
use piano_control::EngineSlot;
use piano_core::upsample::Upsampler;
use piano_core::{Event, TimedEvent};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicU8, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Engine block limit; host buffers are rendered in pieces of this size.
pub const MAX_BLOCK: usize = 1024;
const MAX_EVENTS: usize = 512;

#[derive(Default)]
pub struct Stats {
    /// Max callback time / buffer duration over the last period, ×1e4.
    pub load_max: AtomicU32,
    pub load_sum: AtomicU32,
    pub callbacks: AtomicU32,
    pub voices: AtomicU32,
    /// Samples rendered since the start.
    pub clock: AtomicU64,
}

/// How long after its connection the keyboard's note-ons are left out: a
/// keyboard played while nothing listened to it can keep the notes and send
/// them all at once when its port opens (measured on a Studiologic SL
/// Studio: up to 76 events, all within 21 ms of the start).
const STALE: Duration = Duration::from_millis(200);

/// The keyboard's MIDI messages as the player takes them: from one channel
/// or all, the sustain pedal turned round for keyboards whose pedal works
/// the other way, without the notes played before the connection. Set while
/// playing (atomics: the audio thread and midir's read them). MIDI files are
/// not filtered.
pub struct KeyboardInput {
    /// 1–16, 0: every channel.
    channel: AtomicU8,
    invert_sustain: AtomicBool,
    /// Note-ons are left out until this time (µs since `origin`); u64::MAX
    /// while connecting.
    notes_from: AtomicU64,
    origin: Instant,
}

impl Default for KeyboardInput {
    fn default() -> Self {
        Self { channel: AtomicU8::new(0), invert_sustain: AtomicBool::new(false), notes_from: AtomicU64::new(0), origin: Instant::now() }
    }
}

impl KeyboardInput {
    pub fn set(&self, channel: Option<u8>, invert_sustain: bool) {
        self.channel.store(channel.filter(|c| (1..=16).contains(c)).unwrap_or(0), Ordering::Relaxed);
        self.invert_sustain.store(invert_sustain, Ordering::Relaxed);
    }

    /// The keyboard is about to be connected: no note-on until
    /// [`connected`](Self::connected), however long it takes.
    pub fn connecting(&self) {
        self.notes_from.store(u64::MAX, Ordering::Relaxed);
    }

    /// The connection is made (or given up): note-ons pass again after
    /// [`STALE`].
    pub fn connected(&self) {
        self.notes_from.store(self.now_us() + STALE.as_micros() as u64, Ordering::Relaxed);
    }

    fn now_us(&self) -> u64 {
        self.origin.elapsed().as_micros() as u64
    }

    /// The event of a message from the keyboard, if the player takes it.
    pub fn decode(&self, msg: &[u8]) -> Option<Event> {
        self.decode_at(msg, self.now_us())
    }

    fn decode_at(&self, msg: &[u8], now_us: u64) -> Option<Event> {
        let channel = self.channel.load(Ordering::Relaxed);
        let status = *msg.first()?;
        // Channel messages (0x80–0xEF) of another channel are left out.
        if channel != 0 && status < 0xF0 && status & 0x0F != channel - 1 {
            return None;
        }
        match piano_host::decode_midi(msg)? {
            // Played before the connection. The note-offs pass (a key held
            // through a reconnection is let go; without its note-on, one does
            // nothing), and the pedals, whose last position counts.
            Event::NoteOn { velocity: 1.., .. } if now_us < self.notes_from.load(Ordering::Relaxed) => None,
            Event::Control { cc: 64, value } if self.invert_sustain.load(Ordering::Relaxed) => {
                Some(Event::Control { cc: 64, value: 127 - value.min(127) })
            }
            e => Some(e),
        }
    }
}

/// Engine samples per output sample: the engine runs at 44.1/48 kHz behind
/// an output at 88.2–384 kHz (1 when `full_rate`, or at 44.1/48 kHz).
pub fn rate_factor(output_rate: f64, full_rate: bool) -> usize {
    let mut k = 1;
    while !full_rate && k < 8 && output_rate / (2 * k) as f64 >= 44_100.0 {
        k *= 2;
    }
    k
}

pub struct Player {
    /// Current engine, and the replaced ones finishing their notes.
    engine: EngineSlot,
    /// The output's rate (buffers, song and clock count its frames).
    sample_rate: f64,
    /// Output frames per engine sample, and the upsamplers (one per
    /// channel).
    factor: usize,
    up: Vec<Upsampler>,
    /// Channels the output takes at most: the stereo mix in the first two,
    /// or one per microphone when the set-up asks for it and they fit.
    channels: usize,
    /// Upsampled output; its frames `held_at..held_at + held` of the first
    /// `held_ch` channels are computed but not sent yet (the end of the
    /// last engine block).
    ub: Vec<Vec<f32>>,
    held_at: usize,
    held: usize,
    held_ch: usize,
    /// The MIDI file and its transport.
    song: Option<SongPlayer>,
    clock: u64,
    queue: Option<rtrb::Consumer<Event>>,
    all: Vec<TimedEvent>,
    piece: Vec<TimedEvent>,
    /// The engine's output at its rate, per channel.
    buf: Vec<Vec<f32>>,
    stats: Arc<Stats>,
    blackbox: Option<Arc<crate::blackbox::BlackBox>>,
}

impl Player {
    /// `sample_rate` is the output's; the engine runs at `sample_rate /
    /// factor`.
    pub fn new(
        engine: EngineSlot,
        sample_rate: f64,
        factor: usize,
        song: Option<SongPlayer>,
        queue: Option<rtrb::Consumer<Event>>,
        stats: Arc<Stats>,
    ) -> Self {
        let engine_rate = sample_rate / factor as f64;
        let size = if factor > 1 { MAX_BLOCK * factor } else { 0 };
        Self {
            engine,
            sample_rate,
            factor,
            up: (0..MAX_CHANNELS).map(|_| Upsampler::new(engine_rate, factor, MAX_BLOCK)).collect(),
            channels: 2,
            ub: vec![vec![0.0; size]; MAX_CHANNELS],
            held_at: 0,
            held: 0,
            held_ch: 2,
            song,
            clock: 0,
            queue,
            all: Vec::with_capacity(MAX_EVENTS),
            piece: Vec::with_capacity(MAX_EVENTS),
            buf: vec![vec![0.0; MAX_BLOCK]; MAX_CHANNELS],
            stats,
            blackbox: None,
        }
    }

    /// The output has `n` channels (2 to [`MAX_CHANNELS`]). With more than
    /// two, a set-up asking for one output per microphone gets them if they
    /// fit, the channels left over silent; otherwise the stereo mix.
    pub fn with_channels(mut self, n: usize) -> Self {
        self.channels = n.clamp(2, MAX_CHANNELS);
        self
    }

    /// Records every engine block into the flight recorder.
    pub fn with_blackbox(mut self, b: Arc<crate::blackbox::BlackBox>) -> Self {
        self.blackbox = Some(b);
        self
    }

    /// Renders `frames` samples. `input` are events at frames relative to
    /// the buffer, in order; queued events play at its start, file events at
    /// their exact frame. `mirror(frame, event)` sees every event played, in
    /// order; `out(offset, channels)` receives the audio in pieces (the
    /// stereo mix, or one channel per microphone; the output's other
    /// channels are silent).
    pub fn render(
        &mut self,
        frames: usize,
        input: impl Iterator<Item = (u32, Event)>,
        mut out: impl FnMut(usize, &[&[f32]]),
        mut mirror: impl FnMut(u32, Event),
    ) {
        let start = Instant::now();
        self.all.clear();
        if let Some(q) = self.queue.as_mut() {
            while self.all.len() < MAX_EVENTS / 4 {
                match q.pop() {
                    Ok(event) => self.all.push(TimedEvent { frame: 0, event }),
                    Err(_) => break,
                }
            }
        }
        // The notes played from the interface, mirrored with the rest.
        while self.all.len() < MAX_EVENTS * 3 / 8 {
            match self.engine.pop_note() {
                Some(event) => self.all.push(TimedEvent { frame: 0, event }),
                None => break,
            }
        }
        for (frame, event) in input {
            if self.all.len() < MAX_EVENTS / 2 {
                self.all.push(TimedEvent { frame: frame.min(frames as u32 - 1), event });
            }
        }
        // File events due in this buffer (late ones, if it overflowed, at its
        // start).
        let end = self.clock + frames as u64;
        if let Some(song) = self.song.as_mut() {
            let all = &mut self.all;
            song.advance(frames, self.sample_rate, |frame, event| {
                let room = all.len() < MAX_EVENTS;
                if room {
                    all.push(TimedEvent { frame: frame.min(frames as u32 - 1), event });
                }
                room
            });
        }
        // In place, no allocation.
        self.all.sort_unstable_by_key(|e| e.frame);
        for e in &self.all {
            mirror(e.frame, e.event);
        }
        let k = self.factor;
        let (mut done, mut i) = (0, 0);
        // What the last engine block left over.
        if self.held > 0 {
            let n = self.held.min(frames);
            let at = self.held_at;
            let mut it = self.ub.iter();
            let chans: [&[f32]; MAX_CHANNELS] = std::array::from_fn(|_| it.next().map_or(&[][..], |v| &v[at..at + n]));
            out(0, &chans[..self.held_ch]);
            (self.held_at, self.held, done) = (at + n, self.held - n, n);
        }
        while done < frames {
            // Engine samples covering the rest, at most one block.
            let n = (frames - done).div_ceil(k).min(MAX_BLOCK);
            self.piece.clear();
            while i < self.all.len() && (self.all[i].frame as usize) < done + n * k {
                let e = self.all[i];
                let frame = (e.frame as usize).saturating_sub(done) / k;
                self.piece.push(TimedEvent { frame: frame as u32, event: e.event });
                i += 1;
            }
            // One channel per microphone when asked and the output has more
            // than a stereo pair for them (the engine tells a stereo host by
            // its two channels, whatever the number of microphones).
            let separate = self.engine.current().per_mic() && self.channels > 2 && self.engine.channels() <= self.channels;
            let n_ch = if separate { self.channels } else { 2 };
            {
                let mut it = self.buf.iter_mut();
                let mut o: [&mut [f32]; MAX_CHANNELS] = std::array::from_fn(|_| it.next().map_or(&mut [][..], |v| &mut v[..n]));
                self.engine.process_channels(&self.piece, &mut o[..n_ch]);
            }
            if let Some(b) = &self.blackbox {
                let (swap, events) = self.engine.journal();
                b.block(swap, events, &self.buf[0][..n], &self.buf[1][..n]);
            }
            let sent = if k == 1 {
                let mut it = self.buf.iter();
                let chans: [&[f32]; MAX_CHANNELS] = std::array::from_fn(|_| it.next().map_or(&[][..], |v| &v[..n]));
                out(done, &chans[..n_ch]);
                n
            } else {
                for c in 0..n_ch {
                    self.up[c].process(&self.buf[c][..n], &mut self.ub[c][..n * k]);
                }
                let m = (n * k).min(frames - done);
                let mut it = self.ub.iter();
                let chans: [&[f32]; MAX_CHANNELS] = std::array::from_fn(|_| it.next().map_or(&[][..], |v| &v[..m]));
                out(done, &chans[..n_ch]);
                (self.held_at, self.held, self.held_ch) = (m, n * k - m, n_ch);
                m
            };
            done += sent;
        }
        self.clock = end;
        let st = &self.stats;
        let load = start.elapsed().as_secs_f64() * self.sample_rate / frames.max(1) as f64;
        let l4 = (load * 1e4) as u32;
        st.load_max.fetch_max(l4, Ordering::Relaxed);
        st.load_sum.fetch_add(l4, Ordering::Relaxed);
        st.callbacks.fetch_add(1, Ordering::Relaxed);
        st.voices.store(self.engine.active_voices() as u32, Ordering::Relaxed);
        self.engine.report_load(load as f32);
        st.clock.store(self.clock, Ordering::Relaxed);
    }
}

/// Raw MIDI (channel 1) of an event, for the mirror output; None for the
/// engine's own events (parameter changes).
pub fn encode(e: Event) -> Option<[u8; 3]> {
    match e {
        Event::NoteOn { note, velocity } => Some([0x90, note & 0x7f, velocity & 0x7f]),
        Event::NoteOff { note, velocity } => Some([0x80, note & 0x7f, velocity & 0x7f]),
        Event::Control { cc, value } => Some([0xb0, cc & 0x7f, value & 0x7f]),
        Event::AllNotesOff => Some([0xb0, 123, 0]),
        // The interface's hold: not a controller of the keyboard's.
        Event::Param { .. } | Event::Hold { .. } | Event::KeyDown { .. } => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_or_two_microphones_keep_their_own_outputs() {
        use piano_core::mics::Mics;
        use piano_core::{EngineConfig, Quality};
        use piano_params::PianoControl;
        for n in [1, 2] {
            let mut model = piano_core::params::PianoModel::default();
            let sb = model.soundboard.as_mut().unwrap();
            // Panned left: a stereo mix would leave the second channel silent.
            let mut mics = Mics::new(&sb.mics.as_slice()[..n]);
            for m in mics.as_mut_slice() {
                m.pan = -1.0;
            }
            sb.mics = mics;
            sb.outputs_per_mic = true;
            let cfg = EngineConfig { sample_rate: 48_000.0, max_block: MAX_BLOCK, model, quality: Quality::Light, ..Default::default() };
            let (mut control, engine) = piano_control::new(model, cfg);
            let mut player = Player::new(engine, 48_000.0, 1, None, None, Arc::default()).with_channels(MAX_CHANNELS);
            control.play(60, 100);
            let mut peak = [0.0f32; MAX_CHANNELS];
            for _ in 0..40 {
                player.render(
                    256,
                    std::iter::empty(),
                    |_, chans| {
                        assert_eq!(chans.len(), MAX_CHANNELS);
                        for (p, c) in peak.iter_mut().zip(chans) {
                            *p = c.iter().fold(*p, |m, x| m.max(x.abs()));
                        }
                    },
                    |_, _| {},
                );
            }
            assert!(peak[..n].iter().all(|p| *p > 0.0) && peak[n..].iter().all(|p| *p == 0.0), "{n} mics: {peak:?}");
        }
    }

    #[test]
    fn notes_played_from_the_interface_are_mirrored() {
        use piano_core::{EngineConfig, Quality};
        use piano_params::PianoControl;
        let model = piano_core::params::PianoModel::default();
        let cfg = EngineConfig { sample_rate: 48_000.0, max_block: MAX_BLOCK, model, quality: Quality::Light, ..Default::default() };
        let (mut control, engine) = piano_control::new(model, cfg);
        let mut player = Player::new(engine, 48_000.0, 1, None, None, Arc::default());
        let mut mirrored = Vec::new();
        let render = |player: &mut Player, mirrored: &mut Vec<Event>| player.render(256, std::iter::empty(), |_, _| {}, |_, e| mirrored.push(e));
        control.play(60, 100);
        render(&mut player, &mut mirrored);
        let mut obs = piano_core::Observation::default();
        player.engine.current().observe(&mut obs);
        assert!(obs.keys[60].down);
        control.play(60, 0);
        render(&mut player, &mut mirrored);
        assert_eq!(mirrored, [Event::NoteOn { note: 60, velocity: 100 }, Event::NoteOff { note: 60, velocity: 64 }]);
    }

    #[test]
    fn engine_rate_stays_at_48_khz() {
        let f = |rate, full| rate_factor(rate, full);
        assert_eq!([f(44_100.0, false), f(48_000.0, false), f(64_000.0, false)], [1, 1, 1]);
        assert_eq!([f(88_200.0, false), f(96_000.0, false), f(192_000.0, false), f(384_000.0, false)], [2, 2, 4, 8]);
        assert_eq!(f(96_000.0, true), 1);
    }

    /// A song playing from the start (keep the transport while it plays).
    fn song(events: Vec<(f64, Event)>) -> (crate::song::Transport, SongPlayer) {
        let mut t = crate::song::Transport::default();
        let player = t.connect();
        t.load(crate::song::Song::new("test".into(), events), true);
        (t, player)
    }

    /// A few notes through a player: the output, sent in buffers of
    /// `sizes` (cycled), and the engine's rate.
    fn play(rate: f64, factor: usize, sizes: &[usize]) -> Vec<f32> {
        use piano_core::{EngineConfig, Quality};
        let model = piano_core::params::PianoModel::default();
        let cfg = EngineConfig {
            sample_rate: rate / factor as f64,
            max_block: MAX_BLOCK,
            model,
            quality: Quality::Light,
            ..Default::default()
        };
        let (_control, engine) = piano_control::new(model, cfg);
        let at = |s: f64| (s * rate) as u64;
        let (_transport, song) = song(vec![
            (0.01, Event::NoteOn { note: 60, velocity: 90 }),
            (0.0503, Event::NoteOn { note: 67, velocity: 70 }),
            (0.2, Event::NoteOff { note: 60, velocity: 64 }),
        ]);
        let mut player = Player::new(engine, rate, factor, Some(song), None, Arc::default());
        let total = at(0.3) as usize;
        let mut out = vec![0.0; total];
        let mut done = 0;
        for &n in sizes.iter().cycle() {
            let n = n.min(total - done);
            player.render(n, std::iter::empty(), |off, c| out[done + off..done + off + c[0].len()].copy_from_slice(c[0]), |_, _| {});
            done += n;
            if done == total {
                break;
            }
        }
        out
    }

    /// The engine starts its 64-sample sub-blocks at each call, so the
    /// buffers are chosen to give it the same calls: odd sizes leave one
    /// upsampled frame for the next buffer, which then needs one less.
    #[test]
    fn upsampled_output_does_not_depend_on_the_buffers() {
        let a = play(96_000.0, 2, &[256]);
        let b = play(96_000.0, 2, &[255, 257, 1023, 1025]);
        assert!(a.iter().any(|x| x.abs() > 1e-3), "no sound");
        assert_eq!(a, b);
    }

    #[test]
    fn upsampled_output_is_the_engine_at_48_khz() {
        let up = play(96_000.0, 2, &[512]);
        let base = play(48_000.0, 1, &[256]);
        let rms = |x: &[f32]| (x.iter().map(|v| (*v as f64).powi(2)).sum::<f64>() / x.len() as f64).sqrt();
        // Same energy (one output sample in two is an engine sample, the
        // filter's delay aside).
        let ratio = rms(&up) / rms(&base);
        assert!((ratio - 1.0).abs() < 0.01, "{ratio}");
        let delay = Upsampler::new(48_000.0, 2, 1).latency();
        let err: f64 = base.iter().zip(up.iter().skip(delay).step_by(2)).map(|(a, b)| ((a - b) as f64).powi(2)).sum::<f64>();
        let rel = (err / base.len() as f64).sqrt() / rms(&base);
        assert!(rel < 1e-3, "{rel}");
    }

    /// The flight recorder keeps what the engine played, block for block,
    /// in buffers of irregular sizes, a live parameter edited and an
    /// instrument rebuilt on the way, and writes it out; played again, the
    /// recording gives the same output, sample for sample
    /// (`unsampled-piano-render replay` does it from the folder printed).
    #[test]
    fn flight_recorder_keeps_what_was_played() {
        use piano_core::{EngineConfig, Quality};
        use piano_params::{PianoControl, Value};
        let rate = 48_000.0;
        let model = piano_core::params::PianoModel::default();
        let cfg = EngineConfig { sample_rate: rate, max_block: MAX_BLOCK, model, quality: Quality::Light, threads: 2, ..Default::default() };
        let (mut control, engine) = piano_control::new(model, cfg);
        let at = |s: f64| (s * rate) as u64;
        let (_transport, song) = song(vec![
            (0.01, Event::NoteOn { note: 60, velocity: 90 }),
            (0.0503, Event::NoteOn { note: 67, velocity: 70 }),
            (0.0503, Event::NoteOn { note: 76, velocity: 110 }),
            (0.2, Event::NoteOff { note: 60, velocity: 64 }),
            (0.31, Event::NoteOn { note: 67, velocity: 100 }),
            (0.45, Event::Control { cc: 64, value: 127 }),
            (0.5, Event::NoteOn { note: 48, velocity: 60 }),
        ]);
        let bb = Arc::new(crate::blackbox::BlackBox::new());
        bb.start(rate, 2, Quality::Light.name(), model);
        let mut player = Player::new(engine, rate, 1, Some(song), None, Arc::default()).with_blackbox(bb.clone());
        let total = at(0.8) as usize;
        let mut out = vec![0.0; total];
        let mut done = 0;
        let (mut edited, mut rebuilt) = (false, false);
        for &n in [256, 128, 333, 1024, 64, 777].iter().cycle() {
            if done >= at(0.3) as usize && !edited {
                control.set("output_gain_db", Value::Float(-4.0));
                edited = true;
            }
            if done >= at(0.4) as usize && !rebuilt {
                // Not live: rebuilt in the background; the swap comes in
                // when it is ready.
                control.set("hardness", Value::Float(model.hardness * 1.3));
                let t = std::time::Instant::now();
                while control.status_peek().rebuilding {
                    assert!(t.elapsed().as_secs() < 30, "no rebuild");
                    std::thread::sleep(std::time::Duration::from_millis(5));
                }
                rebuilt = true;
            }
            let n = n.min(total - done);
            player.render(n, std::iter::empty(), |off, c| out[done + off..done + off + c[0].len()].copy_from_slice(c[0]), |_, _| {});
            done += n;
            if done == total {
                break;
            }
        }
        let root = std::env::temp_dir().join(format!("piano-blackbox-test-{}", std::process::id()));
        let dir = bb.dump(&root).unwrap().expect("a recording");
        eprintln!("flight recording: {}", dir.display());
        let text = std::fs::read_to_string(dir.join("events.txt")).unwrap();
        // The song's 7, the 3 pedals it releases as it loads, the parameter.
        assert_eq!(text.lines().filter(|l| l.starts_with("E ")).count(), 11);
        assert_eq!(text.lines().filter(|l| l.starts_with("S ")).count(), 1);
        let wav = std::fs::read(dir.join("audio.wav")).unwrap();
        let samples: Vec<f32> = wav[44..].chunks(4).map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect();
        let left: Vec<f32> = samples.iter().step_by(2).copied().collect();
        assert_eq!(left, out);
        assert!(out.iter().any(|x| x.abs() > 1e-3), "no sound");
        // Played again from what was kept.
        let mut runs: Vec<(usize, usize)> = Vec::new();
        let mut events = Vec::new();
        let mut swaps = Vec::new();
        for line in text.lines() {
            let w: Vec<&str> = line.split_whitespace().collect();
            match w.as_slice() {
                ["B", len, count] => runs.push((len.parse().unwrap(), count.parse().unwrap())),
                ["S", t, file] => swaps.push((t.parse().unwrap(), piano_host::load_preset(&dir.join(file)).unwrap())),
                ["E", t, "on", n, v] => events.push((t.parse().unwrap(), Event::NoteOn { note: n.parse().unwrap(), velocity: v.parse().unwrap() })),
                ["E", t, "off", n, v] => events.push((t.parse().unwrap(), Event::NoteOff { note: n.parse().unwrap(), velocity: v.parse().unwrap() })),
                ["E", t, "cc", c, v] => events.push((t.parse().unwrap(), Event::Control { cc: c.parse().unwrap(), value: v.parse().unwrap() })),
                ["E", t, "hold", c, d] => events.push((t.parse().unwrap(), Event::Hold { cc: c.parse().unwrap(), down: *d != "0" })),
                ["E", t, "param", p, v] => {
                    events.push((t.parse().unwrap(), Event::Param { id: piano_core::LiveParam::from_path(p).unwrap(), value: v.parse().unwrap() }))
                }
                _ => {}
            }
        }
        let rec = piano_control::replay::Recording { cfg, runs, events, swaps };
        let [again, _] = piano_control::replay::replay(&rec);
        assert_eq!(again, out);
    }

    #[test]
    fn keyboard_channel_and_pedal() {
        let k = KeyboardInput::default();
        // Every channel, the pedal as it comes.
        assert_eq!(k.decode(&[0x93, 60, 100]), Some(Event::NoteOn { note: 60, velocity: 100 }));
        assert_eq!(k.decode(&[0xB0, 64, 127]), Some(Event::Control { cc: 64, value: 127 }));
        // Channel 4 only (status low nibble 3), the sustain pedal inverted.
        k.set(Some(4), true);
        assert_eq!(k.decode(&[0x90, 60, 100]), None);
        assert_eq!(k.decode(&[0x93, 60, 100]), Some(Event::NoteOn { note: 60, velocity: 100 }));
        assert_eq!(k.decode(&[0xB3, 64, 127]), Some(Event::Control { cc: 64, value: 0 }));
        assert_eq!(k.decode(&[0xB3, 64, 40]), Some(Event::Control { cc: 64, value: 87 }));
        assert_eq!(k.decode(&[0xB3, 67, 127]), Some(Event::Control { cc: 67, value: 127 }));
        k.set(None, false);
        assert_eq!(k.decode(&[0xB5, 64, 127]), Some(Event::Control { cc: 64, value: 127 }));
    }

    #[test]
    fn notes_kept_by_the_keyboard_are_left_out() {
        let k = KeyboardInput::default();
        let on = Some(Event::NoteOn { note: 60, velocity: 100 });
        assert_eq!(k.decode(&[0x90, 60, 100]), on);
        // While connecting, however long it takes: no note-on, but the
        // note-offs (velocity 0 too) and the pedals.
        k.connecting();
        assert_eq!(k.decode_at(&[0x90, 60, 100], 3_600_000_000), None);
        assert_eq!(k.decode(&[0x80, 60, 64]), Some(Event::NoteOff { note: 60, velocity: 64 }));
        assert_eq!(k.decode(&[0x90, 60, 0]), Some(Event::NoteOn { note: 60, velocity: 0 }));
        assert_eq!(k.decode(&[0xB0, 64, 127]), Some(Event::Control { cc: 64, value: 127 }));
        // Then for a moment after the connection.
        k.connected();
        let from = k.notes_from.load(Ordering::Relaxed);
        assert!(from >= STALE.as_micros() as u64 && from < u64::MAX);
        assert_eq!(k.decode_at(&[0x90, 60, 100], from - 1), None);
        assert_eq!(k.decode_at(&[0x90, 60, 100], from), on);
    }
}
