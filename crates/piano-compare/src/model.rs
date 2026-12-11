//! The model's notes, rendered as the bench renders them: close microphones
//! in a studio, played on the Disklavier's velocity scale, each note alone
//! in a fresh engine. Renders are cached on disk by a hash of the full
//! preset, of the engine's sources (build.rs) and of the rendering
//! ([`piano_technician::render`], [`PROTOCOL`]), so a changed preset, engine
//! or protocol renders again and an unchanged one never.

use piano_core::{params::PianoModel, Quality};
use std::path::{Path, PathBuf};

pub use piano_technician::render::{Renderer, BLOCK, HOLD, RELEASE_HOLD, RELEASE_TAIL, SR, TAIL};
/// Change it when `Renderer::note` renders differently.
const PROTOCOL: u32 = 1;
/// Change it when `Renderer::note_released` renders differently.
const RELEASE_PROTOCOL: u32 = 1;

/// Listening presets of the bench (tools/bench.py LISTENING, PLAYBACK).
pub const LISTENING: [&str; 3] = [
    "archive/presets/listening/Microphones/close.toml",
    "archive/presets/listening/Room/studio.toml",
    "archive/presets/touch/disklavier_playback.toml",
];

pub struct ModelSpec {
    pub label: String,
    pub model: PianoModel,
    pub quality: Quality,
    /// Folder of this preset's renders.
    pub dir: PathBuf,
    /// Folder of its renders released at [`RELEASE_HOLD`], under their own
    /// key: the renders held 3.5 s keep theirs.
    pub release_dir: PathBuf,
}

/// An instrument as the bench hears it: [`LISTENING`] laid over it, as the
/// offline benchmark lays it (tools/bench.py), the Simple page's macros
/// kept. (The strike pass renders [`piano_technician::render::bench_model`],
/// which leaves out the lid, space and touch.)
pub fn with_listening(root: &Path, mut model: PianoModel) -> Result<PianoModel, String> {
    for l in LISTENING {
        model = piano_host::load_listening(&root.join(l), &model)?;
    }
    Ok(model)
}

pub fn load(root: &Path, preset: Option<&Path>, quality: Quality, cache: &Path) -> Result<ModelSpec, String> {
    let mut model = match preset {
        Some(p) => piano_host::load_preset(p)?,
        None => PianoModel::default(),
    };
    model = with_listening(root, model)?;
    let velocities: Vec<u8> = crate::sources::LAYERS.iter().map(|l| l.2).collect();
    let key = format!(
        "{}\nengine {}\nprotocol {PROTOCOL} sr {SR} hold {HOLD} tail {TAIL} block {BLOCK} velocities {velocities:?}",
        piano_host::preset_toml(&model),
        env!("ENGINE_HASH"),
    );
    let hash = |key: &str| format!("{}-{:012x}", quality.name(), key.bytes().fold(0xcbf29ce484222325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100000001b3)) & 0xffff_ffff_ffff);
    let release_key = format!("{key}\nrelease protocol {RELEASE_PROTOCOL} hold {RELEASE_HOLD} tail {RELEASE_TAIL}");
    let name = preset.and_then(|p| p.file_stem()).and_then(|s| s.to_str()).unwrap_or("default").to_string();
    let folder = |h: String| format!("{name}-{h}").replace(' ', "_");
    Ok(ModelSpec {
        label: format!("Model · {name}"),
        model,
        quality,
        dir: cache.join("model").join(folder(hash(&key))),
        release_dir: cache.join("model-release").join(folder(hash(&release_key))),
    })
}

pub fn write_wav(path: &Path, ch: &[Vec<f32>; 2]) -> Result<(), String> {
    if let Some(d) = path.parent() {
        std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
    }
    let tmp = path.with_extension("part");
    let spec = hound::WavSpec { channels: 2, sample_rate: SR, bits_per_sample: 32, sample_format: hound::SampleFormat::Float };
    let mut w = hound::WavWriter::create(&tmp, spec).map_err(|e| e.to_string())?;
    for (a, b) in ch[0].iter().zip(&ch[1]) {
        w.write_sample(*a).map_err(|e| e.to_string())?;
        w.write_sample(*b).map_err(|e| e.to_string())?;
    }
    w.finalize().map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, path).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The player's button hears an instrument through the bench's
    /// listening built into piano_technician; the compare tool reads the
    /// same files from the repository: the same text. The two loaders then
    /// differ on purpose: the compare tool lays the bench's files over the
    /// preset and keeps whatever else of its listening they leave (as the
    /// offline benchmark does), the strike pass's bench puts the whole
    /// listening back to its own (the equaliser, the room, the Simple
    /// page's lid, space and touch). On the shipped instruments the compare
    /// tool's model is the preset with the built-in texts laid over it, and
    /// the strike bench hears it as it hears the preset.
    #[test]
    fn the_bench_built_in_is_the_bench_read_from_its_files() {
        use piano_technician::render::bench_model;
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        for (path, text) in piano_technician::render::LISTENING {
            assert_eq!(std::fs::read_to_string(root.join(path)).unwrap(), text, "{path}");
        }
        for f in std::fs::read_dir(root.join("presets/instruments/Concert grand")).unwrap() {
            let f = f.unwrap().path();
            if f.extension().is_some_and(|e| e == "toml") {
                let m = piano_host::load_preset(&f).unwrap();
                let built_in = piano_technician::render::LISTENING.iter().fold(m, |m, (_, text)| piano_host::overlay_preset(&m, text).unwrap());
                assert!(with_listening(&root, m).unwrap() == built_in, "{}: the compare tool lays the bench's files", f.display());
                assert!(bench_model(&with_listening(&root, m).unwrap()).unwrap() == bench_model(&m).unwrap(), "{}", f.display());
            }
        }
        // A preset with its own listening beyond what the bench's files set.
        let mut m = piano_host::load_preset(&root.join("presets/instruments/Concert grand/concert_grand.toml")).unwrap();
        (m.macros.lid, m.macros.space, m.macros.touch) = (-1.0, 0.5, 1.0);
        m.eq.high.gain_db = 3.0;
        m.room.tail_gain = 2.0;
        let bench = bench_model(&PianoModel::default()).unwrap();
        let kept = with_listening(&root, m).unwrap();
        assert_eq!((kept.macros.lid, kept.macros.space, kept.macros.touch), (-1.0, 0.5, 1.0), "the compare tool keeps the macros");
        assert_eq!((kept.eq.high.gain_db, kept.room.tail_gain), (3.0, 2.0), "and the equaliser and room the files leave");
        let left = bench_model(&m).unwrap();
        assert_eq!((left.macros.lid, left.macros.space, left.macros.touch), (0.0, 0.0, 0.0), "the strike pass's bench leaves the macros out");
        assert_eq!((left.eq.high.gain_db, left.room.tail_gain), (bench.eq.high.gain_db, bench.room.tail_gain), "and puts back its own equaliser and room");
    }
}
