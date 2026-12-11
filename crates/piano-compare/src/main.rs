//! unsampled-piano-compare: the model against the recorded real pianos,
//! note by note (docs/compare_tool.md).

mod app;
mod audio;
mod jobs;
mod loudness;
mod measure;
mod model;
mod plot;
mod retouch;
mod score;
mod settings;
mod sources;
mod strike;

use clap::Parser;
use std::path::{Path, PathBuf};

#[derive(Parser)]
#[command(name = "unsampled-piano-compare", about = "Compare the model with the recorded real pianos, key by key")]
#[command(group = clap::ArgGroup::new("headless").args(["score", "retouch", "strike"]).multiple(false))]
struct Cli {
    /// Instrument preset of the model (default: the Concert grand).
    #[arg(long)]
    preset: Option<PathBuf>,
    /// The engine's default instrument instead of a preset.
    #[arg(long, conflicts_with = "preset")]
    default_instrument: bool,
    /// Leave the model out (only the recordings).
    #[arg(long)]
    no_model: bool,
    /// Engine quality of the model's renders: overkill, full, balanced, light.
    #[arg(long, default_value = "full")]
    quality: String,
    /// Another note set to show: NAME=DIR (<note>v<layer>.wav|flac);
    /// append :target to count it as a real piano.
    #[arg(long = "set", value_name = "NAME=DIR[:target]")]
    sets: Vec<String>,
    /// Folder of the measure cache and of the model's renders
    /// (default: out/compare-tool in the main checkout).
    #[arg(long)]
    cache: Option<PathBuf>,
    /// Threads measuring the recordings.
    #[arg(long, default_value_t = 4)]
    analysers: usize,
    /// Notes of the model rendered at once (each uses about 3 cores).
    #[arg(long, default_value_t = 2)]
    renderers: usize,
    /// Key shown first (default: the last one).
    #[arg(long)]
    note: Option<String>,
    /// Layer shown first: pp, mf or ff (default: the last one).
    #[arg(long)]
    layer: Option<String>,
    /// No window: render and measure the model, write its z over all the
    /// measures to this JSON file.
    #[arg(long, value_name = "FILE", conflicts_with = "no_model")]
    score: Option<PathBuf>,
    /// Print where C8's hammer strikes on the law alone, as hung and as
    /// played (shares of its speaking length, as JSON), and exit: the
    /// parameter search keeps it within a real grand's 1/12 to 1/17
    /// (tools/compare_search.py). Alone: not with another headless command.
    #[arg(long, conflicts_with_all = ["score", "strike", "retouch", "no_model"])]
    c8_strike: bool,
    /// With --score: real pianos left out of the band (their keys, comma separated).
    #[arg(long, value_delimiter = ',', requires = "score")]
    band_without: Vec<String>,
    /// With --score, --retouch or --strike: threads rendering and measuring.
    #[arg(long, default_value_t = 5, requires = "headless")]
    score_threads: usize,
    /// With --score: also write every key's and layer's value of the model
    /// and of the pianos judging it, measure by measure.
    #[arg(long, requires = "score")]
    score_notes: bool,
    /// No window: search per-key technician retouches (`[technician]`) that
    /// bring the model's unevenness along the keyboard closer to this note
    /// set's (`splendid`); `none` with --retouch-target even.
    #[arg(long, value_name = "REFERENCE", conflicts_with_all = ["no_model", "score"])]
    retouch: Option<String>,
    /// With --retouch: `match` the reference's departures from its trend,
    /// or make the model's `even`.
    #[arg(long, default_value = "match", requires = "retouch")]
    retouch_target: String,
    /// With --retouch: the tables retouched (comma separated).
    #[arg(long, value_delimiter = ',', default_value = "voicing,unison,blow", requires = "retouch")]
    retouch_tables: Vec<String>,
    /// With --retouch: the layers fitted, pp, mf, ff (default: mf and ff
    /// where the reference has them).
    #[arg(long, value_delimiter = ',', requires = "retouch")]
    retouch_layers: Vec<String>,
    /// With --retouch: weight of the step from one key to the next (0: every
    /// key on its own).
    #[arg(long, default_value_t = retouch::SMOOTH, requires = "retouch")]
    retouch_smooth: f64,
    /// With --retouch: folder of the output (technician.toml, retouched.toml,
    /// report.json, report.md); never the input preset's own file.
    #[arg(long, value_name = "DIR", default_value = "out/retouch", requires = "retouch")]
    retouch_out: PathBuf,
    /// With --retouch: only measure how far a unison width set on the other
    /// keys leaks into a key's render (the undamped strings), into
    /// isolation.json.
    #[arg(long, requires = "retouch")]
    retouch_isolation: bool,
    /// No window: place each key's hammer along its strings (`[technician]`
    /// strike), in a pass of its own before the retouch: the comb of the
    /// partials read where it shows, trial places in the treble
    /// (docs/technician.md, "The strike point"). The reference: a note set's
    /// key (`splendid`); `none` with --strike-target even.
    #[arg(long, value_name = "REFERENCE", conflicts_with_all = ["no_model", "score", "retouch"])]
    strike: Option<String>,
    /// With --strike: `match` the reference's line and its treble's balance
    /// key by key, or `even` the model's own treble.
    #[arg(long, default_value = "match", requires = "strike")]
    strike_target: String,
    /// With --strike: the layers judged, pp, mf, ff (default: mf and ff
    /// where the reference has them).
    #[arg(long, value_delimiter = ',', requires = "strike")]
    strike_layers: Vec<String>,
    /// With --strike: weight of the step from one key to the next in the
    /// treble.
    #[arg(long, default_value_t = strike::SMOOTH, requires = "strike")]
    strike_smooth: f64,
    /// With --strike: folder of the output (technician.toml, retouched.toml,
    /// report.json, report.md).
    #[arg(long, value_name = "DIR", default_value = "out/strike", requires = "strike")]
    strike_out: PathBuf,
}

/// The repository: the folder holding bench/references.json, from the
/// current directory up, else this crate's.
fn repo_root() -> PathBuf {
    if let Ok(cwd) = std::env::current_dir()
        && let Some(r) = cwd.ancestors().find(|a| a.join("bench/references.json").is_file()) {
            return r.to_path_buf();
        }
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().unwrap_or_else(|_| PathBuf::from("."))
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let cli = Cli::parse();
    let root = repo_root();
    let main = sources::main_checkout(&root);
    let cache = cli.cache.unwrap_or_else(|| main.join("out").join("compare-tool"));
    let mut srcs = sources::bench_sources(&root)?;
    for s in &cli.sets {
        let (name, rest) = s.split_once('=').ok_or("--set takes NAME=DIR")?;
        let (dir, target) = match rest.strip_suffix(":target") {
            Some(d) => (d, true),
            None => (rest, false),
        };
        srcs.push(sources::Source {
            key: name.into(),
            label: name.into(),
            description: format!("--set {s}"),
            role: if target { sources::Role::Target } else { sources::Role::Info },
            dynamics: false,
            held: None,
            dir: PathBuf::from(dir),
            files: Default::default(),
        });
    }
    let missing: Vec<String> = srcs.iter().filter(|s| !s.dir.is_dir()).map(|s| format!("{} ({})", s.key, s.dir.display())).collect();
    if !missing.is_empty() {
        eprintln!("note sets not found, left out: {}", missing.join(", "));
        srcs.retain(|s| s.dir.is_dir());
    }
    let spec = if cli.no_model {
        None
    } else {
        let quality = piano_core::Quality::from_name(&cli.quality).ok_or_else(|| format!("unknown quality {:?}", cli.quality))?;
        let default = root.join("presets/instruments/Concert grand/concert_grand.toml");
        let preset = match (&cli.preset, cli.default_instrument) {
            (Some(p), _) => Some(p.clone()),
            (None, false) if default.is_file() => Some(default),
            _ => None,
        };
        let spec = model::load(&root, preset.as_deref(), quality, &cache)?;
        eprintln!("model: {} (renders in {})", spec.label, spec.dir.display());
        Some((spec, preset))
    };
    let (spec, preset) = match spec {
        Some((s, p)) => (Some(s), p),
        None => (None, None),
    };
    if srcs.is_empty() && spec.is_none() {
        return Err("nothing to compare: no note set found and --no-model".into());
    }
    let cache_file = cache.join(format!("measures-v{}.json", measure::VERSION));
    if cli.c8_strike {
        let spec = spec.as_ref().ok_or("--c8-strike needs the model")?;
        let played = spec.quality.apply(&spec.model).with_macros();
        let n = played.note(108);
        let mut law = played;
        law.strike_ratio_spread = 0.0;
        law.technician.strike = piano_core::params::KeyTable::FLAT;
        println!("{}", serde_json::json!({ "law": law.note(108).strike_pos, "hung": n.strike_hung, "played": n.strike_pos }));
        return Ok(());
    }
    if let Some(out) = &cli.score {
        let spec = spec.as_ref().ok_or("--score needs the model")?;
        return score::run(srcs, spec, cache_file, &cli.band_without, cli.score_threads, out, cli.score_notes);
    }
    if let Some(reference) = &cli.strike {
        let spec = spec.as_ref().ok_or("--strike needs the model")?;
        let target = retouch::Target::parse(&cli.strike_target).ok_or("--strike-target: match or even")?;
        let layers = cli.strike_layers.iter().map(|l| sources::parse_layer(l.trim()).ok_or("--strike-layers: pp, mf or ff")).collect::<Result<Vec<_>, _>>()?;
        if !(cli.strike_smooth >= 0.0 && cli.strike_smooth.is_finite()) {
            return Err("--strike-smooth: a weight of 0 or more".into());
        }
        let opts = strike::Options { reference: reference.clone(), target, layers, smooth: cli.strike_smooth, out: cli.strike_out.clone(), threads: cli.score_threads };
        return strike::run(srcs, &root, &spec.model, spec.quality, preset.as_deref(), cache_file, &opts);
    }
    if let Some(reference) = &cli.retouch {
        let spec = spec.as_ref().ok_or("--retouch needs the model")?;
        let target = retouch::Target::parse(&cli.retouch_target).ok_or("--retouch-target: match or even")?;
        let tables = cli
            .retouch_tables
            .iter()
            .map(|t| match retouch::Table::parse(t) {
                Some(retouch::Table::Strike) => Err("--retouch-tables: the strike point has its own pass, --strike, run before the retouch (docs/technician.md)".to_string()),
                Some(t) => Ok(t),
                None => Err(format!("--retouch-tables: {t:?} is not voicing, unison or blow")),
            })
            .collect::<Result<Vec<_>, _>>()?;
        let layers = cli.retouch_layers.iter().map(|l| sources::parse_layer(l.trim()).ok_or("--retouch-layers: pp, mf or ff")).collect::<Result<Vec<_>, _>>()?;
        if !(cli.retouch_smooth >= 0.0 && cli.retouch_smooth.is_finite()) {
            return Err("--retouch-smooth: a weight of 0 or more".into());
        }
        let opts = retouch::Options {
            reference: reference.clone(),
            target,
            tables,
            layers,
            smooth: cli.retouch_smooth,
            out: cli.retouch_out.clone(),
            threads: cli.score_threads,
            isolation: cli.retouch_isolation,
        };
        return retouch::run(srcs, &root, &spec.model, spec.quality, preset.as_deref(), cache_file, &opts);
    }
    let viewport = egui::ViewportBuilder::default()
        .with_inner_size([1500.0, 950.0])
        .with_min_inner_size([900.0, 500.0])
        .with_title("Unsampled Piano: compare with real pianos")
        .with_app_id("unsampled-piano-compare");
    let options = eframe::NativeOptions { viewport, ..Default::default() };
    let (analysers, renderers) = (cli.analysers.clamp(1, 8), cli.renderers.clamp(1, 4));
    let note = match &cli.note {
        Some(n) => Some(sources::parse_key(n).ok_or("--note: a key from A0 to C8")?),
        None => None,
    };
    let layer = match &cli.layer {
        Some(l) => Some(sources::parse_layer(l).ok_or("--layer: pp, mf or ff")?),
        None => None,
    };
    eframe::run_native(
        "unsampled-piano-compare",
        options,
        Box::new(move |cc| Ok(Box::new(app::App::new(&cc.egui_ctx, srcs, spec, cache_file, analysers, renderers, note, layer)))),
    )?;
    Ok(())
}
