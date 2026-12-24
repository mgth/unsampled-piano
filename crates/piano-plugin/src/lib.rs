//! The physical piano as a CLAP / VST3 instrument (nice-plug).
//!
//! The host plays the engine slot of piano-control: notes and pedals from
//! its MIDI input, the live parameters from its automatable parameters
//! (sent as `Event::Param` when they change). Everything else in the
//! instrument is state saved with the project: editing it rebuilds the
//! instrument in the background while the notes keep playing. The editor
//! is piano-ui; a supervising thread polls the controller (MIDI learn,
//! restored states) when it is closed.

mod editor;
mod params;
mod supervisor;

use std::num::NonZeroU32;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use nice_plug::midi::Key;
use nice_plug::prelude::*;
use nice_plug_egui::{EguiEditor, EguiEditorState, RepaintNotifier};
use piano_control::slot::MAX_CHANNELS;
use piano_control::{Controller, EngineSlot};
use piano_core::{EngineConfig, Event, TimedEvent};

pub use params::PianoParams;

/// Engine block; host buffers are rendered in pieces of this size.
const MAX_BLOCK: usize = 1024;
const MAX_EVENTS: usize = 1024;

/// What the plugin, its editor and the supervising thread share.
pub struct Shared {
    pub params: Arc<PianoParams>,
    /// The non-real-time side of the instrument, once the host activated it.
    pub control: Mutex<Option<Controller>>,
    pub repaint: RepaintNotifier,
    stop: AtomicBool,
}

pub struct Piano {
    shared: Arc<Shared>,
    slot: Option<EngineSlot>,
    sample_rate: f64,
    /// Live parameter values last sent to the engine.
    sent: Vec<f32>,
    events: Vec<TimedEvent>,
    piece: Vec<TimedEvent>,
    editor_state: Arc<EguiEditorState>,
    supervisor: Option<std::thread::JoinHandle<()>>,
}

impl Default for Piano {
    fn default() -> Self {
        let params = Arc::new(PianoParams::default());
        let shared = Arc::new(Shared {
            params,
            control: Mutex::new(None),
            repaint: RepaintNotifier::new(),
            stop: AtomicBool::new(false),
        });
        Self {
            shared,
            slot: None,
            sample_rate: 48_000.0,
            sent: Vec::new(),
            events: Vec::with_capacity(MAX_EVENTS),
            piece: Vec::with_capacity(MAX_EVENTS),
            editor_state: editor::state(),
            supervisor: None,
        }
    }
}

impl Drop for Piano {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.supervisor.take() {
            let _ = t.join();
        }
    }
}

impl Plugin for Piano {
    const NAME: &'static str = "Unsampled Piano";
    const VENDOR: &'static str = "mgth";
    const URL: &'static str = "https://github.com/mgth/unsampled-piano";
    const EMAIL: &'static str = "";
    const VERSION: &'static str = env!("CARGO_PKG_VERSION");

    // Stereo; or, for one output per microphone (the listening set-up's
    // `outputs_per_mic`), microphones 1–2 on the main output and 3–8 on
    // three auxiliary pairs (the stereo mix on the main output otherwise).
    const AUDIO_IO_LAYOUTS: &'static [AudioIOLayout] = &[
        AudioIOLayout { main_input_channels: None, main_output_channels: NonZeroU32::new(2), ..AudioIOLayout::const_default() },
        AudioIOLayout {
            main_input_channels: None,
            main_output_channels: NonZeroU32::new(2),
            aux_output_ports: &[new_nonzero_u32(2); 3],
            names: PortNames { layout: Some("Multi-out (one per microphone)"), main_input: None, main_output: Some("Mics 1-2"), aux_inputs: &[], aux_outputs: &["Mics 3-4", "Mics 5-6", "Mics 7-8"] },
            ..AudioIOLayout::const_default()
        },
    ];
    // Notes, and the pedals as controllers.
    const MIDI_INPUT: MidiConfig = MidiConfig::MidiCCs;
    const INPUT_EVENT_CAPACITY: usize = MAX_EVENTS;

    type Editor = EguiEditor<editor::PianoEditor>;
    type SysExMessage = ();
    type BackgroundTask = ();

    fn params(&self) -> Arc<dyn Params> {
        self.shared.params.clone()
    }

    /// A state saved before a host parameter existed: see
    /// [`params::fill_missing_output_stage`].
    fn filter_state(state: &mut PluginState) {
        params::fill_missing_output_stage(state);
    }

    fn editor(&mut self, _async_executor: AsyncExecutor<Self>) -> Option<Self::Editor> {
        editor::create(self.shared.clone(), self.editor_state.clone())
    }

    /// Builds the instrument for the host's sample rate (≈ 0.1 s), from the
    /// state the host restored if any.
    fn activate(
        &mut self,
        layout: &AudioIOLayout,
        buffer_config: &BufferConfig,
        context: &mut impl ActivateContext<Self>,
    ) -> bool {
        let params = &self.shared.params;
        params.restored.store(false, Ordering::Release);
        let model = params.model();
        self.sample_rate = buffer_config.sample_rate as f64;
        // (A stereo layout gets an instrument built for the stereo mix.)
        let channels = layout.main_output_channels.map_or(0, |n| n.get()) + layout.aux_output_ports.iter().map(|n| n.get()).sum::<u32>();
        let cfg = EngineConfig { sample_rate: self.sample_rate, max_block: MAX_BLOCK, model, channels: channels as usize, ..Default::default() };
        let (mut control, mut slot) = piano_control::new(model, cfg);
        control.set_midi_map(params.midi.read().unwrap().clone());
        // The engine starts with the model, live values included.
        self.sent = params.live.iter().map(|(_, p)| p.value()).collect();
        *self.shared.control.lock().unwrap() = Some(control);
        // The limiter's look-ahead delays the output: the host aligns the
        // track with the delay reported here, and only here: a change while
        // playing (CLAP) would make the host restart the plugin, and a
        // restart builds a fresh instrument, dropping held notes and
        // ringing strings. Playing, it is the delay the settings ask for
        // now, and a look-ahead changed meanwhile takes effect at once, the
        // host's compensation following at the next activation. Rendering
        // offline, the delay is held at the longest look-ahead whatever
        // the settings and their automation, so the export stays aligned.
        // CLAP only: nice-plug 0.4.2's VST3 wrapper hands the previous
        // process mode to the activation (setupProcessing stores the mode
        // it is leaving), which would delay live playing by 5 ms after an
        // export; VST3 reports the settings' delay in every mode.
        let offline = buffer_config.process_mode == ProcessMode::Offline && context.plugin_api() == PluginApi::Clap;
        slot.hold_latency(offline);
        context.set_latency_samples(slot.latency_for(&model) as u32);
        self.slot = Some(slot);
        if self.supervisor.is_none() {
            let shared = self.shared.clone();
            self.supervisor = Some(std::thread::spawn(move || supervisor::run(&shared)));
        }
        true
    }

    /// The host resets the processing without a reactivation (playback
    /// restarted): the output stage's delay starts from silence again, its
    /// latency kept.
    fn reset(&mut self) {
        if let Some(slot) = self.slot.as_mut() {
            slot.reset_output_stage();
        }
    }

    fn process(
        &mut self,
        buffer: &mut Buffer,
        aux: &mut AuxiliaryBuffers,
        context: &mut impl ProcessContext<Self>,
    ) -> ProcessStatus {
        let start = Instant::now();
        let frames = buffer.samples();
        let Some(slot) = self.slot.as_mut() else {
            for ch in buffer.as_slice() {
                ch.fill(0.0);
            }
            return ProcessStatus::Normal;
        };
        self.events.clear();
        // Automation and edits of the live parameters, at the block's start.
        for ((id, p), sent) in self.shared.params.live.iter().zip(self.sent.iter_mut()) {
            let v = p.value();
            if v != *sent {
                *sent = v;
                self.events.push(TimedEvent { frame: 0, event: Event::Param { id: *id, value: v } });
            }
        }
        while let Some(e) = context.next_event() {
            let (timing, event) = match e {
                NoteEvent::NoteOn { timing, key: Key::Number(note), velocity, .. } => {
                    (timing, Event::NoteOn { note, velocity: ((velocity * 127.0).round() as u8).clamp(1, 127) })
                }
                NoteEvent::NoteOff { timing, key: Key::Number(note), velocity, .. } => {
                    (timing, Event::NoteOff { note, velocity: (velocity * 127.0).round().clamp(0.0, 127.0) as u8 })
                }
                // Every key released (CLAP wildcard).
                NoteEvent::NoteOff { timing, key: Key::Wildcard, .. } => (timing, Event::AllNotesOff),
                NoteEvent::MidiCC { timing, cc, value, .. } => {
                    (timing, Event::Control { cc, value: (value * 127.0).round().clamp(0.0, 127.0) as u8 })
                }
                _ => continue,
            };
            if self.events.len() < MAX_EVENTS {
                self.events.push(TimedEvent { frame: timing.min(frames.saturating_sub(1) as u32), event });
            }
        }
        // The main pair, then the auxiliary outputs' channels (multi-out).
        let main = buffer.as_slice().iter_mut().take(2).map(|c| &mut **c);
        let mut chans = main.chain(aux.outputs.iter_mut().flat_map(|b| b.as_slice().iter_mut().map(|c| &mut **c)));
        let mut outs: [&mut [f32]; MAX_CHANNELS] = std::array::from_fn(|_| chans.next().unwrap_or(&mut []));
        let n_out = outs.iter().take_while(|c| c.len() >= frames).count();
        if n_out < 2 {
            return ProcessStatus::Normal;
        }
        let (mut done, mut i) = (0, 0);
        while done < frames {
            let n = (frames - done).min(MAX_BLOCK);
            self.piece.clear();
            while i < self.events.len() && (self.events[i].frame as usize) < done + n {
                let e = self.events[i];
                self.piece.push(TimedEvent { frame: e.frame - done as u32, event: e.event });
                i += 1;
            }
            let mut it = outs[..n_out].iter_mut();
            let mut piece: [&mut [f32]; MAX_CHANNELS] = std::array::from_fn(|_| it.next().map_or(&mut [][..], |c| &mut c[done..done + n]));
            slot.process_channels(&self.piece, &mut piece[..n_out]);
            done += n;
        }
        slot.report_load((start.elapsed().as_secs_f64() * self.sample_rate / frames.max(1) as f64) as f32);
        // Strings and room ring after the last note.
        ProcessStatus::KeepAlive
    }
}

impl ClapPlugin for Piano {
    const CLAP_ID: &'static str = "fr.mgth.unsampled-piano";
    const CLAP_DESCRIPTION: Option<&'static str> = Some("Physical model of a grand piano");
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[ClapFeature::Instrument, ClapFeature::Synthesizer, ClapFeature::Stereo];
}

impl Vst3Plugin for Piano {
    const VST3_CLASS_ID: [u8; 16] = *b"MgthUnsmpPiano01";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] = &[Vst3SubCategory::Instrument, Vst3SubCategory::Piano];
}

nice_export_clap!(Piano);
nice_export_vst3!(Piano);

#[cfg(test)]
mod tests {
    use super::*;
    use nice_plug::params::InternalParamMut;
    use piano_core::LiveParam;
    use std::cell::Cell;

    /// The host's side of an activation: the latency reported.
    struct Host(Cell<Option<u32>>, PluginApi);

    impl ActivateContext<Piano> for Host {
        fn plugin_api(&self) -> PluginApi {
            self.1
        }
        fn execute(&self, _task: ()) {}
        fn set_latency_samples(&self, samples: u32) {
            self.0.set(Some(samples));
        }
        fn set_current_voice_capacity(&self, _capacity: u32) {}
    }

    fn lookahead(piano: &Piano, ms: f32) {
        unsafe { piano.shared.params.live(LiveParam::LimiterLookaheadMs)._internal_set_plain_value(ms) };
    }

    /// The latency reported at activation is the look-ahead the settings
    /// ask for, changed while inactive included (review of #110, remark
    /// 26); every activation builds a fresh instrument from the state
    /// (remark 25).
    #[test]
    fn activation_reports_the_configured_look_ahead() {
        let mut piano = Piano::default();
        let report_api = |piano: &mut Piano, process_mode, api| {
            let mut host = Host(Cell::new(None), api);
            let config = BufferConfig { sample_rate: 48_000.0, min_buffer_size: None, max_buffer_size: 512, process_mode };
            assert!(piano.activate(&Piano::AUDIO_IO_LAYOUTS[0], &config, &mut host));
            host.0.get()
        };
        let report_in = |piano: &mut Piano, process_mode| report_api(piano, process_mode, PluginApi::Clap);
        let report = |piano: &mut Piano| report_in(piano, ProcessMode::Realtime);
        assert_eq!(report(&mut piano), Some(0));
        lookahead(&piano, 2.0);
        assert_eq!(report(&mut piano), Some(96));
        assert_eq!(report(&mut piano), Some(96));
        piano.shared.params.restored.store(true, Ordering::Release);
        lookahead(&piano, 3.0);
        assert_eq!(report(&mut piano), Some(144));
        assert!(!piano.shared.params.restored.load(Ordering::Acquire));
        // Offline, the longest look-ahead (5 ms), whatever the setting
        // (remark 28); back to the setting in real time.
        lookahead(&piano, 0.0);
        assert_eq!(report_in(&mut piano, ProcessMode::Offline), Some(240));
        assert_eq!(report(&mut piano), Some(0));
        // VST3: the settings' delay in every mode (its wrapper's mode is
        // the previous one: remark 29).
        assert_eq!(report_api(&mut piano, ProcessMode::Offline, PluginApi::Vst3), Some(0));
    }
}
