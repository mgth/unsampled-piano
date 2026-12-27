//! The built plugin loaded as a DAW would (CLAP, through clack-host): it
//! instantiates, activates, sounds a note, and follows host automation of
//! a live parameter. Debug builds also abort if `process` allocates
//! (nice-plug's assert_process_allocs).
//!
//! `cargo test` links the plugin's rlib, not its cdylib: build it first,
//!   cargo build -p piano-plugin && cargo test -p piano-plugin
//! The tests are skipped (with a message; in CI they fail) when the cdylib
//! is missing or older than the workspace's sources.

use std::cell::Cell;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use clack_extensions::latency::{HostLatency, HostLatencyImpl, PluginLatency};
use clack_extensions::render::{PluginRender, RenderMode};
use clack_extensions::thread_check::{HostThreadCheck, HostThreadCheckImpl};
use clack_host::events::event_types::{NoteOffEvent, NoteOnEvent, ParamValueEvent};
use clack_host::prelude::*;
use clack_host::utils::ClapId;

const SR: f64 = 48_000.0;
const BLOCK: usize = 512;

struct Shared;

impl SharedHandler<'_> for Shared {
    fn request_restart(&self) {}
    fn request_process(&self) {}
    fn request_callback(&self) {}
}

struct Host;

impl HostHandlers for Host {
    type Shared<'a> = Shared;
    type MainThread<'a> = ();
    type AudioProcessor<'a> = ();
}

/// Cargo's directory for this profile (target/<profile>/), from the place
/// of a test's binary: in deps/ there, or in build/<package>/<hash>/out/
/// in Cargo's newer layout. Nowhere else: the library found there is
/// loaded, so it must be this build's.
fn profile_dir(exe: &std::path::Path) -> Option<&std::path::Path> {
    let named = |d: &std::path::Path, name: &str| d.file_name().is_some_and(|n| n == name);
    let dir = exe.parent()?;
    if named(dir, "deps") {
        return dir.parent();
    }
    let build = dir.ancestors().nth(3)?;
    if named(dir, "out") && named(build, "build") { build.parent() } else { None }
}

/// This profile's cdylib: .so, .dll or .dylib.
fn plugin_path() -> std::path::PathBuf {
    let exe = std::env::current_exe().unwrap();
    let name = format!("{}piano_plugin{}", std::env::consts::DLL_PREFIX, std::env::consts::DLL_SUFFIX);
    profile_dir(&exe).unwrap_or_else(|| panic!("{} is not where Cargo builds tests", exe.display())).join(name)
}

#[test]
fn the_plugin_is_looked_for_in_the_profile_directory_only() {
    let dir = |exe: &str| profile_dir(std::path::Path::new(exe)).map(|d| d.to_str().unwrap().to_owned());
    assert_eq!(dir("/w/target/debug/deps/clap_host-1"), Some("/w/target/debug".into()));
    assert_eq!(dir("/w/target/debug/build/piano-plugin/1c26/out/clap_host-1c26"), Some("/w/target/debug".into()));
    assert_eq!(dir("/w/elsewhere/clap_host-1"), None);
    assert_eq!(dir("/w/a/b/c/out/clap_host-1"), None);
}

/// Why the built plugin cannot be tested, if so ([`find_unusable`]). In
/// CI, which builds it first, that fails the test instead of skipping it.
fn unusable_plugin() -> Option<String> {
    let why = find_unusable();
    assert!(why.is_none() || std::env::var_os("CI").is_none(), "{}", why.unwrap());
    why
}

/// The plugin is missing, or older than a source file of the workspace's
/// crates or of nice-plug's copy (tests and examples aside).
fn find_unusable() -> Option<String> {
    let path = plugin_path();
    let built = match std::fs::metadata(&path).and_then(|m| m.modified()) {
        Ok(t) => t,
        Err(_) => return Some(format!("{} not built", path.display())),
    };
    let crates = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let mut stack = vec![crates.to_path_buf(), crates.parent().unwrap().join("third_party")];
    while let Some(dir) = stack.pop() {
        for e in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            let p = e.path();
            if p.is_dir() {
                // Only what goes into the plugin.
                if !p.file_name().is_some_and(|n| ["tests", "examples", "benches"].contains(&n.to_str().unwrap_or(""))) {
                    stack.push(p);
                }
            } else if p.extension().is_some_and(|x| x == "rs" || x == "toml")
                && e.metadata().and_then(|m| m.modified()).is_ok_and(|t| t > built)
            {
                return Some(format!("{} is older than {}", path.display(), p.display()));
            }
        }
    }
    None
}

/// nice-plug's CLAP id of a parameter.
fn param_id(id: &str) -> ClapId {
    let h = id.bytes().fold(0u32, |h, b| h.wrapping_mul(31).wrapping_add(b as u32));
    ClapId::new(h & !(1 << 31))
}

/// Block where the automation is sent (≈ 0.5 s).
const AUTOMATION_BLOCK: usize = (0.5 * SR) as usize / BLOCK;

/// Renders `seconds`: middle C held from the start, and `gain_db` (if any)
/// automated at [`AUTOMATION_BLOCK`]. Returns the left channel.
fn render(seconds: f64, gain_db: Option<f64>) -> Vec<f32> {
    let host_info = HostInfo::new("piano tests", "piano", "https://example.com", "0.1").unwrap();
    // SAFETY: our own plugin, built by this workspace.
    let entry = unsafe { PluginEntry::load(plugin_path()) }.expect("plugin loads");
    let factory = entry.get_plugin_factory().expect("plugin factory");
    let descriptor = factory.plugin_descriptors().next().expect("one plugin");
    assert_eq!(descriptor.id().unwrap().to_bytes(), b"fr.mgth.unsampled-piano");
    let id = descriptor.id().unwrap().to_owned();
    let mut instance = PluginInstance::<Host>::new(|_| Shared, |_| (), &entry, &id, &host_info).expect("instance");
    let config = PluginAudioConfiguration { sample_rate: SR, min_frames_count: 1, max_frames_count: BLOCK as u32 };
    let processor = instance.activate(|_, _| (), config).expect("activates");
    let mut processor = processor.start_processing().expect("starts");

    let blocks = (seconds * SR) as usize / BLOCK;
    let mut out = Vec::with_capacity(blocks * BLOCK);
    let mut events = EventBuffer::with_capacity(8);
    let mut out_events = EventBuffer::with_capacity(8);
    let (mut l, mut r) = (vec![0.0f32; BLOCK], vec![0.0f32; BLOCK]);
    let mut out_ports = AudioPorts::with_capacity(2, 1);
    let note = Pckn::new(0u16, 0u16, 60u16, 0u32);
    for b in 0..blocks {
        events.clear();
        if b == 0 {
            events.push(&NoteOnEvent::new(0, note, 0.7));
        }
        if let Some(db) = gain_db.filter(|_| b == AUTOMATION_BLOCK) {
            // nice-plug's CLAP parameters are normalised (0–1); the gain
            // range is −40…+20 dB, linear.
            let normalized = (db + 40.0) / 60.0;
            events.push(&ParamValueEvent::new(0, param_id("output_gain_db"), Pckn::match_all(), normalized));
        }
        if b == blocks - 1 {
            events.push(&NoteOffEvent::new(0, note, 0.5));
        }
        let input = InputAudioBuffers::empty();
        let mut output = out_ports.with_output_buffers([AudioPortBuffer {
            latency: 0,
            channels: AudioPortBufferType::f32_output_only([l.as_mut_slice(), r.as_mut_slice()].into_iter()),
        }]);
        processor
            .process(&input, &mut output, &InputEvents::from_buffer(&events), &mut OutputEvents::from_buffer(&mut out_events), None, None)
            .expect("processes");
        out.extend_from_slice(&l);
    }
    let processor = processor.stop_processing();
    instance.deactivate(processor);
    out
}

fn rms(x: &[f32]) -> f64 {
    (x.iter().map(|&v| v as f64 * v as f64).sum::<f64>() / x.len() as f64).sqrt()
}

#[test]
fn plays_and_follows_automation() {
    if let Some(why) = unusable_plugin() {
        eprintln!("SKIPPED: {why}; run `cargo build -p piano-plugin` before the tests");
        return;
    }
    let dry = render(1.2, None);
    assert!(dry.iter().all(|x| x.is_finite()));
    let level = rms(&dry[..(0.5 * SR) as usize]);
    assert!(level > 1e-3, "middle C too quiet: rms {level}");

    let wet = render(1.2, Some(-20.0));
    let n = AUTOMATION_BLOCK * BLOCK;
    // Same instrument, same note: identical until the automation.
    assert!(dry[..n].iter().zip(&wet[..n]).all(|(a, b)| a == b));
    // −20 dB once the smoothing has settled (the room keeps a little of
    // the louder tail: tolerance).
    let tail = n + (0.2 * SR) as usize;
    let ratio = rms(&wet[tail..]) / rms(&dry[tail..]);
    assert!((0.08..0.13).contains(&ratio), "gain ratio {ratio}");
}

/// A chord held while the look-ahead goes from 0 to 2 ms: the new delay
/// takes effect at once and the chord rings on (the plugin reports its
/// latency at activation only, so no restart drops the notes: review of
/// #110, remarks 24 and 27).
#[test]
fn a_look_ahead_change_keeps_the_held_notes() {
    if let Some(why) = unusable_plugin() {
        eprintln!("SKIPPED: {why}; run `cargo build -p piano-plugin` before the tests");
        return;
    }
    let host_info = HostInfo::new("piano tests", "piano", "https://example.com", "0.1").unwrap();
    // SAFETY: our own plugin, built by this workspace.
    let entry = unsafe { PluginEntry::load(plugin_path()) }.expect("plugin loads");
    let factory = entry.get_plugin_factory().expect("plugin factory");
    let id = factory.plugin_descriptors().next().expect("one plugin").id().unwrap().to_owned();
    let mut instance = PluginInstance::<Host>::new(|_| Shared, |_| (), &entry, &id, &host_info).expect("instance");
    let config = PluginAudioConfiguration { sample_rate: SR, min_frames_count: 1, max_frames_count: BLOCK as u32 };
    let mut events = EventBuffer::with_capacity(8);
    let mut out_events = EventBuffer::with_capacity(8);
    let (mut l, mut r) = (vec![0.0f32; BLOCK], vec![0.0f32; BLOCK]);
    let mut out_ports = AudioPorts::with_capacity(2, 1);
    let mut out = Vec::new();
    let notes: Vec<_> = [48u16, 55, 60, 64].iter().map(|&k| Pckn::new(0u16, 0u16, k, 0u32)).collect();
    let blocks = (0.5 * SR) as usize / BLOCK;
    {
        let processor = instance.activate(|_, _| (), config).expect("activates");
        let mut processor = processor.start_processing().expect("starts");
        for b in 0..2 * blocks {
            events.clear();
            if b == 0 {
                for &n in &notes {
                    events.push(&NoteOnEvent::new(0, n, 0.8));
                }
            }
            if b == blocks {
                events.push(&ParamValueEvent::new(0, param_id("limiter_lookahead_ms"), Pckn::match_all(), 2.0 / 5.0));
            }
            let input = InputAudioBuffers::empty();
            let mut output = out_ports.with_output_buffers([AudioPortBuffer {
                latency: 0,
                channels: AudioPortBufferType::f32_output_only([l.as_mut_slice(), r.as_mut_slice()].into_iter()),
            }]);
            processor
                .process(&input, &mut output, &InputEvents::from_buffer(&events), &mut OutputEvents::from_buffer(&mut out_events), None, None)
                .expect("processes");
            out.extend_from_slice(&l);
        }
        let processor = processor.stop_processing();
        instance.deactivate(processor);
    }
    let n = blocks * BLOCK;
    let (before, after) = (rms(&out[n - 4800..n]), rms(&out[n..n + 4800]));
    assert!(before > 1e-3, "the chord before the change: rms {before}");
    assert!(after > 0.5 * before, "the chord after the change: rms {after}, before {before}");
}

/// A note played and released, then the plugin deactivated and activated
/// again with no latency change (a switch to an offline render, say): a
/// fresh instrument, the first block silent (review of #110, remark 25).
#[test]
fn an_ordinary_reactivation_starts_from_silence() {
    if let Some(why) = unusable_plugin() {
        eprintln!("SKIPPED: {why}; run `cargo build -p piano-plugin` before the tests");
        return;
    }
    let host_info = HostInfo::new("piano tests", "piano", "https://example.com", "0.1").unwrap();
    // SAFETY: our own plugin, built by this workspace.
    let entry = unsafe { PluginEntry::load(plugin_path()) }.expect("plugin loads");
    let factory = entry.get_plugin_factory().expect("plugin factory");
    let id = factory.plugin_descriptors().next().expect("one plugin").id().unwrap().to_owned();
    let mut instance = PluginInstance::<Host>::new(|_| Shared, |_| (), &entry, &id, &host_info).expect("instance");
    let config = PluginAudioConfiguration { sample_rate: SR, min_frames_count: 1, max_frames_count: BLOCK as u32 };
    let mut events = EventBuffer::with_capacity(8);
    let mut out_events = EventBuffer::with_capacity(8);
    let (mut l, mut r) = (vec![0.0f32; BLOCK], vec![0.0f32; BLOCK]);
    let mut out_ports = AudioPorts::with_capacity(2, 1);
    let note = Pckn::new(0u16, 0u16, 60u16, 0u32);
    let mut first = Vec::new();
    for round in 0..2 {
        let processor = instance.activate(|_, _| (), config).expect("activates");
        let mut processor = processor.start_processing().expect("starts");
        let blocks = if round == 0 { (0.3 * SR) as usize / BLOCK } else { 1 };
        for b in 0..blocks {
            events.clear();
            if round == 0 && b == 0 {
                events.push(&NoteOnEvent::new(0, note, 0.8));
            }
            if round == 0 && b == blocks - 1 {
                events.push(&NoteOffEvent::new(0, note, 0.5));
            }
            let input = InputAudioBuffers::empty();
            let mut output = out_ports.with_output_buffers([AudioPortBuffer {
                latency: 0,
                channels: AudioPortBufferType::f32_output_only([l.as_mut_slice(), r.as_mut_slice()].into_iter()),
            }]);
            processor
                .process(&input, &mut output, &InputEvents::from_buffer(&events), &mut OutputEvents::from_buffer(&mut out_events), None, None)
                .expect("processes");
            if round == 1 {
                first.extend_from_slice(&l);
            }
        }
        let processor = processor.stop_processing();
        instance.deactivate(processor);
    }
    assert!(rms(&first) < 1e-6, "the released note carried over: rms {}", rms(&first));
}

/// A host with the latency extension, which counts the restarts asked for.
/// With the flag set, the plugin takes the main thread for another, as
/// nice-plug does when a host without the thread-check extension created
/// the plugin on a worker thread (which CLAP allows).
#[derive(Default)]
struct Restarts(AtomicUsize, AtomicBool);

impl HostThreadCheckImpl for Restarts {
    fn is_main_thread(&self) -> bool {
        !self.1.load(Ordering::Relaxed)
    }
    fn is_audio_thread(&self) -> bool {
        true
    }
}

impl SharedHandler<'_> for Restarts {
    fn request_restart(&self) {
        self.0.fetch_add(1, Ordering::Relaxed);
    }
    fn request_process(&self) {}
    fn request_callback(&self) {}
}

#[derive(Default)]
struct LatencyChanges(Cell<usize>);

impl MainThreadHandler<'_> for LatencyChanges {}

impl HostLatencyImpl for LatencyChanges {
    fn changed(&self) {
        self.0.set(self.0.get() + 1);
    }
}

struct LatencyHost;

impl HostHandlers for LatencyHost {
    type Shared<'a> = Restarts;
    type MainThread<'a> = LatencyChanges;
    type AudioProcessor<'a> = ();

    fn declare_extensions(builder: &mut HostExtensions<Self>, _shared: &Self::Shared<'_>) {
        builder.register::<HostLatency>().register::<HostThreadCheck>();
    }
}

/// The plugin in a [`LatencyHost`].
struct Session(PluginInstance<LatencyHost>);

impl Session {
    fn new() -> Self {
        let host_info = HostInfo::new("piano tests", "piano", "https://example.com", "0.1").unwrap();
        // SAFETY: our own plugin, built by this workspace.
        let entry = unsafe { PluginEntry::load(plugin_path()) }.expect("plugin loads");
        let factory = entry.get_plugin_factory().expect("plugin factory");
        let id = factory.plugin_descriptors().next().expect("one plugin").id().unwrap().to_owned();
        let host = |_: &_| LatencyChanges::default();
        Self(PluginInstance::<LatencyHost>::new(|_| Restarts::default(), host, &entry, &id, &host_info).expect("instance"))
    }

    fn set_mode(&mut self, mode: RenderMode) {
        let plugin = self.0.plugin_handle();
        let render: PluginRender = plugin.get_extension().expect("render extension");
        render.set(&plugin, mode).expect("mode set");
    }

    fn latency(&mut self) -> u32 {
        let plugin = self.0.plugin_handle();
        let latency: PluginLatency = plugin.get_extension().expect("latency extension");
        latency.get(&plugin)
    }

    /// The restarts the plugin asked for, and the latency changes it told
    /// the host of, since the last call.
    fn asked(&mut self) -> (usize, usize) {
        let restarts = self.0.access_shared_handler(|s| s.0.swap(0, Ordering::Relaxed));
        (restarts, self.0.access_handler(|m| m.0.replace(0)))
    }

    /// One activation: `blocks` blocks played, middle C struck at the
    /// first frame if `strike`, the look-ahead automated there if any. As
    /// a host does, the plugin's callback for the main thread runs after the
    /// first block, and the plugin is deactivated and activated again there
    /// if it asked for a restart. The left channel, the
    /// latency reported by the activation, and the restarts done.
    fn play(&mut self, blocks: usize, strike: bool, lookahead_ms: Option<f64>) -> (Vec<f32>, u32, usize) {
        let config = PluginAudioConfiguration { sample_rate: SR, min_frames_count: 1, max_frames_count: BLOCK as u32 };
        let mut events = EventBuffer::with_capacity(8);
        let mut out_events = EventBuffer::with_capacity(8);
        let (mut l, mut r) = (vec![0.0f32; BLOCK], vec![0.0f32; BLOCK]);
        let mut out_ports = AudioPorts::with_capacity(2, 1);
        let mut out = Vec::new();
        let mut restarts = 0;
        let mut processor = self.0.activate(|_, _| (), config).expect("activates").start_processing().expect("starts");
        let latency = self.latency();
        for b in 0..blocks {
            if b == 1 {
                self.0.call_on_main_thread_callback();
            }
            if b == 1 && self.0.access_shared_handler(|s| s.0.load(Ordering::Relaxed)) > 0 {
                restarts += 1;
                self.0.deactivate(processor.stop_processing());
                processor = self.0.activate(|_, _| (), config).expect("activates").start_processing().expect("starts");
            }
            events.clear();
            if b == 0 && strike {
                events.push(&NoteOnEvent::new(0, Pckn::new(0u16, 0u16, 60u16, 0u32), 0.8));
            }
            if let Some(ms) = lookahead_ms.filter(|_| b == 0) {
                events.push(&ParamValueEvent::new(0, param_id("limiter_lookahead_ms"), Pckn::match_all(), ms / 5.0));
            }
            let input = InputAudioBuffers::empty();
            let mut output = out_ports.with_output_buffers([AudioPortBuffer {
                latency: 0,
                channels: AudioPortBufferType::f32_output_only([l.as_mut_slice(), r.as_mut_slice()].into_iter()),
            }]);
            processor
                .process(&input, &mut output, &InputEvents::from_buffer(&events), &mut OutputEvents::from_buffer(&mut out_events), None, None)
                .expect("processes");
            out.extend_from_slice(&l);
        }
        self.0.deactivate(processor.stop_processing());
        (out, latency, restarts)
    }
}

/// A project with 2 ms of look-ahead opened, and a note struck at once:
/// the host learns the latency during the activation, no restart is asked
/// for, and the note rings on (review of #110, remark 24; third_party/
/// README.md). The same when the plugin does not know the main thread.
#[test]
fn a_note_struck_right_after_the_activation_rings_on() {
    if let Some(why) = unusable_plugin() {
        eprintln!("SKIPPED: {why}; run `cargo build -p piano-plugin` before the tests");
        return;
    }
    for unknown_thread in [false, true] {
        let mut session = Session::new();
        session.0.access_shared_handler(|s| s.1.store(unknown_thread, Ordering::Relaxed));
        // The look-ahead set, as a project would restore it, takes effect in
        // the latency at the next activation.
        let (_, latency, _) = session.play(1, false, Some(2.0));
        assert_eq!((latency, session.asked()), (0, (0, 0)));

        let (out, latency, restarts) = session.play(20, true, None);
        assert_eq!(latency, 96);
        let after = rms(&out[BLOCK..]);
        assert!(after > 1e-3, "the note was cut: rms {after} after the first block, {restarts} restart(s)");
        assert_eq!(session.asked(), (0, 1), "(restarts asked for, latency changes told)");
        // Nothing changed since: nothing is told.
        session.play(1, false, None);
        assert_eq!(session.asked(), (0, 0));
    }
}

/// Playing, an export, playing again: the export's latency is the longest
/// look-ahead, and each activation tells the host without a restart.
#[test]
fn an_export_reports_its_latency_without_a_restart() {
    if let Some(why) = unusable_plugin() {
        eprintln!("SKIPPED: {why}; run `cargo build -p piano-plugin` before the tests");
        return;
    }
    let mut session = Session::new();
    let mut heard = Vec::new();
    for (mode, expected, told) in [(RenderMode::Realtime, 0, 0), (RenderMode::Offline, 240, 1), (RenderMode::Realtime, 0, 1)] {
        session.set_mode(mode);
        let (out, latency, _) = session.play(20, true, None);
        assert_eq!(latency, expected, "{mode:?}");
        assert_eq!(session.asked(), (0, told), "{mode:?}: (restarts asked for, latency changes told)");
        heard.push(out);
    }
    // The same samples, the export's latency later.
    assert!(heard[1][240..] == heard[0][..heard[0].len() - 240], "the export differs from what is played");
    assert!(heard[2] == heard[0], "playing after the export differs");
}
