//! Deterministic offline renderer. Same input and options → bit-identical WAV.

use clap::{Parser, Subcommand};
use piano_core::{Engine, EngineConfig, Event, TimedEvent};
use std::path::PathBuf;

#[derive(Parser)]
#[command(name = "unsampled-piano-render", about = "Render MIDI to WAV with the physical piano engine")]
struct Cli {
    #[command(subcommand)]
    cmd: Cmd,
    #[arg(long, global = true, default_value_t = 48_000)]
    sr: u32,
    #[arg(long, global = true, default_value_t = 128)]
    block: usize,
    /// Seconds rendered after the last event.
    #[arg(long, global = true, default_value_t = 3.0)]
    tail: f64,
    /// Instrument preset (TOML).
    #[arg(long, global = true)]
    preset: Option<PathBuf>,
    /// Listening presets (microphones, room) applied over the instrument,
    /// in order (archive/presets/listening/…).
    #[arg(long, global = true)]
    listening: Vec<PathBuf>,
    /// CPU quality: overkill (no shortcut, the reference), full (default),
    /// balanced or light (docs/performance.md).
    #[arg(long, global = true, default_value = "full")]
    quality: String,
    /// Threads the engine renders on, as the player's setting (the output
    /// is the same, bit for bit, whatever the count).
    #[arg(long, global = true, default_value_t = 1)]
    threads: usize,
    /// Apply the player's output stage as the preset sets it (compressor,
    /// limiter with its look-ahead), as the player and the plugin do, and
    /// print the output's integrated loudness (EBU R128). Without it the
    /// file is the engines' output, nothing limited. For midi, note and
    /// sweep: replay always goes through the output stage the recording
    /// had, as the player did.
    #[arg(long, global = true)]
    output_stage: bool,
}

#[derive(Subcommand)]
enum Cmd {
    /// Render a standard MIDI file (all tracks and channels merged).
    Midi { input: PathBuf, output: PathBuf },
    /// Render one note.
    Note {
        output: PathBuf,
        #[arg(long)]
        note: u8,
        #[arg(long, default_value_t = 100)]
        velocity: u8,
        /// Key held for this many seconds.
        #[arg(long, default_value_t = 4.0)]
        hold: f64,
    },
    /// Write the full default preset (every parameter) to a TOML file.
    DumpPreset { output: PathBuf },
    /// Render a player's flight recording again (the folder it wrote when
    /// it stopped), block for block, and compare with the audio it kept.
    Replay { dir: PathBuf, output: PathBuf },
    /// Every key from A0 to C8, one per `step` seconds.
    Sweep {
        output: PathBuf,
        #[arg(long, default_value_t = 90)]
        velocity: u8,
        #[arg(long, default_value_t = 0.5)]
        step: f64,
        /// Hold the sustain pedal down for the whole sweep (all strings ring).
        #[arg(long)]
        sustain: bool,
    },
}

/// (time in seconds, event)
type Timeline = Vec<(f64, Event)>;

fn midi_timeline(path: &std::path::Path) -> Result<Timeline, Box<dyn std::error::Error>> {
    Ok(piano_host::read_midi_file(path)?)
}

/// Reads a flight recording's folder (crate piano-play's blackbox), and the
/// sample its audio starts at.
fn read_recording(dir: &std::path::Path) -> Result<(piano_control::replay::Recording, u64), Box<dyn std::error::Error>> {
    let text = std::fs::read_to_string(dir.join("events.txt"))?;
    let model = piano_host::load_preset(&dir.join("preset.toml"))?;
    let (mut sr, mut threads, mut quality, mut audio_from) = (48_000.0, 1usize, piano_core::Quality::default(), 0u64);
    // Recordings made before the line existed do not say whether the player
    // had an output per microphone: the stereo mix, as they always replayed.
    let mut channels = 2;
    let mut runs: Vec<(usize, usize)> = Vec::new();
    let mut events: Vec<(u64, Event)> = Vec::new();
    let mut swaps: Vec<(u64, piano_core::params::PianoModel)> = Vec::new();
    for line in text.lines() {
        let w: Vec<&str> = line.split_whitespace().collect();
        match w.as_slice() {
            ["sample_rate", v] => sr = v.parse()?,
            ["threads", v] => threads = v.parse()?,
            ["channels", v] => channels = v.parse()?,
            ["quality", v] => quality = piano_core::Quality::from_name(v).unwrap_or_default(),
            ["audio_from", v] => audio_from = v.parse()?,
            ["complete", "false"] => eprintln!("warning: the recording overflowed; the replay stops matching where it did"),
            ["B", len, count] => runs.push((len.parse()?, count.parse()?)),
            ["S", t, file] => swaps.push((t.parse()?, piano_host::load_preset(&dir.join(file))?)),
            ["E", t, kind, rest @ ..] => {
                let t: u64 = t.parse()?;
                let n = |i: usize| -> Result<u8, Box<dyn std::error::Error>> { Ok(rest.get(i).ok_or("short event")?.parse()?) };
                let e = match *kind {
                    "on" => Event::NoteOn { note: n(0)?, velocity: n(1)? },
                    "off" => Event::NoteOff { note: n(0)?, velocity: n(1)? },
                    "cc" => Event::Control { cc: n(0)?, value: n(1)? },
                    "hold" => Event::Hold { cc: n(0)?, down: n(1)? != 0 },
                    "all_off" => Event::AllNotesOff,
                    "param" => {
                        let id = piano_core::LiveParam::from_path(rest.first().ok_or("short event")?).ok_or("unknown parameter")?;
                        Event::Param { id, value: rest.get(1).ok_or("short event")?.parse()? }
                    }
                    k => return Err(format!("unknown event kind {k}").into()),
                };
                events.push((t, e));
            }
            _ => {}
        }
    }
    let cfg = EngineConfig { sample_rate: sr, model, quality, threads, channels, ..Default::default() };
    Ok((piano_control::replay::Recording { cfg, runs, events, swaps }, audio_from))
}

/// Renders a flight recording with the same blocks, events, rebuilt
/// instruments, preset, rate, threads, quality and outputs, through the same
/// output stage, writes it, and compares the part the player kept with what
/// it played.
fn replay(dir: &std::path::Path, output: &std::path::Path, threads_cli: usize) -> Result<(), Box<dyn std::error::Error>> {
    let (mut rec, audio_from) = read_recording(dir)?;
    if threads_cli > 1 {
        rec.cfg.threads = threads_cli;
    }
    let (sr, threads) = (rec.cfg.sample_rate, rec.cfg.threads);
    let t0 = std::time::Instant::now();
    let rebuilt = rec.swaps.len();
    let [l, r] = piano_control::replay::replay(&rec);
    let (total, events) = (l.len(), rec.events);
    let spec = hound::WavSpec { channels: 2, sample_rate: sr as u32, bits_per_sample: 32, sample_format: hound::SampleFormat::Float };
    let mut w = hound::WavWriter::create(output, spec)?;
    for (a, b) in l.iter().zip(&r) {
        w.write_sample(*a)?;
        w.write_sample(*b)?;
    }
    w.finalize()?;
    println!(
        "{}: {:.1} s, {} events, {rebuilt} instruments rebuilt, {} threads, rendered in {:.1} s",
        output.display(),
        total as f64 / sr,
        events.len(),
        threads,
        t0.elapsed().as_secs_f64()
    );
    // The part the player kept.
    let mut kept = hound::WavReader::open(dir.join("audio.wav"))?;
    let rec: Vec<f32> = kept.samples::<f32>().collect::<Result<_, _>>()?;
    let mut worst = (0.0f32, 0usize);
    let mut first = None;
    for (i, pair) in rec.chunks(2).enumerate() {
        let t = audio_from as usize + i;
        if t >= total {
            break;
        }
        let d = (pair[0] - l[t]).abs().max((pair[1] - r[t]).abs());
        if d > 0.0 && first.is_none() {
            first = Some(t);
        }
        if d > worst.0 {
            worst = (d, t);
        }
    }
    match first {
        None => println!("identical to what the player played (its last {:.1} s)", rec.len() as f64 / 2.0 / sr),
        Some(t) => println!(
            "differs from what the player played: first at {:.3} s, largest {:.3e} at {:.3} s",
            t as f64 / sr,
            worst.0,
            worst.1 as f64 / sr
        ),
    }
    Ok(())
}

/// The player's last stages on a render (`--output-stage`): compressor,
/// limiter, loudness meter, as in piano_control's slot.
struct OutputStage {
    compressor: piano_core::dynamics::CompressorStage,
    limiter: piano_core::limiter::Limiter,
    loudness: piano_core::loudness::Loudness,
    model: piano_core::params::PianoModel,
    /// Largest gain reductions (dB).
    compressed_db: f64,
    limited_db: f64,
}

impl OutputStage {
    fn new(sr: f64, model: piano_core::params::PianoModel) -> Self {
        Self {
            compressor: piano_core::dynamics::CompressorStage::new(sr, &model.compressor),
            limiter: piano_core::limiter::Limiter::new(sr),
            loudness: piano_core::loudness::Loudness::new(sr),
            model,
            compressed_db: 0.0,
            limited_db: 0.0,
        }
    }

    fn process(&mut self, out: &mut [&mut [f32]]) {
        // The filters' tails decay here, after the engine's own guard.
        let _guard = piano_core::denormal::DenormalGuard::new();
        let m = &self.model;
        self.compressed_db = self.compressed_db.max(self.compressor.process(out, &m.compressor));
        let ceiling = (m.limiter >= 0.5).then(|| 10f32.powf(m.limiter_ceiling_db.min(0.0) as f32 / 20.0));
        let ahead = self.limiter.lookahead_samples(m.limiter_lookahead_ms);
        let lowest = self.limiter.process_channels(out, ceiling, ahead);
        self.limited_db = self.limited_db.max(-20.0 * (lowest as f64).log10() + 0.0);
        let chans: Vec<&[f32]> = out.iter().map(|o| &o[..]).collect();
        self.loudness.process(&chans);
    }
}

/// The set-up's render (the stereo mix or one channel per microphone),
/// interleaved, through the output stage when there is one.
#[allow(clippy::too_many_arguments)]
fn render(tl: &Timeline, sr: u32, block: usize, tail: f64, model: piano_core::params::PianoModel, quality: piano_core::Quality, threads: usize, stage: &mut Option<OutputStage>) -> (Vec<f32>, usize, usize) {
    let cfg = EngineConfig { sample_rate: sr as f64, max_block: block, model, quality, threads, ..Default::default() };
    let mut engine = Engine::new(cfg);
    let end = tl.last().map_or(0.0, |e| e.0) + tail;
    let total = (end * sr as f64).ceil() as usize;
    let frames = total.next_multiple_of(block);
    // The set-up's channels: the stereo mix, or one per microphone.
    let channels = engine.channels();
    let mut chans = vec![vec![0.0f32; frames]; channels];
    let mut events: Vec<TimedEvent> = Vec::with_capacity(256);
    let mut next = 0;
    let mut peak_voices = 0;
    for bi in 0..frames / block {
        let start = bi * block;
        events.clear();
        while next < tl.len() {
            let f = (tl[next].0 * sr as f64).round() as usize;
            if f >= start + block {
                break;
            }
            events.push(TimedEvent { frame: (f.max(start) - start) as u32, event: tl[next].1 });
            next += 1;
        }
        let mut out: Vec<&mut [f32]> = chans.iter_mut().map(|c| &mut c[start..start + block]).collect();
        engine.process_channels(&events, &mut out);
        // Only the frames the file keeps (the last block runs past them).
        if let Some(s) = stage.as_mut() {
            let keep = (total - start).min(block);
            let mut kept: Vec<&mut [f32]> = out.iter_mut().map(|c| &mut c[..keep]).collect();
            s.process(&mut kept);
        }
        peak_voices = peak_voices.max(engine.active_voices());
    }
    let out = (0..total).flat_map(|t| chans.iter().map(move |c| c[t])).collect();
    (out, peak_voices, channels)
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let cli = Cli::parse();
    let mut model = match &cli.preset {
        Some(p) => piano_host::load_preset(p)?,
        None => Default::default(),
    };
    for l in &cli.listening {
        model = piano_host::load_listening(l, &model)?;
    }
    let (tl, output): (Timeline, PathBuf) = match cli.cmd {
        Cmd::DumpPreset { output } => {
            piano_host::save_preset(&model, &output)?;
            println!("{}", output.display());
            return Ok(());
        }
        Cmd::Midi { input, output } => (midi_timeline(&input)?, output),
        Cmd::Replay { dir, output } => {
            if cli.output_stage {
                return Err("--output-stage is for midi, note and sweep: replay always goes through the output stage the recording had".into());
            }
            return replay(&dir, &output, cli.threads);
        }
        Cmd::Note { output, note, velocity, hold } => {
            (vec![(0.0, Event::NoteOn { note, velocity }), (hold, Event::NoteOff { note, velocity: 64 })], output)
        }
        Cmd::Sweep { output, velocity, step, sustain } => {
            let mut tl = Vec::new();
            if sustain {
                tl.push((0.0, Event::Control { cc: 64, value: 127 }));
            }
            for (i, note) in (21u8..=108).enumerate() {
                let t = i as f64 * step;
                tl.push((t, Event::NoteOn { note, velocity }));
                tl.push((t + step * 0.9, Event::NoteOff { note, velocity: 64 }));
            }
            (tl, output)
        }
    };
    let t = std::time::Instant::now();
    let quality = piano_core::Quality::from_name(&cli.quality).ok_or_else(|| format!("unknown quality {:?}: overkill, full, balanced or light", cli.quality))?;
    let mut stage = cli.output_stage.then(|| OutputStage::new(cli.sr as f64, model));
    let (audio, peak_voices, channels) = render(&tl, cli.sr, cli.block, cli.tail, model, quality, cli.threads, &mut stage);
    let wall = t.elapsed().as_secs_f64();
    let dur = audio.len() as f64 / channels as f64 / cli.sr as f64;
    let peak = audio.iter().fold(0.0f32, |m, v| m.max(v.abs()));

    let spec = hound::WavSpec {
        channels: channels as u16,
        sample_rate: cli.sr,
        bits_per_sample: 32,
        sample_format: hound::SampleFormat::Float,
    };
    let mut w = hound::WavWriter::create(&output, spec)?;
    for s in &audio {
        w.write_sample(*s)?;
    }
    w.finalize()?;
    let hash = audio.iter().fold(0xcbf29ce484222325u64, |h, s| (h ^ s.to_bits() as u64).wrapping_mul(0x100000001b3));
    println!(
        "{}: {dur:.2} s, peak {:.1} dBFS, max {peak_voices} voices, rendered in {wall:.2} s ({:.1}× real time), hash {hash:016x}",
        output.display(),
        20.0 * peak.max(1e-12).log10(),
        dur / wall
    );
    if let Some(s) = stage {
        let lufs = s.loudness.integrated().map_or("—".to_string(), |l| format!("{l:.1} LUFS"));
        println!("output stage: integrated {lufs}, compressor up to {:.1} dB, limiter up to {:.1} dB", s.compressed_db, s.limited_db);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A recording that says how many outputs the player had is replayed on
    /// them, one made before that line in stereo: four microphones asking
    /// for an output each, all panned left (the mix leaves the right silent).
    #[test]
    fn a_recording_replays_on_the_outputs_it_names() {
        let dir = std::env::temp_dir().join(format!("piano-render-replay-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut model = piano_core::params::PianoModel::default();
        let sb = model.soundboard.as_mut().unwrap();
        assert_eq!(sb.mics.len(), 4);
        sb.outputs_per_mic = true;
        sb.mics.as_mut_slice().iter_mut().for_each(|m| m.pan = -1.0);
        piano_host::save_preset(&model, &dir.join("preset.toml")).unwrap();
        for (line, channels, separate) in [("", 2, false), ("channels 2\n", 2, false), ("channels 8\n", 8, true)] {
            let text = format!("sample_rate 48000\nthreads 1\n{line}quality light\naudio_from 0\nB 128 60\nE 0 on 60 110\n");
            std::fs::write(dir.join("events.txt"), text).unwrap();
            let (rec, _) = read_recording(&dir).unwrap();
            assert_eq!(rec.cfg.channels, channels, "{line:?}");
            let [l, r] = piano_control::replay::replay(&rec).map(|c| c.iter().fold(0.0f32, |p, x| p.max(x.abs())));
            assert!(l > 1e-3 && (r > 1e-3) == separate, "{line:?}: left {l}, right {r}");
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
