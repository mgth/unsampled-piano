//! The plugin driven as a VST3 host would, through its factory: the
//! latency it reports when the host goes from playing to an export and
//! back (`setupProcessing`, then `setActive`), and an export that stays
//! aligned whatever the automation of the limiter. nice-plug 0.4.2 as
//! published gives the activation the mode the host is leaving: see
//! third_party/README.md.

use std::cell::Cell;
use std::ptr::null_mut;

use nice_plug::wrapper::vst3::vst3 as bindings;

use bindings::Steinberg::Vst::*;
use bindings::Steinberg::{IPluginFactory, IPluginFactoryTrait, IPluginBaseTrait, PClassInfo, int32, kResultFalse, kResultOk, tresult};
use bindings::{Class, ComPtr, ComWrapper, Interface};

const SR: f64 = 48_000.0;
const BLOCK: usize = 512;
/// The longest look-ahead (5 ms), the delay an export holds.
const HELD: usize = 240;

const REALTIME: i32 = ProcessModes_::kRealtime as i32;
const OFFLINE: i32 = ProcessModes_::kOffline as i32;

/// The host's side of `restartComponent`: the requests received.
#[derive(Default)]
struct Handler {
    latency_changes: Cell<usize>,
}

impl Class for Handler {
    type Interfaces = (IComponentHandler,);
}

impl IComponentHandlerTrait for Handler {
    unsafe fn beginEdit(&self, _id: ParamID) -> tresult {
        kResultOk
    }
    unsafe fn performEdit(&self, _id: ParamID, _value: ParamValue) -> tresult {
        kResultOk
    }
    unsafe fn endEdit(&self, _id: ParamID) -> tresult {
        kResultOk
    }
    unsafe fn restartComponent(&self, flags: int32) -> tresult {
        if flags & RestartFlags_::kLatencyChanged != 0 {
            self.latency_changes.set(self.latency_changes.get() + 1);
        }
        kResultOk
    }
}

/// One parameter's change, at the start of a block.
struct Queue(ParamID, ParamValue);

impl Class for Queue {
    type Interfaces = (IParamValueQueue,);
}

impl IParamValueQueueTrait for Queue {
    unsafe fn getParameterId(&self) -> ParamID {
        self.0
    }
    unsafe fn getPointCount(&self) -> int32 {
        1
    }
    unsafe fn getPoint(&self, index: int32, offset: *mut int32, value: *mut ParamValue) -> tresult {
        if index != 0 {
            return kResultFalse;
        }
        unsafe {
            *offset = 0;
            *value = self.1;
        }
        kResultOk
    }
    unsafe fn addPoint(&self, _offset: int32, _value: ParamValue, _index: *mut int32) -> tresult {
        kResultFalse
    }
}

/// A block's parameter changes.
struct Changes(Vec<ComPtr<IParamValueQueue>>);

impl Class for Changes {
    type Interfaces = (IParameterChanges,);
}

impl IParameterChangesTrait for Changes {
    unsafe fn getParameterCount(&self) -> int32 {
        self.0.len() as int32
    }
    unsafe fn getParameterData(&self, index: int32) -> *mut IParamValueQueue {
        self.0.get(index as usize).map_or(null_mut(), |q| q.as_ptr())
    }
    unsafe fn addParameterData(&self, _id: *const ParamID, _index: *mut int32) -> *mut IParamValueQueue {
        null_mut()
    }
}

/// A block's notes: middle C at its first frame, or nothing.
struct Notes(bool);

impl Class for Notes {
    type Interfaces = (IEventList,);
}

impl IEventListTrait for Notes {
    unsafe fn getEventCount(&self) -> int32 {
        self.0 as int32
    }
    unsafe fn getEvent(&self, _index: int32, e: *mut Event) -> tresult {
        let on = NoteOnEvent { channel: 0, pitch: 60, tuning: 0.0, velocity: 0.7, length: 0, noteId: -1 };
        unsafe {
            *e = std::mem::zeroed();
            (*e).r#type = Event_::EventTypes_::kNoteOnEvent as u16;
            (*e).__field0.noteOn = on;
        }
        kResultOk
    }
    unsafe fn addEvent(&self, _e: *mut Event) -> tresult {
        kResultFalse
    }
}

/// nice-plug's id of a parameter.
fn param_id(id: &str) -> ParamID {
    id.bytes().fold(0u32, |h, b| h.wrapping_mul(31).wrapping_add(b as u32)) & !(1 << 31)
}

/// An automated change: the block, the parameter, its normalised value.
type Change<'a> = (usize, &'a str, f64);

/// The plugin as a host holds it.
struct Instance {
    component: ComPtr<IComponent>,
    processor: ComPtr<IAudioProcessor>,
    controller: ComPtr<IEditController>,
    handler: ComWrapper<Handler>,
}

impl Instance {
    fn new() -> Self {
        // SAFETY: the plugin's own factory, called as the VST3 API asks;
        // every pointer passed outlives its call.
        unsafe {
            let factory = ComPtr::from_raw(piano_plugin::GetPluginFactory() as *mut IPluginFactory).expect("factory");
            let mut info: PClassInfo = std::mem::zeroed();
            assert_eq!(factory.getClassInfo(0, &mut info), kResultOk);
            let mut component = null_mut();
            assert_eq!(factory.createInstance(info.cid.as_ptr(), IComponent::IID.as_ptr().cast(), &mut component), kResultOk);
            let component = ComPtr::from_raw(component as *mut IComponent).expect("component");
            assert_eq!(component.initialize(null_mut()), kResultOk);
            let processor = component.cast::<IAudioProcessor>().expect("processor");
            let controller = component.cast::<IEditController>().expect("controller");
            let handler = ComWrapper::new(Handler::default());
            controller.setComponentHandler(handler.as_com_ref::<IComponentHandler>().unwrap().as_ptr());
            Self { component, processor, controller, handler }
        }
    }

    /// The host sets the processing up in `mode` and activates the plugin
    /// (deactivated first, if it was active). The latency reported then.
    fn activate(&self, mode: i32, sample_rate: f64) -> usize {
        let mut setup = ProcessSetup {
            processMode: mode,
            symbolicSampleSize: SymbolicSampleSizes_::kSample32 as i32,
            maxSamplesPerBlock: BLOCK as i32,
            sampleRate: sample_rate,
        };
        // SAFETY: in the order the VST3 API asks.
        unsafe {
            assert_eq!(self.processor.setupProcessing(&mut setup), kResultOk);
            assert_eq!(self.component.setActive(1), kResultOk);
            self.processor.getLatencySamples() as usize
        }
    }

    fn deactivate(&self) {
        // SAFETY: as above.
        unsafe { assert_eq!(self.component.setActive(0), kResultOk) };
    }

    /// A parameter set while the plugin does not process.
    fn set(&self, id: &str, normalized: f64) {
        // SAFETY: as above.
        unsafe { assert_eq!(self.controller.setParamNormalized(param_id(id), normalized), kResultOk) };
    }

    /// Renders `blocks` in the mode activated: middle C from the first
    /// frame, `changes` automated.
    /// The left channel.
    fn render(&self, mode: i32, blocks: usize, changes: &[Change]) -> Vec<f32> {
        let mut out = Vec::with_capacity(blocks * BLOCK);
        let (mut l, mut r) = (vec![0.0f32; BLOCK], vec![0.0f32; BLOCK]);
        // SAFETY: the buffers and the lists outlive the call that reads them.
        unsafe {
            assert_eq!(self.processor.setProcessing(1), kResultOk);
            for b in 0..blocks {
                let queues = changes.iter().filter(|c| c.0 == b);
                let queues = queues.map(|&(_, id, v)| ComWrapper::new(Queue(param_id(id), v)).to_com_ptr::<IParamValueQueue>().unwrap());
                let params = ComWrapper::new(Changes(queues.collect()));
                let notes = ComWrapper::new(Notes(b == 0));
                let mut channels = [l.as_mut_ptr(), r.as_mut_ptr()];
                let mut bus = AudioBusBuffers { numChannels: 2, silenceFlags: 0, __field0: AudioBusBuffers__type0 { channelBuffers32: channels.as_mut_ptr() } };
                let mut data = ProcessData {
                    processMode: mode,
                    symbolicSampleSize: SymbolicSampleSizes_::kSample32 as i32,
                    numSamples: BLOCK as i32,
                    numInputs: 0,
                    numOutputs: 1,
                    inputs: null_mut(),
                    outputs: &mut bus,
                    inputParameterChanges: params.as_com_ref::<IParameterChanges>().unwrap().as_ptr(),
                    outputParameterChanges: null_mut(),
                    inputEvents: notes.as_com_ref::<IEventList>().unwrap().as_ptr(),
                    outputEvents: null_mut(),
                    processContext: null_mut(),
                };
                assert_eq!(self.processor.process(&mut data), kResultOk);
                // The automation reached the plugin.
                for &(_, id, v) in changes.iter().filter(|c| c.0 == b) {
                    let now = self.controller.getParamNormalized(param_id(id));
                    assert!((now - v).abs() < 1e-6, "{id} is {now} after the block that sets it to {v}");
                }
                out.extend_from_slice(&l);
            }
            assert_eq!(self.processor.setProcessing(0), kResultOk);
        }
        out
    }
}

impl Drop for Instance {
    fn drop(&mut self) {
        // SAFETY: the instance is not used after.
        unsafe {
            self.controller.setComponentHandler(null_mut());
            self.component.terminate();
        }
    }
}

/// Playing, an export, playing again: the latency is the settings' while
/// playing and the held delay during the export, the mode being the one
/// the host enters (review of #110, remark 29).
#[test]
fn the_latency_follows_the_mode_set_up() {
    let piano = Instance::new();
    let mut latencies = Vec::new();
    for mode in [REALTIME, OFFLINE, REALTIME, REALTIME] {
        latencies.push(piano.activate(mode, SR));
        piano.deactivate();
    }
    assert_eq!(latencies, [0, HELD, 0, 0]);
    // The host is told of both changes: some read the latency before the
    // activation only (JUCE), and rely on it. (On macOS the plugin defers
    // this to the application's main thread, which a test does not run.)
    if !cfg!(target_os = "macos") {
        assert_eq!(piano.handler.latency_changes.get(), 2);
    }

    // With 2 ms of look-ahead, and in 96 kHz exports.
    piano.set("limiter_lookahead_ms", 2.0 / 5.0);
    let mut latencies = Vec::new();
    for (mode, sample_rate) in [(REALTIME, SR), (OFFLINE, 2.0 * SR), (OFFLINE, SR), (REALTIME, SR)] {
        latencies.push(piano.activate(mode, sample_rate));
        piano.deactivate();
    }
    assert_eq!(latencies, [96, 2 * HELD, HELD, 96]);
}

/// A plugin whose first activation is an export.
#[test]
fn an_export_may_come_first() {
    let piano = Instance::new();
    assert_eq!(piano.activate(OFFLINE, SR), HELD);
    piano.deactivate();
    assert_eq!(piano.activate(REALTIME, SR), 0);
    piano.deactivate();
}

/// An export with the look-ahead or the limiter's switch automated is, once
/// its latency is taken off, what is heard while playing, sample for sample
/// (review of #110, remark 28).
#[test]
fn an_export_stays_aligned_whatever_the_automation() {
    let blocks = (0.4 * SR) as usize / BLOCK;
    let live = Instance::new();
    assert_eq!(live.activate(REALTIME, SR), 0);
    let live = live.render(REALTIME, blocks, &[]);
    assert!(live.iter().any(|x| x.abs() > 1e-3), "middle C too quiet");
    let cases: [(&str, &[Change]); 4] = [
        ("no automation", &[]),
        ("look-ahead from the first block", &[(0, "limiter_lookahead_ms", 1.0)]),
        ("look-ahead later", &[(5, "limiter_lookahead_ms", 1.0), (20, "limiter_lookahead_ms", 0.2)]),
        ("switch", &[(0, "limiter_lookahead_ms", 1.0), (8, "limiter", 0.0), (16, "limiter", 1.0)]),
    ];
    for (name, changes) in cases {
        let piano = Instance::new();
        // The project played first, as in a session.
        piano.activate(REALTIME, SR);
        piano.deactivate();
        let latency = piano.activate(OFFLINE, SR);
        let export = piano.render(OFFLINE, blocks, changes);
        let shift = (0..=HELD).find(|&d| export[d..] == live[..live.len() - d]);
        assert_eq!(shift, Some(latency), "{name}: the export's delay against the latency reported");
        assert_eq!(latency, HELD, "{name}");
    }
}
