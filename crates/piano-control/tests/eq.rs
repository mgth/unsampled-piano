//! The recording chain's equaliser (piano_core::eq) switches live: a band
//! set through `Event::Param` filters the output from its sub-block on,
//! exactly as the stage does on its own, and switched off the output is the
//! flat one again, bit for bit.

use piano_core::eq::{Band, Eq, EqStage};
use piano_core::params::PianoModel;
use piano_core::{EngineConfig, Event, LiveParam, TimedEvent};

const BS: usize = 256;
const BLOCKS: usize = 80;
const OFF_AT: usize = 40;

/// A mezzo-forte chord through the slot, the limiter off; `events[b]` sent
/// with block `b`.
fn play(events: &[(usize, Vec<TimedEvent>)]) -> [Vec<f32>; 2] {
    let model = PianoModel { limiter: 0.0, ..PianoModel::default() };
    let cfg = EngineConfig { max_block: BS, ..Default::default() };
    let (_control, mut slot) = piano_control::new(model, cfg);
    let chord: Vec<TimedEvent> = [48, 60, 64, 67, 76].iter().map(|&note| TimedEvent { frame: 0, event: Event::NoteOn { note, velocity: 80 } }).collect();
    let (mut left, mut right) = (Vec::new(), Vec::new());
    for b in 0..BLOCKS {
        let mut ev: Vec<TimedEvent> = events.iter().filter(|e| e.0 == b).flat_map(|e| e.1.iter().copied()).collect();
        if b == 0 {
            ev.extend(&chord);
        }
        ev.sort_by_key(|e| e.frame);
        let (mut l, mut r) = ([0.0f32; BS], [0.0f32; BS]);
        slot.process_stereo(&ev, &mut l, &mut r);
        left.extend_from_slice(&l);
        right.extend_from_slice(&r);
    }
    [left, right]
}

fn param(id: LiveParam, value: f32) -> TimedEvent {
    TimedEvent { frame: 0, event: Event::Param { id, value } }
}

#[test]
fn the_equaliser_switches_live() {
    let flat = play(&[]);
    let eq_events = vec![param(LiveParam::EqB2Freq, 1000.0), param(LiveParam::EqB2GainDb, 12.0)];
    let eqd = play(&[(0, eq_events), (OFF_AT, vec![param(LiveParam::EqEnabled, 0.0)])]);
    let split = OFF_AT * BS;
    // Up to the switch: the flat output through the stage alone.
    let eq = Eq { b2: Band { freq: 1000.0, gain_db: 12.0, q: 1.0 }, ..Eq::FLAT };
    let mut expected = flat.clone();
    let mut stage = EqStage::new(48_000.0);
    {
        let [l, r] = &mut expected;
        let mut chans: [&mut [f32]; 2] = [&mut l[..split], &mut r[..split]];
        for k in (0..split).step_by(64) {
            stage.process(&eq, &mut chans, k, k + 64);
        }
    }
    for c in 0..2 {
        assert!(flat[c][..split].iter().zip(&eqd[c][..split]).any(|(a, b)| a != b), "channel {c}: the band changed nothing");
        assert!(expected[c][..split].iter().zip(&eqd[c][..split]).all(|(a, b)| a.to_bits() == b.to_bits()), "channel {c}: not the stage's output");
        // Switched off: the flat output again.
        assert!(flat[c][split..].iter().zip(&eqd[c][split..]).all(|(a, b)| a.to_bits() == b.to_bits()), "channel {c}: off is not flat");
    }
}

#[test]
fn a_band_at_zero_db_changes_nothing() {
    let flat = play(&[]);
    let moved = play(&[(0, vec![param(LiveParam::EqB2Freq, 1000.0), param(LiveParam::EqLowQ, 2.0), param(LiveParam::EqEnabled, 1.0)])]);
    for c in 0..2 {
        assert!(flat[c].iter().zip(&moved[c]).all(|(a, b)| a.to_bits() == b.to_bits()), "channel {c}");
    }
}
