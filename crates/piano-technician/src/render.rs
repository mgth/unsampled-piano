//! The model's notes, rendered as the bench renders them: close microphones
//! in a studio, played on the Disklavier's velocity scale, each note alone
//! in a fresh engine.

use piano_core::{instrument::Instrument, params::PianoModel, Engine, EngineConfig, Event, Quality, TimedEvent};
use std::sync::Arc;

pub const SR: u32 = 48_000;
/// Key held, then released: the measures stop at 3.3 s.
pub const HOLD: f64 = 3.5;
pub const TAIL: f64 = 0.5;
/// The second protocol, for the release measures only: the key released
/// 2 s after the note-on, as Liang's and MAPS's Disklavier notes are, and
/// the render stopped once the 250 ms after it are in (with a margin to
/// find the release).
pub const RELEASE_HOLD: f64 = 2.0;
pub const RELEASE_TAIL: f64 = 0.5;
pub const BLOCK: usize = 128;

/// The bench's layers: (layer, name, MIDI velocity).
pub const LAYERS: [(u8, &str, u8); 3] = [(4, "pp", 45), (8, "mf", 56), (13, "ff", 100)];
pub const LOW: u8 = 21;
pub const HIGH: u8 = 108;

/// The engine quality of the passes' renders (the compare tool's default).
pub const QUALITY: Quality = Quality::Full;

/// The bench's listening, laid over every instrument it renders: close
/// microphones, a studio, the Disklavier's velocity scale
/// (tools/bench.py LISTENING, PLAYBACK). Paths from the repository's root,
/// and the files' text, built in.
pub const LISTENING: [(&str, &str); 3] = [
    ("archive/presets/listening/Microphones/close.toml", include_str!("../../../archive/presets/listening/Microphones/close.toml")),
    ("archive/presets/listening/Room/studio.toml", include_str!("../../../archive/presets/listening/Room/studio.toml")),
    ("archive/presets/touch/disklavier_playback.toml", include_str!("../../../archive/presets/touch/disklavier_playback.toml")),
];

/// The Simple page's macros that belong to the listening and the touch,
/// not to the piano (the lid, the room's level, the spread of hammer
/// speeds), put back to none: the bench sets those itself. The others
/// (tone, sustain, size…) are the instrument's and stay.
pub fn without_listening_macros(mut m: PianoModel) -> PianoModel {
    m.macros.lid = 0.0;
    m.macros.space = 0.0;
    m.macros.touch = 0.0;
    m
}

/// An instrument as the bench hears it, whatever listening it was played
/// with: its microphones, lid, room, touch and output equaliser put back to
/// the default ones (the Simple page's lid, space and touch included), then
/// [`LISTENING`] laid over it. A hammer's place is the piano's: it must not
/// depend on where one listens from.
pub fn bench_model(model: &PianoModel) -> Result<PianoModel, String> {
    let default = PianoModel::default();
    let mut m = without_listening_macros(piano_host::with_listening(model, &default));
    m.velocity = default.velocity;
    m.eq = default.eq;
    for (path, text) in LISTENING {
        m = piano_host::overlay_preset(&m, text).map_err(|e| format!("{path}: {e}"))?;
    }
    Ok(m)
}

pub struct Renderer {
    inst: Arc<Instrument>,
    quality: Quality,
}

/// Heard in stereo.
fn config(quality: Quality) -> EngineConfig {
    EngineConfig { sample_rate: SR as f64, max_block: BLOCK, quality, channels: 2, ..Default::default() }
}

impl Renderer {
    pub fn new(model: &PianoModel, quality: Quality) -> Self {
        Self { inst: Arc::new(config(quality).instrument(model)), quality }
    }

    /// Stereo channels of one note, held [`HOLD`] s.
    pub fn note(&self, midi: u8, velocity: u8) -> [Vec<f32>; 2] {
        self.render(midi, velocity, HOLD, TAIL)
    }

    /// The same note released [`RELEASE_HOLD`] s after the note-on.
    pub fn note_released(&self, midi: u8, velocity: u8) -> [Vec<f32>; 2] {
        self.render(midi, velocity, RELEASE_HOLD, RELEASE_TAIL)
    }

    /// The first `secs` s of a note, the key still down: what a measure of
    /// the attack alone needs (the retouch's loudness at the player).
    pub fn note_start(&self, midi: u8, velocity: u8, secs: f64) -> [Vec<f32>; 2] {
        self.render(midi, velocity, secs, 0.0)
    }

    fn render(&self, midi: u8, velocity: u8, hold: f64, tail: f64) -> [Vec<f32>; 2] {
        let mut engine = Engine::with_instrument(config(self.quality), self.inst.clone());
        let total = ((hold + tail) * SR as f64).ceil() as usize;
        let frames = total.next_multiple_of(BLOCK);
        let (mut l, mut r) = (vec![0.0f32; frames], vec![0.0f32; frames]);
        let off = (hold * SR as f64).round() as usize;
        for (bi, (bl, br)) in l.chunks_mut(BLOCK).zip(r.chunks_mut(BLOCK)).enumerate() {
            let start = bi * BLOCK;
            let mut ev = Vec::new();
            if start == 0 {
                ev.push(TimedEvent { frame: 0, event: Event::NoteOn { note: midi, velocity } });
            }
            if (start..start + BLOCK).contains(&off) {
                ev.push(TimedEvent { frame: (off - start) as u32, event: Event::NoteOff { note: midi, velocity: 64 } });
            }
            engine.process_stereo(&ev, bl, br);
        }
        l.truncate(total);
        r.truncate(total);
        [l, r]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bench_hears_every_instrument_the_same_way() {
        let plain = bench_model(&PianoModel::default()).unwrap();
        let mut played = PianoModel::default();
        played.velocity.curve = 1.3;
        played.eq.enabled = 1.0 - plain.eq.enabled;
        played.room.enabled = !plain.room.enabled;
        played.macros.lid = -1.0;
        played.macros.space = 1.0;
        played.macros.touch = 1.0;
        let heard = bench_model(&played).unwrap();
        assert!(heard == plain, "listening, touch and desk are the bench's");
        // As the instrument is built: the macros applied.
        let (h, p) = (heard.with_macros(), plain.with_macros());
        assert!(h == p, "the Simple page's lid, space and touch too");
        assert_eq!(h.velocity.hammer_speed(100), p.velocity.hammer_speed(100));
        // The instrument's own macros stay.
        played.macros.tone = 0.5;
        assert_eq!(bench_model(&played).unwrap().macros.tone, 0.5);
        assert_eq!(plain.velocity.vmax, 4.4, "the Disklavier's velocity scale");
        assert!(bench_model(&plain).unwrap() == plain, "laid twice, the same");
    }
}
