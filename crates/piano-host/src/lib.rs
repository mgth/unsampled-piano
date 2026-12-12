//! Host-side helpers shared by the renderer and the real-time player:
//! instrument presets (TOML), decoding of raw MIDI messages and reading of
//! standard MIDI files, and the configuration directory.

use piano_core::params::PianoModel;
use piano_core::Event;
use std::path::{Path, PathBuf};

/// The platform's configuration directory for the instrument:
/// `%APPDATA%\unsampled-piano` (Windows), `~/Library/Application
/// Support/unsampled-piano` (macOS), `$XDG_CONFIG_HOME/unsampled-piano`
/// else `~/.config/unsampled-piano`.
pub fn config_dir() -> Option<PathBuf> {
    let env = |k: &str| std::env::var_os(k).map(PathBuf::from);
    let base = if cfg!(windows) {
        env("APPDATA")
    } else if cfg!(target_os = "macos") {
        env("HOME").map(|h| h.join("Library").join("Application Support"))
    } else {
        env("XDG_CONFIG_HOME").or_else(|| env("HOME").map(|h| h.join(".config")))
    };
    base.map(|b| b.join("unsampled-piano"))
}

/// Where an installer puts the presets shipped with the instrument, found
/// by the standalone player and the plugins alike (the existing ones):
/// `%PROGRAMDATA%\Unsampled Piano\presets` (all users) and
/// `%LOCALAPPDATA%\Unsampled Piano\presets` (current user) on Windows,
/// `/Library/Application Support/Unsampled Piano/presets` and the user's
/// own on macOS, `unsampled-piano/presets` in `$XDG_DATA_HOME` (else
/// ~/.local/share, where tools/install-app.sh puts them) then in
/// `$XDG_DATA_DIRS` (else /usr/local/share, /usr/share) elsewhere.
pub fn installed_preset_dirs() -> Vec<PathBuf> {
    let env = |k: &str| std::env::var_os(k).map(PathBuf::from);
    let dirs: Vec<PathBuf> = if cfg!(windows) {
        ["PROGRAMDATA", "LOCALAPPDATA"].iter().filter_map(|k| env(k)).map(|d| d.join("Unsampled Piano").join("presets")).collect()
    } else if cfg!(target_os = "macos") {
        let support = |d: PathBuf| d.join("Library/Application Support/Unsampled Piano/presets");
        [Some(PathBuf::from("/")), env("HOME")].into_iter().flatten().map(support).collect()
    } else {
        let home = env("XDG_DATA_HOME").filter(|d| d.is_absolute()).or_else(|| env("HOME").map(|h| h.join(".local/share")));
        let data = std::env::var("XDG_DATA_DIRS").ok().filter(|v| !v.is_empty()).unwrap_or("/usr/local/share:/usr/share".into());
        home.into_iter().chain(data.split(':').map(PathBuf::from)).map(|d| d.join("unsampled-piano").join("presets")).collect()
    };
    dirs.into_iter().filter(|d| d.is_dir()).collect()
}

/// Loads an instrument preset. Missing sections or fields keep the default
/// instrument's values, so a preset only needs what it changes.
pub fn load_preset(path: &Path) -> Result<PianoModel, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    toml::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))
}

/// The full preset text of a model (every parameter, with its value).
pub fn preset_toml(model: &PianoModel) -> String {
    let body = toml::to_string_pretty(model).expect("model serialises");
    format!(
        "# Physical piano preset. Every field is optional: omitted ones keep the\n\
         # default instrument's value. Units are SI unless stated otherwise.\n\n{body}"
    )
}

pub fn save_preset(model: &PianoModel, path: &Path) -> Result<(), String> {
    std::fs::write(path, preset_toml(model)).map_err(|e| format!("{}: {e}", path.display()))
}

/// Fields of a listening set-up (microphones, their gain, the lid opening,
/// the room): what a listening preset sets, and what loading an instrument
/// keeps.
const LISTENING: &[(&str, &[&str])] = &[("soundboard", &["mics", "mics_relative", "mic_gain_db", "outputs_per_mic", "lid_angle", "lid_removed"]), ("room", &[])];

fn to_table(model: &PianoModel) -> toml::Table {
    toml::Table::try_from(model).expect("model serialises")
}

/// Deep merge: every value of `top` replaces the one of `base`.
fn merge(base: &mut toml::Table, top: toml::Table) {
    for (k, v) in top {
        match (base.get_mut(&k), v) {
            (Some(toml::Value::Table(b)), toml::Value::Table(t)) => merge(b, t),
            (_, v) => {
                base.insert(k, v);
            }
        }
    }
}

/// `base` with the fields a preset text sets (the others keep their value).
pub fn overlay_preset(base: &PianoModel, text: &str) -> Result<PianoModel, String> {
    let top: toml::Table = text.parse().map_err(|e| format!("{e}"))?;
    // A lid set as before `lid_removed` (an angle, `lid_shut`): read as
    // then (`deserialize_saved`), not with the base's removed lid.
    let old_lid = top.get("soundboard").and_then(|s| s.as_table()).is_some_and(|s| !s.contains_key("lid_removed") && (s.contains_key("lid_angle") || s.contains_key("lid_shut")));
    let mut t = to_table(base);
    merge(&mut t, top);
    if let (true, Some(toml::Value::Table(s))) = (old_lid, t.get_mut("soundboard")) {
        s.remove("lid_removed");
    }
    t.try_into().map_err(|e| format!("{e}"))
}

/// The listening part of a model (microphones, their gain, the room).
pub fn listening_part(model: &PianoModel) -> toml::Table {
    let t = to_table(model);
    let mut out = toml::Table::new();
    for (section, keys) in LISTENING {
        let Some(toml::Value::Table(s)) = t.get(*section) else { continue };
        let part: toml::Table = if keys.is_empty() {
            s.clone()
        } else {
            s.iter().filter(|(k, _)| keys.contains(&k.as_str())).map(|(k, v)| (k.clone(), v.clone())).collect()
        };
        out.insert(section.to_string(), toml::Value::Table(part));
    }
    out
}

/// `model` with the listening set-up of `current`.
pub fn with_listening(model: &PianoModel, current: &PianoModel) -> PianoModel {
    let mut t = to_table(model);
    merge(&mut t, listening_part(current));
    t.try_into().expect("a model with another model's listening fields is valid")
}

/// Loads an instrument preset on top of the default instrument, keeping
/// the current listening set-up.
pub fn load_instrument(path: &Path, current: &PianoModel) -> Result<PianoModel, String> {
    Ok(with_listening(&load_preset(path)?, current))
}

/// Applies a listening preset (microphones, their gain, the room) to the
/// current instrument.
pub fn load_listening(path: &Path, current: &PianoModel) -> Result<PianoModel, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    overlay_preset(current, &text).map_err(|e| format!("{}: {e}", path.display()))
}

/// Whether a preset file is laid over a sound rather than replacing it: a
/// listening set-up or a touch (its nearest `listening`, `touch` or
/// `instruments` folder is one of the first two).
pub fn is_overlay(path: &Path) -> bool {
    let mut folders = path.parent().into_iter().flat_map(Path::components).map(|c| c.as_os_str());
    let nearest = folders.rfind(|c| ["listening", "touch", "instruments"].iter().any(|k| c == k));
    nearest.is_some_and(|c| c != "instruments")
}

/// A preset file on top of `base` if it is a listening set-up or a touch,
/// else the whole sound it describes.
pub fn load_over(path: &Path, base: &PianoModel) -> Result<PianoModel, String> {
    if is_overlay(path) { load_listening(path, base) } else { load_preset(path) }
}

/// Decodes a raw MIDI channel message (any channel) into an engine event.
pub fn decode_midi(msg: &[u8]) -> Option<Event> {
    let (&status, data) = msg.split_first()?;
    let (a, b) = (*data.first()?, data.get(1).copied().unwrap_or(0));
    match status & 0xF0 {
        0x90 => Some(Event::NoteOn { note: a, velocity: b }),
        0x80 => Some(Event::NoteOff { note: a, velocity: b }),
        0xB0 => Some(Event::Control { cc: a, value: b }),
        _ => None,
    }
}

/// Reads a standard MIDI file: all tracks and channels merged, tempo map
/// applied; returns (time in seconds, event), sorted by time.
pub fn read_midi_file(path: &Path) -> Result<Vec<(f64, Event)>, String> {
    use midly::{MetaMessage, MidiMessage, Smf, Timing, TrackEventKind};
    let data = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let smf = Smf::parse(&data).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut evs: Vec<(u64, usize, TrackEventKind)> = Vec::new();
    for (ti, track) in smf.tracks.iter().enumerate() {
        let mut tick = 0u64;
        for e in track {
            tick += e.delta.as_int() as u64;
            evs.push((tick, ti, e.kind));
        }
    }
    evs.sort_by_key(|e| (e.0, e.1));
    let (tpb, fixed_tick_s) = match smf.header.timing {
        Timing::Metrical(t) => (t.as_int() as f64, None),
        Timing::Timecode(fps, sub) => (1.0, Some(1.0 / (fps.as_f32() as f64 * sub as f64))),
    };
    let mut us_per_beat = 500_000.0;
    let (mut last_tick, mut time) = (0u64, 0.0f64);
    let mut out = Vec::new();
    for (tick, _, kind) in evs {
        let dt = (tick - last_tick) as f64;
        time += fixed_tick_s.unwrap_or(us_per_beat * 1e-6 / tpb) * dt;
        last_tick = tick;
        match kind {
            TrackEventKind::Meta(MetaMessage::Tempo(t)) => us_per_beat = t.as_int() as f64,
            TrackEventKind::Midi { message, .. } => {
                let ev = match message {
                    MidiMessage::NoteOn { key, vel } => Event::NoteOn { note: key.as_int(), velocity: vel.as_int() },
                    MidiMessage::NoteOff { key, vel } => Event::NoteOff { note: key.as_int(), velocity: vel.as_int() },
                    MidiMessage::Controller { controller, value } => {
                        Event::Control { cc: controller.as_int(), value: value.as_int() }
                    }
                    _ => continue,
                };
                out.push((time, ev));
            }
            _ => {}
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {

    /// The brake came with sympathetic.gain 1: a `[sympathetic]` section
    /// saved before it (gain 0.6, no brake field) keeps the unbraked
    /// coupling it was heard with; a preset without the section, and the
    /// shipped default, take the brake.
    #[test]
    fn presets_from_before_the_brake_keep_their_sympathy() {
        let old: PianoModel = toml::from_str("[sympathetic]\nenabled = true\nmax_freq = 5000.0\ngain = 0.6\nself_cancel = true\n").unwrap();
        assert_eq!((old.sympathetic.gain, old.sympathetic.brake), (0.6, false));
        let partial: PianoModel = toml::from_str("hardness = 0.4\n").unwrap();
        assert!(partial.sympathetic.brake);
        let shipped = load_preset(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../archive/presets/default.toml")).unwrap();
        assert_eq!((shipped.sympathetic.gain, shipped.sympathetic.brake), (1.0, true));
    }

    /// A preset from before the equaliser reads flat; a partial `[eq]`
    /// keeps each other value at its own band's default; the equaliser is
    /// the preset's, not the listening set-up's.
    #[test]
    fn the_equaliser_loads_partially_and_belongs_to_the_preset() {
        use piano_core::eq::Eq;
        let old: PianoModel = toml::from_str("hardness = 0.4\n").unwrap();
        assert_eq!(old.eq, Eq::FLAT);
        let m: PianoModel = toml::from_str("[eq.b3]\ngain_db = 2.5\n[eq.high]\nq = 1.2\n").unwrap();
        assert_eq!(m.eq.b3.gain_db, 2.5);
        assert_eq!((m.eq.b3.freq, m.eq.b3.q), (Eq::FLAT.b3.freq, Eq::FLAT.b3.q));
        assert_eq!((m.eq.high.freq, m.eq.high.q, m.eq.high.gain_db), (Eq::FLAT.high.freq, 1.2, 0.0));
        assert_eq!((m.eq.enabled, m.eq.low, m.eq.b1), (1.0, Eq::FLAT.low, Eq::FLAT.b1));
        let back: PianoModel = toml::from_str(&preset_toml(&m)).unwrap();
        assert_eq!(back.eq, m.eq);
        // A listening set-up laid over keeps it; an instrument brings its own.
        let l = overlay_preset(&m, "[room]\nenabled = false\n").unwrap();
        assert_eq!(l.eq, m.eq);
        assert_eq!(with_listening(&old, &m).eq, Eq::FLAT);
    }

    /// A preset with an equaliser value that is not finite does not load:
    /// the error names the field.
    #[test]
    fn a_non_finite_output_stage_value_is_an_error_naming_it() {
        for (text, field) in [
            ("[eq.b2]\ngain_db = nan\n", "eq.b2.gain_db"),
            ("[eq.low]\nfreq = inf\n", "eq.low.freq"),
            ("[eq.high]\nq = -inf\n", "eq.high.q"),
            ("[eq]\nenabled = nan\n", "eq.enabled"),
            ("[compressor]\nratio = nan\n", "compressor.ratio"),
            ("[compressor]\nmakeup_db = inf\n", "compressor.makeup_db"),
            ("limiter_lookahead_ms = nan\n", "limiter_lookahead_ms"),
        ] {
            let e = toml::from_str::<PianoModel>(text).unwrap_err().to_string();
            assert!(e.contains(field), "{text:?}: {e}");
            let e = overlay_preset(&PianoModel::default(), text).unwrap_err();
            assert!(e.contains(field), "{text:?} laid over: {e}");
        }
    }

    #[test]
    fn listening_overlay_keeps_the_instrument() {
        let mut inst = PianoModel { hardness: 0.77, ..Default::default() };
        inst.scale.len_a0 = 2.0;
        let l = "[soundboard]\nmics = [[0.3, 0.3, 0.4], [0.7, 0.7, 0.4]]\nmics_relative = true\nmic_gain_db = -9.0\n[room]\nenabled = false\n";
        let m = overlay_preset(&inst, l).unwrap();
        assert_eq!((m.hardness, m.scale.len_a0), (0.77, 2.0));
        let sb = m.soundboard.unwrap();
        assert!(sb.mics_relative && sb.mic_gain_db == -9.0 && !m.room.enabled);
        // An instrument loaded afterwards keeps that listening set-up.
        let dir = std::env::temp_dir().join(format!("piano-host-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("i.toml");
        std::fs::write(&path, "hardness = 0.4\n[soundboard]\na = 2.0\nmics = [[1.0, 1.0, 2.0], [1.0, 1.0, 2.0]]\n").unwrap();
        let n = load_instrument(&path, &m).unwrap();
        let sb = n.soundboard.unwrap();
        assert_eq!((n.hardness, sb.a, sb.mics[0].at.0, sb.mic_gain_db), (0.4, 2.0, 0.3, -9.0));
        assert!(!n.room.enabled);
        assert_eq!(n.scale.len_a0, PianoModel::default().scale.len_a0);
        std::fs::remove_dir_all(dir).ok();
    }

    use super::*;

    #[test]
    fn preset_round_trips_and_partial_presets_keep_defaults() {
        let d = PianoModel::default();
        let m = PianoModel { a4: 442.0, unison: piano_core::params::UnisonLaw { width_mid: 1.7, ..d.unison }, ..d };
        let text = preset_toml(&m);
        let back: PianoModel = toml::from_str(&text).unwrap();
        assert_eq!(back.a4, 442.0);
        assert_eq!(back.unison, m.unison);
        assert_eq!(back.soundboard, m.soundboard);
        let partial: PianoModel = toml::from_str("a4 = 415.0\n[damper]\nstrength = 0.5\n").unwrap();
        assert_eq!(partial.a4, 415.0);
        assert_eq!(partial.damper.strength, 0.5);
        assert_eq!(partial.damper.position, PianoModel::default().damper.position);
        assert_eq!(partial.inharmonicity, PianoModel::default().inharmonicity);
    }

    /// The technician's tables are written key by key, only where set, and a
    /// preset without them leaves every key on its law.
    #[test]
    fn the_technicians_keys_round_trip_and_default_to_the_law() {
        let mut m = PianoModel::default();
        assert!(preset_toml(&m).contains("voicing = []"));
        m.technician.voicing.set(81, 0.25);
        m.technician.blow.set(21, -0.1);
        m.technician.blow.set(108, 0.05);
        let text = preset_toml(&m);
        let back: PianoModel = toml::from_str(&text).unwrap();
        assert_eq!(back.technician, m.technician);
        assert!((back.technician.voicing.at(81) - 0.25).abs() < 1e-6 && back.technician.voicing.at(80) == 0.0);
        let old: PianoModel = toml::from_str("hardness = 0.4\n").unwrap();
        assert_eq!(old.technician, piano_core::params::Technician::NONE);
        let hand: PianoModel = toml::from_str("[technician]\nunison = [[60, -1.0], [61.0, 0.5]]\n").unwrap();
        assert_eq!((hand.technician.unison.at(60), hand.technician.unison.at(61)), (-1.0, 0.5));
        assert!(toml::from_str::<PianoModel>("[technician]\nstrike = [[12, 0.1]]\n").is_err(), "a key off the keyboard is refused");
        assert!(toml::from_str::<PianoModel>("[technician]\nblow = [[20.8, 0.1]]\n").is_err(), "nor is a note between two keys rounded onto one");
        assert!(toml::from_str::<PianoModel>("[technician]\nblow = [[69, 1e40]]\n").is_err(), "nor a value that would be stored as infinite");
    }

    #[test]
    fn a_preset_saved_before_the_bow_keeps_a_straight_bass_bridge() {
        let mut text = preset_toml(&PianoModel::default());
        let line = text.lines().find(|l| l.starts_with("bass_bridge_bow")).unwrap().to_string();
        text = text.replace(&format!("{line}\n"), "");
        let old: PianoModel = toml::from_str(&text).unwrap();
        assert_eq!(old.soundboard.unwrap().bass_bridge_bow, 0.0);
        let new: PianoModel = toml::from_str(&preset_toml(&PianoModel::default())).unwrap();
        assert_eq!(new.soundboard.unwrap().bass_bridge_bow, piano_core::soundboard::SoundboardParams::GRAND_2M.bass_bridge_bow);
    }

    #[test]
    fn a_preset_saved_before_the_slant_keeps_upright_main_strings() {
        let mut text = preset_toml(&PianoModel::default());
        let line = text.lines().find(|l| l.starts_with("main_string_slant")).unwrap().to_string();
        text = text.replace(&format!("{line}\n"), "");
        let old: PianoModel = toml::from_str(&text).unwrap();
        assert_eq!(old.soundboard.unwrap().main_string_slant, 0.0);
        let new: PianoModel = toml::from_str(&preset_toml(&PianoModel::default())).unwrap();
        assert_eq!(new.soundboard.unwrap().main_string_slant, piano_core::soundboard::SoundboardParams::GRAND_2M.main_string_slant);
        // The shipped default keeps the slant.
        let shipped = load_preset(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../archive/presets/default.toml")).unwrap();
        assert_eq!(shipped.soundboard.unwrap().main_string_slant, piano_core::soundboard::SoundboardParams::GRAND_2M.main_string_slant);
    }

    #[test]
    fn a_preset_saved_before_the_stiffer_shank_keeps_its_uniform_shank() {
        // A full preset as saved before the field existed, and a partial one.
        let mut text = preset_toml(&PianoModel::default());
        let line = text.lines().find(|l| l.starts_with("shank_freq_mid")).unwrap().to_string();
        text = text.replace(&format!("{line}\n"), "");
        for old in [toml::from_str::<PianoModel>(&text).unwrap(), toml::from_str("shank_freq = 300.0\n").unwrap()] {
            assert_eq!(old.shank_freq_mid, 0.0);
            assert_eq!(old.shank_freq_at(63.0), old.shank_freq);
        }
        let new: PianoModel = toml::from_str(&preset_toml(&PianoModel::default())).unwrap();
        assert_eq!(new.shank_freq_mid, PianoModel::default().shank_freq_mid);
        assert!(new.shank_freq_at(63.0) > new.shank_freq);
        // The shipped default keeps the new shank.
        let shipped = load_preset(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../archive/presets/default.toml")).unwrap();
        assert_eq!(shipped.shank_freq_mid, PianoModel::default().shank_freq_mid);
    }

    #[test]
    fn a_preset_saved_before_the_damper_line_keeps_its_dampers_place() {
        // A full preset as saved before the field existed, and a partial one.
        let mut text = preset_toml(&PianoModel::default());
        let line = text.lines().find(|l| l.starts_with("behind_strike")).unwrap().to_string();
        text = text.replace(&format!("{line}\n"), "");
        for old in [toml::from_str::<PianoModel>(&text).unwrap(), toml::from_str("[damper]\nposition = 0.14\n").unwrap()] {
            assert_eq!(old.damper.behind_strike, 0.0);
            assert_eq!(old.damper.place(0.12, 0.3), old.damper.position);
        }
        let new: PianoModel = toml::from_str(&preset_toml(&PianoModel::default())).unwrap();
        assert_eq!(new.damper.behind_strike, PianoModel::default().damper.behind_strike);
        // The shipped default keeps the line.
        let shipped = load_preset(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../archive/presets/default.toml")).unwrap();
        assert_eq!(shipped.damper, PianoModel::default().damper);
    }

    /// Before `lid_removed`, an angle of 0 was a removed lid and
    /// `lid_shut` = 1 a shut one: presets and listening overlays saved
    /// then keep the lid they were heard with.
    #[test]
    fn a_preset_saved_before_the_removed_lid_keeps_its_lid() {
        let lid = |m: PianoModel| m.soundboard.map(|s| (s.lid_removed, s.lid_angle)).unwrap();
        let removed = PianoModel { soundboard: Some(piano_core::soundboard::SoundboardParams::GRAND_2M), ..PianoModel::default() };
        let mut text = preset_toml(&removed);
        text = text.replace("lid_removed = true\n", "");
        let old = |angle: &str, shut: &str| toml::from_str::<PianoModel>(&text.replace("lid_angle = 0.0\n", &format!("lid_angle = {angle}\nlid_shut = {shut}\n"))).unwrap();
        assert_eq!(lid(old("0.0", "0.0")), (true, 0.0));
        assert_eq!(lid(old("35.0", "0.0")), (false, 35.0));
        assert_eq!(lid(old("0.0", "1.0")), (false, 0.0));
        assert_eq!(lid(toml::from_str("[soundboard]\nlid_angle = 35.0\n").unwrap()), (false, 35.0));
        assert_eq!(lid(toml::from_str("[soundboard]\na = 2.0\n").unwrap()), (false, 35.0));
        // Listening overlays, over a removed lid and over a shut one.
        let shut = overlay_preset(&removed, "[soundboard]\nlid_angle = 0.0\nlid_removed = false\n").unwrap();
        assert_eq!(lid(shut), (false, 0.0));
        assert_eq!(lid(overlay_preset(&removed, "[soundboard]\nlid_shut = 0.0\nlid_angle = 35.0\n").unwrap()), (false, 35.0));
        assert_eq!(lid(overlay_preset(&removed, "[soundboard]\nlid_shut = 1.0\nlid_angle = 0.0\n").unwrap()), (false, 0.0));
        assert_eq!(lid(overlay_preset(&shut, "[soundboard]\nlid_shut = 0.0\nlid_angle = 0.0\n").unwrap()), (true, 0.0));
        assert_eq!(lid(overlay_preset(&shut, "[soundboard]\nmic_gain_db = 3.0\n").unwrap()), (false, 0.0));
        // The shipped presets say which.
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../archive/presets");
        assert_eq!(lid(load_preset(&root.join("default.toml")).unwrap()), (false, 35.0));
        assert_eq!(lid(load_listening(&root.join("listening/Microphones/audience_lid_closed.toml"), &removed).unwrap()), (false, 0.0));
        assert_eq!(lid(load_listening(&root.join("listening/Microphones/concert.toml"), &removed).unwrap()), (false, 35.0));
    }

    /// A preset may put a microphone kilometres away: the engine still
    /// builds, its noises' delay held under the bound.
    #[test]
    fn a_far_microphone_in_a_preset_keeps_the_noises_bounded() {
        let l = "[soundboard]\nmics_relative = false\n[[soundboard.mics]]\nat = [1e9, -1e9, 1e9]\n[[soundboard.mics]]\nat = [0.6, 0.5, 0.4]\n";
        let model = overlay_preset(&PianoModel::default(), l).unwrap();
        let inst = piano_core::instrument::Instrument::new(model, 48_000.0);
        let max = (piano_core::mics::MAX_NOISE_DELAY * 48_000.0).round() as usize;
        assert!(inst.noise_paths.iter().all(|&(g, d)| g.is_finite() && d <= max), "{:?}", inst.noise_paths);
        let mut engine = piano_core::Engine::with_instrument(piano_core::EngineConfig::default(), std::sync::Arc::new(inst));
        let mut out = vec![0.0f32; engine.config().max_block];
        engine.process(&[piano_core::TimedEvent { frame: 0, event: Event::NoteOn { note: 40, velocity: 90 } }], &mut out);
        assert!(out.iter().all(|x| x.is_finite()));
    }

    /// The noises heard directly are set at the close set-up
    /// (crate::mics::noise_paths): its pair and its gain are the reference.
    #[test]
    fn the_noises_reference_is_the_close_set_up() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../archive/presets");
        let m = load_over(&root.join("listening/Microphones/close.toml"), &PianoModel::default()).unwrap();
        let sb = m.soundboard.unwrap();
        assert!(sb.mics_relative);
        assert_eq!(sb.mic_gain_db, piano_core::mics::NOISE_REFERENCE_GAIN_DB);
        let at: Vec<_> = sb.mics.iter().map(|m| m.at).collect();
        assert_eq!(at, piano_core::mics::NOISE_REFERENCE.to_vec());
    }

    #[test]
    fn listening_and_touch_presets_are_laid_over_the_sound() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../archive/presets");
        assert!(is_overlay(&root.join("listening/Microphones/close.toml")));
        assert!(is_overlay(&root.join("touch/recorded_performances.toml")));
        assert!(!is_overlay(&root.join("instruments/Character/honky_tonk.toml")));
        assert!(!is_overlay(&root.join("default.toml")));
        // A user folder named "listening" above an instrument family.
        assert!(!is_overlay(Path::new("/home/listening/presets/instruments/Grand/a.toml")));
        let base = PianoModel { hardness: 0.77, ..Default::default() };
        let m = load_over(&root.join("listening/Microphones/close.toml"), &base).unwrap();
        assert_eq!((m.hardness, m.soundboard.unwrap().mic_gain_db), (0.77, -7.4));
        let m = load_over(&root.join("default.toml"), &base).unwrap();
        assert_eq!(m.hardness, PianoModel::default().hardness);
    }

    #[test]
    fn decodes_channel_messages() {
        assert_eq!(decode_midi(&[0x93, 60, 100]), Some(Event::NoteOn { note: 60, velocity: 100 }));
        assert_eq!(decode_midi(&[0x80, 60, 30]), Some(Event::NoteOff { note: 60, velocity: 30 }));
        assert_eq!(decode_midi(&[0xB0, 64, 127]), Some(Event::Control { cc: 64, value: 127 }));
        assert_eq!(decode_midi(&[0xF8]), None);
    }
}
