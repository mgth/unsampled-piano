//! What the interface needs from a running instrument. Implemented by the
//! standalone player and by the plugin wrapper (where edits go through the
//! host, which records automation between `begin_edit` and `end_edit`).

use std::time::Duration;

use piano_core::params::PianoModel;

use crate::midi::MidiLearn;
use crate::Value;

pub trait PianoControl {
    /// The model as edited: ahead of the sound while a rebuild is pending.
    fn model(&self) -> PianoModel;
    /// A gesture on one parameter (slider drag) starts.
    fn begin_edit(&mut self, path: &str);
    /// Live parameters reach the engine at once; the others schedule a
    /// rebuild once the edits pause.
    fn set(&mut self, path: &str, value: Value);
    fn end_edit(&mut self, path: &str);
    /// Replaces the whole model (preset load): a single rebuild.
    fn load(&mut self, model: PianoModel);
    /// The status; the counters and peaks (clipping, peak, load, gain
    /// reductions) are those since the last call, which takes them: one
    /// reader shows them (the interface's status bar, the player's report).
    fn status(&self) -> Status;
    /// The status without taking the counters and peaks from that reader:
    /// for queries that only look (a rebuild under way, a build's time).
    fn status_peek(&self) -> Status {
        self.status()
    }
    /// MIDI learn, when the host receives MIDI controllers.
    fn midi(&mut self) -> Option<&mut MidiLearn> {
        None
    }
    /// What the engine is doing now (keys, dampers, string energies, board
    /// motion), for the interface's live view; None when the host does
    /// not report it.
    fn observe(&self) -> Option<piano_core::Observation> {
        None
    }
    /// A key played from the interface (the live view's keys): a
    /// `velocity` of 1–127 strikes `note`, 0 lets it go. Nothing where the
    /// host gives no way to the engine.
    fn play(&mut self, note: u8, velocity: u8) {
        let _ = (note, velocity);
    }
    /// A pedal held down from the interface (the live view's pedals), or
    /// let go: MIDI controller `cc` (64 sustain, 66 middle, 67 soft). Held,
    /// it stays down whatever the controller says; let go, the
    /// controller's own value applies again ([`piano_core::Event::Hold`]).
    /// Nothing where the host gives no way to the engine.
    fn hold_pedal(&mut self, cc: u8, down: bool) {
        let _ = (cc, down);
    }
    /// Starts the integrated loudness again ([`Status::integrated_lufs`]).
    fn reset_loudness(&mut self) {}
    /// Whether a controller may be learnt for `path` (a plugin leaves its
    /// automatable parameters to the host's own MIDI mapping).
    fn midi_learnable(&self, path: &str) -> bool {
        let _ = path;
        true
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Status {
    /// An instrument is being built, or edits wait for one.
    pub rebuilding: bool,
    /// Duration of the last instrument build.
    pub last_build: Option<Duration>,
    pub voices: u32,
    /// Audio callback time over buffer duration (max of the last period).
    pub load: f32,
    /// Note-ons ignored as duplicates since the start: the keyboard reaches
    /// the piano twice (two channels, two connections).
    pub doubled_notes: u32,
    /// Since the last status: samples sent above full scale (they clip
    /// further down the chain), the output's peak (linear) and the
    /// limiter's largest gain reduction (dB).
    pub clipped: u32,
    pub peak: f32,
    pub limiting_db: f32,
    /// Since the last status: the compressor's largest gain reduction (dB).
    pub compression_db: f32,
    /// The output's loudness (EBU R128, LUFS): the last 3 s, and integrated
    /// since the start or [`PianoControl::reset_loudness`]. None where the
    /// host does not measure it, or before there is any.
    pub short_term_lufs: Option<f32>,
    pub integrated_lufs: Option<f32>,
    /// Last error (preset, build), for display.
    pub error: Option<String>,
}
