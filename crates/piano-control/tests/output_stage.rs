//! The slot's output stage beyond the limiter: the compressor and the
//! limiter's look-ahead through live parameters, and the loudness in the
//! status (docs/limiter.md).

use piano_core::params::PianoModel;
use piano_core::{EngineConfig, Event, LiveParam, TimedEvent};
use piano_params::PianoControl;

const BS: usize = 256;

/// A loud chord with the model's settings and `params` at its first frame;
/// the output (left), and the status after it.
fn play(model: PianoModel, params: &[(LiveParam, f64)], blocks: usize) -> (Vec<f32>, piano_params::Status, piano_control::Controller, piano_control::EngineSlot) {
    let cfg = EngineConfig { max_block: BS, ..Default::default() };
    let (control, mut slot) = piano_control::new(model, cfg);
    let mut events: Vec<TimedEvent> = params.iter().map(|&(id, value)| TimedEvent { frame: 0, event: Event::Param { id, value: value as f32 } }).collect();
    events.extend([60, 64, 67, 72, 76].iter().map(|&note| TimedEvent { frame: 1, event: Event::NoteOn { note, velocity: 110 } }));
    let mut left = Vec::new();
    for b in 0..blocks {
        let (mut l, mut r) = ([0.0f32; BS], [0.0f32; BS]);
        slot.process_stereo(if b == 0 { &events } else { &[] }, &mut l, &mut r);
        left.extend_from_slice(&l);
    }
    let status = control.status();
    (left, status, control, slot)
}

fn peak(x: &[f32]) -> f32 {
    x.iter().fold(0.0f32, |m, v| m.max(v.abs()))
}

#[test]
fn the_status_carries_the_loudness_and_it_resets() {
    let (_, st, mut control, mut slot) = play(PianoModel::default(), &[], 48_000 / BS);
    let short = st.short_term_lufs.expect("a short-term loudness after a second");
    let integrated = st.integrated_lufs.expect("an integrated loudness");
    assert!(short > -60.0 && short < 0.0, "{short}");
    assert!(integrated > -60.0 && integrated < 0.0, "{integrated}");
    control.reset_loudness();
    // Silence (the chord let go, its tail apart): nothing above the gate
    // once the next blocks have measured.
    for _ in 0..(4 * 48_000 / BS) {
        let (mut l, mut r) = ([0.0f32; BS], [0.0f32; BS]);
        slot.process_stereo(&[TimedEvent { frame: 0, event: Event::Control { cc: 123, value: 0 } }], &mut l, &mut r);
    }
    let st = control.status();
    assert!(st.integrated_lufs.is_none_or(|i| i < integrated - 3.0), "{:?} after the reset", st.integrated_lufs);
}

#[test]
fn the_compressor_lowers_the_loud_attacks_and_reports_it() {
    let hot = PianoModel { output_gain_db: 12.0, limiter: 0.0, ..PianoModel::default() };
    let (dry, st, ..) = play(hot, &[], 24_000 / BS);
    assert_eq!(st.compression_db, 0.0);
    let squeeze = [
        (LiveParam::CompressorEnabled, 1.0),
        (LiveParam::CompressorThresholdDb, -30.0),
        (LiveParam::CompressorRatio, 8.0),
        (LiveParam::CompressorAttackMs, 1.0),
        (LiveParam::CompressorMakeupDb, 0.0),
    ];
    let (wet, st, ..) = play(hot, &squeeze, 24_000 / BS);
    assert!(st.compression_db > 6.0, "{}", st.compression_db);
    assert!(peak(&wet) < 0.7 * peak(&dry), "{} against {}", peak(&wet), peak(&dry));
}

#[test]
fn the_look_ahead_delays_and_keeps_the_ceiling() {
    let hot = PianoModel { output_gain_db: 20.0, ..PianoModel::default() };
    let (plain, ..) = play(hot, &[], 12_000 / BS);
    let (ahead, st, ..) = play(hot, &[(LiveParam::LimiterLookaheadMs, 2.0)], 12_000 / BS);
    let ceiling = 10f32.powf(-1.0 / 20.0);
    assert!(peak(&ahead) <= ceiling * (1.0 + 1e-6), "{}", peak(&ahead));
    assert!(st.limiting_db > 3.0);
    let onset = |x: &[f32]| x.iter().position(|v| v.abs() > 1e-6).unwrap();
    assert_eq!(onset(&ahead), onset(&plain) + 96);
}

/// A change of the output stage applies from its own frame: the look-ahead
/// switched on at the block's last frame leaves the frames before it as
/// they are (review of #110, remark 3), the block a rebuilt instrument
/// comes in included.
#[test]
fn an_output_stage_change_applies_at_its_frame() {
    const N: usize = 1024;
    let run = |param_frame: Option<u32>, swap: bool| {
        let model = PianoModel { output_gain_db: 20.0, ..PianoModel::default() };
        let cfg = EngineConfig { max_block: N, model, ..Default::default() };
        let (_control, mut slot) = piano_control::new(model, cfg);
        let mut left = Vec::new();
        for b in 0..4 {
            let mut events = Vec::new();
            if b == 0 {
                events.push(TimedEvent { frame: 0, event: Event::NoteOn { note: 72, velocity: 120 } });
            }
            if b == 2
                && let Some(f) = param_frame
            {
                events.push(TimedEvent { frame: f, event: Event::Param { id: LiveParam::LimiterLookaheadMs, value: 2.0 } });
            }
            if b == 2 && swap {
                slot.inject(Box::new(piano_core::Engine::new(cfg)));
            }
            let (mut l, mut r) = ([0.0f32; N], [0.0f32; N]);
            slot.process_stereo(&events, &mut l, &mut r);
            left.extend_from_slice(&l);
        }
        left
    };
    for swap in [false, true] {
        let plain = run(None, swap);
        let late = run(Some(N as u32 - 1), swap);
        let early = run(Some(0), swap);
        // Up to the change's frame, nothing differs.
        assert_eq!(&late[..3 * N - 1], &plain[..3 * N - 1], "swap {swap}");
        // At frame 0 it does, from the block's start.
        assert_ne!(&early[2 * N..2 * N + 64], &plain[2 * N..2 * N + 64], "swap {swap}");
    }
}

/// A query that only looks (`status_peek`: the MCP server, a rebuild being
/// waited for) leaves the counters and peaks to the reader that shows them
/// (review of #110, remark 7).
#[test]
fn a_peek_leaves_the_counters_to_the_reader() {
    let model = PianoModel { output_gain_db: 20.0, limiter: 0.0, ..PianoModel::default() };
    let cfg = EngineConfig { max_block: BS, ..Default::default() };
    let (control, mut slot) = piano_control::new(model, cfg);
    let events: Vec<TimedEvent> = [60, 64, 67, 72, 76].iter().map(|&note| TimedEvent { frame: 0, event: Event::NoteOn { note, velocity: 120 } }).collect();
    for b in 0..40 {
        let (mut l, mut r) = ([0.0f32; BS], [0.0f32; BS]);
        slot.process_stereo(if b == 0 { &events } else { &[] }, &mut l, &mut r);
    }
    let peek = control.status_peek();
    assert!(peek.clipped > 0 && peek.peak > 1.0, "{} clipped, peak {}", peek.clipped, peek.peak);
    let read = control.status();
    assert_eq!((read.clipped, read.peak), (peek.clipped, peek.peak));
    let again = control.status();
    assert_eq!((again.clipped, again.peak), (0, 0.0));
}

/// The host resets the processing without a reactivation (playback
/// restarted) while a loud chord rings: what the output stage held does not
/// come out; the delay's length of output after it is silent, whether the
/// delay follows the look-ahead (2 ms) or is held (offline, 5 ms), and the
/// delay is kept (review of #110, remark 34).
#[test]
fn a_reset_empties_the_output_stage_and_keeps_its_delay() {
    for held in [false, true] {
        let hot = PianoModel { output_gain_db: 12.0, limiter_lookahead_ms: 2.0, ..PianoModel::default() };
        let cfg = EngineConfig { max_block: BS, ..Default::default() };
        let (_control, mut slot) = piano_control::new(hot, cfg);
        slot.hold_latency(held);
        let delay = slot.latency_for(&hot);
        assert_eq!(delay, if held { 240 } else { 96 });
        let chord: Vec<TimedEvent> = [60, 64, 67, 72, 76].iter().map(|&note| TimedEvent { frame: 0, event: Event::NoteOn { note, velocity: 110 } }).collect();
        for b in 0..40 {
            let (mut l, mut r) = ([0.0f32; BS], [0.0f32; BS]);
            slot.process_stereo(if b == 0 { &chord } else { &[] }, &mut l, &mut r);
            if b == 39 {
                assert!(peak(&l) > 0.05, "the chord rings before the reset");
            }
        }
        slot.reset_output_stage();
        let (mut l, mut r) = ([0.0f32; BS], [0.0f32; BS]);
        slot.process_stereo(&[], &mut l, &mut r);
        assert_eq!(peak(&l[..delay]), 0.0, "held {held}");
        assert_eq!(peak(&r[..delay]), 0.0, "held {held}");
        // The strings still ring: the sound comes back after the delay.
        assert!(peak(&l[delay..]) > 0.0, "held {held}");
        assert_eq!(slot.latency_for(&hot), delay);
    }
}

/// A live setting edited after a rebuild was asked for and before the new
/// instrument came in (the worker applies it to the new engine, its gain
/// and equaliser settled on it): the flight recording keeps it with the
/// swap, and its replay plays what was played, sample for sample: the
/// output stage's look-ahead and compressor, the engine's output gain and
/// equaliser (review of #110, remark 38).
#[test]
fn a_live_edit_during_a_rebuild_replays_exactly() {
    use piano_params::Value;
    let edits: [(&str, f64); 4] = [("limiter_lookahead_ms", 2.0), ("compressor.enabled", 1.0), ("output_gain_db", 0.0), ("eq.b2.gain_db", 12.0)];
    for (name, value) in edits {
        let mut model = PianoModel { output_gain_db: 12.0, ..PianoModel::default() };
        model.eq.enabled = 1.0;
        let cfg = EngineConfig { max_block: BS, ..Default::default() };
        let (mut control, mut slot) = piano_control::new(model, cfg);
        let mut rec = piano_control::replay::Recording { cfg: EngineConfig { model, ..cfg }, runs: vec![], events: vec![], swaps: vec![] };
        let (mut left, mut start, mut blocks) = (Vec::new(), 0u64, 0usize);
        let mut play = |slot: &mut piano_control::EngineSlot, events: &[TimedEvent], rec: &mut piano_control::replay::Recording| {
            let (mut l, mut r) = ([0.0f32; BS], [0.0f32; BS]);
            slot.process_stereo(events, &mut l, &mut r);
            let (swap, applied) = slot.journal();
            if let Some(m) = swap {
                rec.swaps.push((start, *m));
            }
            rec.events.extend(applied.iter().map(|e| (start + e.frame as u64, e.event)));
            left.extend_from_slice(&l);
            start += BS as u64;
            blocks += 1;
        };
        // A rebuild asked for, then the live edit before it comes in.
        control.set("hardness", Value::Float(0.8));
        control.set(name, Value::Float(value));
        let t = std::time::Instant::now();
        while slot.current().instrument().model.hardness != 0.8 {
            assert!(t.elapsed() < std::time::Duration::from_secs(20), "timed out");
            play(&mut slot, &[], &mut rec);
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        assert!(!rec.swaps.is_empty(), "{name}: the rebuilt instrument came in");
        let chord: Vec<TimedEvent> = [60, 64, 67, 72, 76].iter().map(|&note| TimedEvent { frame: 0, event: Event::NoteOn { note, velocity: 110 } }).collect();
        for b in 0..40 {
            play(&mut slot, if b == 0 { &chord } else { &[] }, &mut rec);
        }
        rec.runs = vec![(BS, blocks)];
        let [replayed, _] = piano_control::replay::replay(&rec);
        assert!(peak(&left) > 0.05, "{name}: the chord plays");
        assert_eq!(replayed, left, "{name}");
    }
}

/// One output per microphone, switched on while playing, then off again:
/// each instrument keeps the outputs it was built for, from its first block
/// to its last note, whatever the other one plays on. The recorder keeps the
/// first two outputs, and the replay gives them back sample for sample.
/// Four microphones, all panned left (the stereo mix leaves the right
/// silent), with room for them and without.
#[test]
fn separate_outputs_switched_while_playing() {
    use piano_params::Value;
    for (channels, separate) in [(8, true), (2, false)] {
        let mut model = PianoModel { output_gain_db: 24.0, ..PianoModel::default() };
        let sb = model.soundboard.as_mut().unwrap();
        assert_eq!((sb.mics.len(), sb.outputs_per_mic), (4, false));
        sb.mics.as_mut_slice().iter_mut().for_each(|m| m.pan = -1.0);
        let cfg = EngineConfig { max_block: BS, channels, model, ..Default::default() };
        let (mut control, mut slot) = piano_control::new(model, cfg);
        let mut rec = piano_control::replay::Recording { cfg, runs: vec![], events: vec![], swaps: vec![] };
        let (mut left, mut right, mut start) = (Vec::new(), Vec::new(), 0u64);
        // As the player: the block, its journal and its first two channels
        // to the recorder. Returns whether an instrument came in, and the
        // peaks of the right channel and of the fourth.
        let mut play = |slot: &mut piano_control::EngineSlot, events: &[TimedEvent]| {
            // (Not silent before: what is not played must be cleared.)
            let mut buf = vec![[1.0f32; BS]; channels];
            slot.process_channels(events, &mut buf.iter_mut().map(|b| &mut b[..]).collect::<Vec<_>>());
            let (swap, applied) = slot.journal();
            rec.swaps.extend(swap.map(|m| (start, *m)));
            rec.events.extend(applied.iter().map(|e| (start + e.frame as u64, e.event)));
            left.extend_from_slice(&buf[0]);
            right.extend_from_slice(&buf[1]);
            start += BS as u64;
            (swap.is_some(), peak(&buf[1]), buf.get(3).map_or(0.0, |b| peak(b)))
        };
        let chord = [48, 60, 64, 67, 72, 76].map(|note| TimedEvent { frame: 0, event: Event::NoteOn { note, velocity: 120 } });
        // Plays `on` with every block until the rebuilt instrument comes in,
        // whose first block it returns.
        let mut switch = |to: bool, on: &[TimedEvent], play: &mut dyn FnMut(&mut piano_control::EngineSlot, &[TimedEvent]) -> (bool, f32, f32)| {
            control.set("soundboard.outputs_per_mic", Value::Bool(to));
            let t = std::time::Instant::now();
            loop {
                let b = play(&mut slot, on);
                if b.0 {
                    return b;
                }
                assert_eq!((b.1 > 0.0, b.2 > 0.0), (!to && separate, !to && separate), "{channels} channels, before {to}");
                assert!(t.elapsed() < std::time::Duration::from_secs(20), "timed out");
                std::thread::sleep(std::time::Duration::from_millis(2));
            }
        };
        // On: the stereo instrument alone, then the new one's first block,
        // its chord on the four outputs at once.
        let first = switch(true, &chord, &mut play);
        assert_eq!((first.1 > 0.0, first.2 > 0.0), (separate, separate), "{channels} channels: {first:?}");
        // Off: the chord held on by the replaced instrument stays on its
        // four outputs under the new one's stereo mix.
        let last = switch(false, &[], &mut play);
        assert_eq!((last.1 > 0.0, last.2 > 0.0), (separate, separate), "{channels} channels: {last:?}");
        for _ in 0..40 {
            let b = play(&mut slot, &[]);
            assert_eq!((b.1 > 0.0, b.2 > 0.0), (separate, separate), "{channels} channels: {b:?}");
        }
        rec.runs = vec![(BS, left.len() / BS)];
        assert!(peak(&left) > 0.05 && (peak(&right) > 0.05) == separate, "{channels} channels");
        let [l, r] = piano_control::replay::replay(&rec);
        assert!(l == left && r == right, "{channels} channels");
    }
}

/// A value that is not finite typed into a live setting (the compressor's
/// ratio, the look-ahead) is refused: the model (what is saved) keeps the
/// previous one, and the error says why (review of #110, remark 41).
#[test]
fn a_value_that_is_not_finite_keeps_the_previous_setting() {
    use piano_params::Value;
    let (mut control, _slot) = piano_control::new(PianoModel::default(), EngineConfig { max_block: BS, ..Default::default() });
    control.set("compressor.ratio", Value::Float(6.0));
    for path in ["compressor.ratio", "limiter_lookahead_ms"] {
        let before = control.model();
        control.set(path, Value::Float(f64::INFINITY));
        assert_eq!(control.model(), before, "{path}");
    }
    assert_eq!(control.model().compressor.ratio, 6.0);
    assert!(control.status().error.is_some_and(|e| e.contains("not a finite number")));
}
