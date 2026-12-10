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
