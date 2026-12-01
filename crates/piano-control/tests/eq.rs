//! The recording chain's equaliser (piano_core::eq) switches live: a band
//! set through `Event::Param` filters the output from its event's frame on,
//! exactly as the stage does on its own, its changes ramp over
//! `eq::RAMP_S`, switched off the output is the flat one again, bit for
//! bit, once the ramp has run out, and none of it depends on the caller's
//! block size.

use piano_core::eq::{Band, Eq, EqStage, RAMP_S};
use piano_core::params::PianoModel;
use piano_core::{EngineConfig, Event, LiveParam, TimedEvent};

const SR: f64 = 48_000.0;
const BS: usize = 256;
const BLOCKS: usize = 80;
const OFF_AT: usize = 40;

/// A mezzo-forte chord through the slot, the limiter off, in blocks of
/// `bs`; `events` at absolute frames (sorted).
fn play_in(bs: usize, events: &[(usize, Event)]) -> [Vec<f32>; 2] {
    play_with(PianoModel { limiter: 0.0, ..PianoModel::default() }, bs, events)
}

fn play_with(model: PianoModel, bs: usize, events: &[(usize, Event)]) -> [Vec<f32>; 2] {
    let cfg = EngineConfig { max_block: bs, ..Default::default() };
    let (_control, mut slot) = piano_control::new(model, cfg);
    let chord = [48, 60, 64, 67, 76].map(|note| (0, Event::NoteOn { note, velocity: 80 }));
    let mut all: Vec<(usize, Event)> = chord.iter().chain(events).copied().collect();
    all.sort_by_key(|e| e.0);
    let (mut left, mut right) = (Vec::new(), Vec::new());
    for b in 0..BLOCKS * BS / bs {
        let ev: Vec<TimedEvent> = all.iter().filter(|e| e.0 / bs == b).map(|&(f, event)| TimedEvent { frame: (f % bs) as u32, event }).collect();
        let (mut l, mut r) = (vec![0.0f32; bs], vec![0.0f32; bs]);
        slot.process_stereo(&ev, &mut l, &mut r);
        left.extend_from_slice(&l);
        right.extend_from_slice(&r);
    }
    [left, right]
}

fn play(events: &[(usize, Event)]) -> [Vec<f32>; 2] {
    play_in(BS, events)
}

fn param(frame: usize, id: LiveParam, value: f32) -> (usize, Event) {
    (frame, Event::Param { id, value })
}

fn bits(a: &[f32], b: &[f32]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(x, y)| x.to_bits() == y.to_bits())
}

#[test]
fn the_equaliser_switches_live() {
    let flat = play(&[]);
    let split = OFF_AT * BS;
    let eqd = play(&[param(0, LiveParam::EqB2Freq, 1000.0), param(0, LiveParam::EqB2GainDb, 12.0), param(split, LiveParam::EqEnabled, 0.0)]);
    // The flat output through the stage alone, switched off at the split.
    let eq = Eq { b2: Band { freq: 1000.0, gain_db: 12.0, q: 1.0 }, ..Eq::FLAT };
    let off = Eq { enabled: 0.0, ..eq };
    let mut expected = flat.clone();
    let mut stage = EqStage::new(SR);
    {
        let [l, r] = &mut expected;
        let mut chans: [&mut [f32]; 2] = [&mut l[..], &mut r[..]];
        for k in (0..BLOCKS * BS).step_by(64) {
            stage.process(if k < split { &eq } else { &off }, &mut chans, k, k + 64);
        }
    }
    let ramp = (RAMP_S * SR).round() as usize;
    for c in 0..2 {
        assert!(flat[c][..split].iter().zip(&eqd[c][..split]).any(|(a, b)| a != b), "channel {c}: the band changed nothing");
        assert!(bits(&expected[c], &eqd[c]), "channel {c}: not the stage's output");
        // Switched off: the flat output again once the ramp has run out.
        assert!(!bits(&flat[c][split..split + ramp], &eqd[c][split..split + ramp]), "channel {c}: no ramp");
        assert!(bits(&flat[c][split + ramp..], &eqd[c][split + ramp..]), "channel {c}: off is not flat");
    }
}

#[test]
fn a_band_at_zero_db_changes_nothing() {
    let flat = play(&[]);
    let moved = play(&[param(0, LiveParam::EqB2Freq, 1000.0), param(0, LiveParam::EqLowQ, 2.0), param(0, LiveParam::EqEnabled, 1.0)]);
    for c in 0..2 {
        assert!(bits(&flat[c], &moved[c]), "channel {c}");
    }
}

/// A change takes effect from its own frame, not from its sub-block's
/// start: one at frame 63 of the first sub-block leaves frames 0–62 as
/// they were.
#[test]
fn a_change_applies_from_its_frame() {
    let flat = play(&[]);
    let at = 63;
    let eqd = play(&[param(0, LiveParam::EqB2Freq, 1000.0), param(at, LiveParam::EqB2GainDb, 12.0)]);
    for c in 0..2 {
        assert!(bits(&flat[c][..at], &eqd[c][..at]), "channel {c}: changed before its frame");
        assert!(!bits(&flat[c][at..], &eqd[c][at..]), "channel {c}: changed nothing");
    }
}

/// Two changes within one sub-block both count: +12 dB at frame 8, back
/// to 0 dB at frame 48, is not the flat output.
#[test]
fn changes_within_a_sub_block_all_count() {
    let flat = play(&[]);
    let eqd = play(&[param(0, LiveParam::EqB2Freq, 1000.0), param(8, LiveParam::EqB2GainDb, 12.0), param(48, LiveParam::EqB2GainDb, 0.0)]);
    for c in 0..2 {
        assert!(bits(&flat[c][..8], &eqd[c][..8]), "channel {c}");
        assert!(!bits(&flat[c], &eqd[c]), "channel {c}: the short boost changed nothing");
    }
}

/// The same events give the same output whatever the caller's block size.
#[test]
fn the_output_does_not_depend_on_the_block_size() {
    let events = [
        param(0, LiveParam::EqB3Freq, 3000.0),
        param(100, LiveParam::EqB3GainDb, 9.0),
        param(300, LiveParam::EqHighGainDb, -6.0),
        param(301, LiveParam::EqB3Q, 4.0),
        param(1000, LiveParam::EqB3GainDb, 0.0),
        param(5000, LiveParam::EqEnabled, 0.0),
        param(5500, LiveParam::EqEnabled, 1.0),
    ];
    let a = play_in(64, &events);
    let b = play_in(256, &events);
    for c in 0..2 {
        assert!(bits(&a[c], &b[c]), "channel {c}");
    }
}

/// An engine built with an equaliser in its preset has it from its first
/// sample, with no ramp: the flat output through a settled stage.
#[test]
fn an_equaliser_in_the_preset_applies_from_the_first_sample() {
    let flat = play(&[]);
    let eq = Eq { b2: Band { freq: 1000.0, gain_db: 6.0, q: 1.0 }, low: Band { freq: 150.0, gain_db: -3.0, q: 0.707 }, ..Eq::FLAT };
    let eqd = play_with(PianoModel { limiter: 0.0, eq, ..PianoModel::default() }, BS, &[]);
    let mut expected = flat.clone();
    let mut stage = EqStage::settled(SR, &eq);
    {
        let [l, r] = &mut expected;
        let mut chans: [&mut [f32]; 2] = [&mut l[..], &mut r[..]];
        for k in (0..BLOCKS * BS).step_by(64) {
            stage.process(&eq, &mut chans, k, k + 64);
        }
    }
    for c in 0..2 {
        assert!(bits(&expected[c], &eqd[c]), "channel {c}");
    }
}
