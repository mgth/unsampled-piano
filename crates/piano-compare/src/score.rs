//! The tool without its window: every note of the model rendered and measured
//! as in the window, then its z over all the measures, written as JSON. It
//! lets a preset be judged from a script (docs/compare_tool.md).

use crate::app::{mean_sd, tf};
use crate::jobs::{low_priority, Cache, Stamp};
use crate::measure::{self, Analysis, Def, Id, DEFS};
use crate::model::{self, ModelSpec, Renderer};
use crate::sources::{note_name, Role, Source, HIGH, LAYERS, LOW};
use serde_json::json;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

/// A z counts as off beyond this, as the red of the window.
const OFF: f64 = 2.0;
/// In the mean gap, no measure weighs more than this: a reference that reads
/// its noise floor must not decide alone.
const CLIP: f64 = 3.0;
const REGISTERS: [(&str, u8, u8); 4] = [("bass", 21, 47), ("middle", 48, 71), ("treble", 72, 95), ("top", 96, 108)];

#[derive(Default, Clone, Copy, Debug, PartialEq)]
struct Tally {
    count: usize,
    off: usize,
    sum: f64,
}

impl Tally {
    fn add(&mut self, z: f64) {
        self.count += 1;
        self.off += usize::from(z.abs() > OFF);
        self.sum += z.abs().min(CLIP);
    }

    fn mean(&self) -> f64 {
        if self.count == 0 { 0.0 } else { self.sum / self.count as f64 }
    }

    fn json(&self) -> serde_json::Value {
        json!({ "count": self.count, "off": self.off, "mean": self.mean() })
    }
}

/// Runs `work` over the items on `threads` threads, at low priority and on
/// the renderers' cores ([`low_priority`]): they render.
pub(crate) fn parallel<T: Sync, R: Send>(items: &[T], threads: usize, work: impl Fn(&T) -> R + Sync) -> Vec<R> {
    let (next, out) = (AtomicUsize::new(0), Mutex::new(Vec::with_capacity(items.len())));
    std::thread::scope(|s| {
        for _ in 0..threads.max(1) {
            s.spawn(|| {
                low_priority(true);
                while let Some(item) = items.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let r = work(item);
                    out.lock().unwrap().push(r);
                }
            });
        }
    });
    out.into_inner().unwrap()
}

pub(crate) type Results = HashMap<(u8, u8), Analysis>;

fn value(results: &Results, dynamics: bool, midi: u8, layer: u8, d: &Def) -> Option<f64> {
    if d.id == Id::Dynamics {
        if !dynamics {
            return None;
        }
        let level = |l| results.get(&(midi, l)).and_then(|a| a.level_db);
        return Some(level(13)? - level(4)?);
    }
    results.get(&(midi, layer))?.get(d.id)
}

/// The recordings' measures, from the cache or measured now.
pub(crate) fn recordings(source: &Source, cache: &Mutex<Cache>, threads: usize) -> Result<Results, String> {
    let mut out = Results::new();
    let mut todo: Vec<((u8, u8), PathBuf)> = Vec::new();
    for (&key, path) in &source.files {
        match cache.lock().unwrap().get(path) {
            Some(a) => {
                out.insert(key, a);
            }
            None => todo.push((key, path.clone())),
        }
    }
    let done = parallel(&todo, threads, |(key, path): &((u8, u8), PathBuf)| {
        let (channels, sr) = piano_analysis::io::read_channels(path).map_err(|e| format!("{}: {e}", path.display()))?;
        Ok::<_, String>((*key, path.clone(), measure::analyse(&channels, sr, key.0, source.held)))
    });
    for r in done {
        let (key, path, analysis) = r?;
        if let Some(stamp) = Stamp::of(&path) {
            cache.lock().unwrap().put(&path, stamp, analysis.clone());
        }
        out.insert(key, analysis);
    }
    Ok(out)
}

/// Every note of the model, rendered and measured in memory; with the
/// release measures of a second render, released at
/// [`model::RELEASE_HOLD`], at the keys and layers in `released`.
fn model_notes(spec: &ModelSpec, threads: usize, released: &[(u8, u8)]) -> Results {
    let keys: Vec<u8> = (LOW..=HIGH).collect();
    let layers: Vec<u8> = LAYERS.iter().map(|l| l.0).collect();
    render_notes(&Renderer::new(&spec.model, spec.quality), &keys, &layers, released, threads)
}

/// The notes of `keys` at `layers` of a renderer's model, rendered and
/// measured in memory, nothing written to disk; with the release measures
/// of a second render at the keys and layers in `released` (none rendered
/// when it is empty). A search renders only what it measures this way.
pub(crate) fn render_notes(renderer: &Renderer, keys: &[u8], layers: &[u8], released: &[(u8, u8)], threads: usize) -> Results {
    let notes: Vec<(u8, u8, u8, bool)> = keys
        .iter()
        .flat_map(|&m| LAYERS.iter().filter(|x| layers.contains(&x.0)).map(move |&(l, _, v)| (m, l, v, false)))
        .chain(released.iter().filter_map(|&(m, l)| LAYERS.iter().find(|x| x.0 == l).map(|x| (m, l, x.2, true))))
        .collect();
    let done = parallel(&notes, threads, |&(midi, layer, velocity, release)| {
        let sr = f64::from(model::SR);
        let a = if release {
            measure::analyse_release(&renderer.note_released(midi, velocity), sr, model::RELEASE_HOLD)
        } else {
            measure::analyse(&renderer.note(midi, velocity), sr, midi, Some(model::HOLD))
        };
        ((midi, layer), release, a)
    });
    let mut out = Results::new();
    let mut releases = Vec::new();
    for (key, release, a) in done {
        if release {
            releases.push((key, a));
        } else {
            out.insert(key, a);
        }
    }
    for (key, r) in releases {
        if let Some(a) = out.get_mut(&key) {
            for d in DEFS.iter().filter(|d| d.released()) {
                let i = measure::index(d.id);
                a.values[i] = r.values[i];
            }
        }
    }
    out
}

fn median(v: &mut [f64]) -> Option<f64> {
    if v.is_empty() {
        return None;
    }
    v.sort_by(f64::total_cmp);
    let n = v.len();
    Some(if n % 2 == 1 { v[n / 2] } else { 0.5 * (v[n / 2 - 1] + v[n / 2]) })
}

#[allow(clippy::too_many_arguments)]
pub fn run(
    mut sources: Vec<Source>,
    spec: &ModelSpec,
    cache_file: PathBuf,
    without: &[String],
    threads: usize,
    out: &Path,
    notes: bool,
) -> Result<(), Box<dyn std::error::Error>> {
    // The instrument is built on this thread: it starts at low priority too.
    low_priority(true);
    for key in without {
        if !sources.iter().any(|s| s.key == *key && s.role == Role::Target) {
            return Err(format!("--band-without: {key} is not a real piano of the bench").into());
        }
    }
    for s in &mut sources {
        s.scan();
    }
    let band: Vec<&Source> = sources.iter().filter(|s| s.role == Role::Target && !without.contains(&s.key)).collect();
    // The release measures are judged by the pianos whose notes release the
    // key within the file (Liang, MAPS), whatever the band: the others hold.
    let release_band: Vec<&Source> = sources.iter().filter(|s| s.releases()).collect();
    let cache = Mutex::new(Cache::open(cache_file));
    let mut measured = Vec::with_capacity(band.len());
    for s in &band {
        measured.push((s.key.as_str(), recordings(s, &cache, threads)?, s.dynamics));
    }
    let mut release_measured = Vec::with_capacity(release_band.len());
    for s in &release_band {
        release_measured.push((s.key.as_str(), recordings(s, &cache, threads)?, false));
    }
    cache.lock().unwrap().save();
    // The model's release is rendered only where it can be judged: one of
    // those pianos with a release measure at the key and layer.
    let released: Vec<(u8, u8)> = (LOW..=HIGH)
        .flat_map(|m| LAYERS.iter().map(move |l| (m, l.0)))
        .filter(|&(m, l)| {
            release_measured
                .iter()
                .any(|(_, res, _)| res.get(&(m, l)).is_some_and(|a| DEFS.iter().any(|d| d.released() && a.get(d.id).is_some())))
        })
        .collect();
    let model = model_notes(spec, threads, &released);

    let (mut all, mut by_measure, mut by_register) =
        (Tally::default(), vec![Tally::default(); DEFS.len()], [Tally::default(); REGISTERS.len()]);
    let mut cells = vec![[Tally::default(); REGISTERS.len()]; DEFS.len()];
    // Model's values and the band's means, per measure and register.
    let mut values = vec![vec![(Vec::new(), Vec::new()); REGISTERS.len()]; DEFS.len()];
    let mut per_note = Vec::new();
    for midi in LOW..=HIGH {
        let register = REGISTERS.iter().position(|r| (r.1..=r.2).contains(&midi)).unwrap_or(0);
        for &(layer, lname, _) in &LAYERS {
            for (i, d) in DEFS.iter().enumerate() {
                let Some(v) = value(&model, true, midi, layer, d).map(|v| tf(v, d.log)).filter(|v| v.is_finite()) else { continue };
                let judges = if d.released() { &release_measured } else { &measured };
                let judged: Vec<(&str, f64)> = judges
                    .iter()
                    .filter_map(|(key, res, dynamics)| Some((*key, value(res, *dynamics, midi, layer, d)?)))
                    .map(|(key, x)| (key, tf(x, d.log)))
                    .filter(|x| x.1.is_finite())
                    .collect();
                let r: Vec<f64> = judged.iter().map(|x| x.1).collect();
                if r.len() < d.judges() {
                    continue;
                }
                let (mean, sd) = mean_sd(&r);
                let z = (v - mean) / sd.max(d.floor);
                all.add(z);
                by_measure[i].add(z);
                by_register[register].add(z);
                cells[i][register].add(z);
                values[i][register].0.push(v);
                values[i][register].1.push(mean);
                if notes {
                    let un = |x: f64| if d.log { 10f64.powf(x) } else { x };
                    per_note.push(json!({
                        "measure": d.name, "key": note_name(midi), "layer": lname,
                        "model": un(v), "z": z,
                        "band": judged.iter().map(|&(key, x)| (key.to_string(), json!(un(x)))).collect::<serde_json::Map<_, _>>(),
                    }));
                }
            }
        }
    }
    let measures: serde_json::Map<String, serde_json::Value> = DEFS
        .iter()
        .enumerate()
        .map(|(i, d)| {
            let mut m = by_measure[i].json();
            let regs: serde_json::Map<String, serde_json::Value> = REGISTERS
                .iter()
                .enumerate()
                .map(|(r, reg)| {
                    let mut c = cells[i][r].json();
                    let (mv, bv) = &mut values[i][r];
                    let un = |x: Option<f64>| x.map(|x| if d.log { 10f64.powf(x) } else { x });
                    c["model_median"] = json!(un(median(mv)));
                    c["band_median"] = json!(un(median(bv)));
                    (reg.0.to_string(), c)
                })
                .collect();
            m["registers"] = regs.into();
            (d.name.to_string(), m)
        })
        .collect();
    let registers: serde_json::Map<String, serde_json::Value> =
        REGISTERS.iter().zip(&by_register).map(|(r, t)| (r.0.to_string(), t.json())).collect();
    let mut report = json!({
        "off": all.off, "mean": all.mean(), "count": all.count,
        "measure_version": measure::VERSION,
        "band": band.iter().map(|s| s.key.as_str()).collect::<Vec<_>>(),
        "release_band": release_band.iter().map(|s| s.key.as_str()).collect::<Vec<_>>(),
        "release_renders": released.len(),
        "measures": measures, "registers": registers,
    });
    if notes {
        report["notes"] = per_note.into();
    }
    std::fs::write(out, serde_json::to_string_pretty(&report)?)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_far_measure_counts_once_and_weighs_no_more_than_the_clip() {
        let mut t = Tally::default();
        for z in [0.5, -2.5, 30.0] {
            t.add(z);
        }
        assert_eq!((t.count, t.off), (3, 2));
        assert!((t.mean() - (0.5 + 2.5 + 3.0) / 3.0).abs() < 1e-12);
    }
}
