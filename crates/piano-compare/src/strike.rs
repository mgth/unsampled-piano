//! The strike point, key by key, in a pass of its own (`--strike`,
//! docs/technician.md, "The strike point"), before the retouch, which leaves
//! it alone.
//!
//! Two registers, two ways, as a technician works:
//!
//! - **Where the strike point shows as a comb** (the bass and the middle):
//!   the partials whose node falls on the strike point are missing, at the
//!   same ranks at every velocity. The comb is read on each recording, the
//!   same reading is checked on the model's own renders against the strike
//!   points the model is known to have, and only the octaves where it finds
//!   them again are used. There the model's hammers take the reference's
//!   line key by key (its departures from its own trend); `even` leaves them
//!   as hung. Nothing is fitted through renders: it is a reading.
//! - **The treble, from C6**, where the strike point changes the contact
//!   itself and the answer is neither linear nor the same at every velocity:
//!   trial places on every key at once (the keys do not hear each other's
//!   hammers), the balance of partials 2 and 3 against the fundamental at the
//!   attack judged as the retouch judges its measures (each key's departure
//!   from its trend), one place chosen per key along the keyboard with a
//!   penalty on the step from one key to the next, and a key keeps its place
//!   only if a render with every key placed bears it out
//!   ([`piano_technician::strike`], which the player's button runs too).

use crate::jobs::{low_priority, Cache};
use crate::measure::PARTIAL_FLOOR_DB;
use crate::retouch::{self, choose_layers, export, fragment, median, quantise, write_all, Outputs, Table, Target};
use crate::score;
use crate::sources::{note_name, Source, HIGH, LAYERS, LOW};
use piano_core::params::PianoModel;
use piano_core::Quality;
use piano_technician::strike::{idx, treble, with_strike, Aim, Bench, Line, Notes, FLOOR_DB, TREBLE_FROM};
use piano_technician::Progress;
use serde_json::json;
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Instant;

/// The comb is searched this far (mm) on either side of the law's strike
/// point: twice a technician's range.
const WINDOW_MM: f64 = 4.0;
const STEP_MM: f64 = 0.05;
/// Depth of the comb's notches (dB): a real notch is filled by the felt's
/// width, the unison's strings struck at slightly different places and the
/// noise of the reading.
const NOTCH_DB: f64 = 30.0;
/// A note's comb is read on this many partials at least.
const MIN_PARTIALS: usize = 10;
/// The comb is tried up to B5. Higher, few partials lie under the
/// analysis's 12 kHz and the strike point no longer acts as a comb.
const COMB_LAST: u8 = 83;
/// An octave's reading is trusted when, on the model's renders, its key
/// departures err by at most this (mm rms) from those the model has, and
/// by less than `TRUST_SHARE` of their own spread: a reading that gave
/// every key the same place would err by the spread itself, and an octave
/// whose hammers hang in line (no spread) proves nothing.
const TRUST_MM: f64 = 0.6;
const TRUST_SHARE: f64 = 0.75;
/// An octave is judged on this many keys at least.
const TRUST_KEYS: usize = 6;
/// A reference key's reading is kept when its layers, read apart, agree
/// within this (mm, standard deviation).
const AGREE_MM: f64 = 1.0;
/// Default weight of the step from one key to the next (`--strike-smooth`).
pub use piano_technician::strike::SMOOTH;

pub struct Options {
    /// Key of the reference set; `none` with `even`.
    pub reference: String,
    pub target: Target,
    /// Layers judged; empty: mf and ff where the reference has them.
    pub layers: Vec<u8>,
    pub smooth: f64,
    pub out: PathBuf,
    pub threads: usize,
}

/// Partial levels kept for the comb: (rank, dB), those above the reading's floor.
fn levels(p: &[Option<f32>]) -> Vec<(f64, f64)> {
    p.iter().enumerate().filter_map(|(i, v)| v.filter(|v| *v > PARTIAL_FLOOR_DB + 0.5).map(|v| ((i + 1) as f64, v as f64))).collect()
}

/// What the partials leave once the comb of a strike point at `beta` of the
/// length is taken out and a smooth envelope (a line in log rank) fitted
/// through the rest: the sum of the squares left.
fn misfit(pts: &[(f64, f64)], beta: f64) -> f64 {
    let floor = 10f64.powf(-NOTCH_DB / 20.0);
    let n = pts.len() as f64;
    let (mut sx, mut sy, mut sxx, mut sxy, mut syy) = (0.0, 0.0, 0.0, 0.0, 0.0);
    for &(k, y) in pts {
        let r = y - 20.0 * (k * std::f64::consts::PI * beta).sin().abs().max(floor).log10();
        let x = k.ln();
        sx += x;
        sy += r;
        sxx += x * x;
        sxy += x * r;
        syy += r * r;
    }
    let (vx, vy, cxy) = (sxx - sx * sx / n, syy - sy * sy / n, sxy - sx * sy / n);
    if vx > 1e-12 { vy - cxy * cxy / vx } else { vy }
}

/// The strike point whose comb fits these notes best, as mm from the law's
/// (`beta_law` of `length_mm`), and whether it lies at the search's edge
/// (then it is not a reading). None without a note of enough partials.
pub(crate) fn comb(notes: &[&[Option<f32>]], beta_law: f64, length_mm: f64) -> Option<(f64, bool)> {
    let sets: Vec<Vec<(f64, f64)>> = notes.iter().map(|p| levels(p)).filter(|v| v.len() >= MIN_PARTIALS).collect();
    if sets.is_empty() {
        return None;
    }
    let steps = (WINDOW_MM / STEP_MM).round() as i32;
    let mut best = (f64::INFINITY, 0);
    for j in -steps..=steps {
        let beta = beta_law + j as f64 * STEP_MM / length_mm;
        let c: f64 = sets.iter().map(|s| misfit(s, beta)).sum();
        if c < best.0 {
            best = (c, j);
        }
    }
    Some((best.1 as f64 * STEP_MM, best.1.abs() == steps))
}

/// The keys the comb moves, and where: each judged key by what its comb,
/// read on the model as played and on the reference, still misses, both
/// trends taken on the judged keys alone.
fn comb_moves(model_read: &BTreeMap<u8, f64>, ref_read: &BTreeMap<u8, f64>, joint: &[u8], x_in: &[f64; 88]) -> BTreeMap<u8, f64> {
    let (md, rd) = (departures(&only(model_read, joint)), departures(&only(ref_read, joint)));
    joint
        .iter()
        .filter_map(|&k| {
            let (lo, hi) = Table::Strike.bounds(k);
            // (A correction that rounds to nothing leaves the stored value
            // as it is, between grid points or not.)
            let miss = rd[&k] - md[&k];
            if quantise(miss) == 0.0 {
                return None;
            }
            let v = quantise(x_in[idx(k)] + miss).clamp(lo, hi);
            (v != x_in[idx(k)]).then_some((k, v))
        })
        .collect()
}

/// Per key read on both sides (its common layers, the model's reading,
/// the reference's), one side's readings at `keys`.
type Pairs = BTreeMap<u8, (Vec<u8>, f64, f64)>;
fn side(pairs: &Pairs, reference: bool, keys: &[u8]) -> BTreeMap<u8, f64> {
    keys.iter().filter_map(|k| pairs.get(k).map(|p| (*k, if reference { p.2 } else { p.1 }))).collect()
}

/// The octave of a key, as the comb's checks count them (A0–B1 as one).
fn octave(k: u8) -> u8 {
    (k / 12).max(2)
}

/// The keys judged that the departures the fit uses bear out: each key's
/// model reading (`read`, on its own layers) less its trend over the keys
/// judged, against the same of the model's known strike points (`truth`),
/// octave by octave. An octave that fails is dropped and the rest checked
/// again; the records of each octave checked.
fn as_fitted_check(read: &BTreeMap<u8, f64>, truth: &BTreeMap<u8, f64>, mut joint: Vec<u8>) -> (Vec<u8>, Vec<serde_json::Value>) {
    let mut out = Vec::new();
    loop {
        joint = with_neighbours(joint);
        let md = departures(&only(read, &joint));
        let td = departures(&only(truth, &joint));
        let mut failed = Vec::new();
        let mut checked = Vec::new();
        for o in joint.iter().map(|&k| octave(k)).collect::<std::collections::BTreeSet<_>>() {
            let ks: Vec<u8> = joint.iter().copied().filter(|&k| octave(k) == o).collect();
            let err: Vec<f64> = ks.iter().map(|k| md[k] - td[k]).collect();
            let spread: Vec<f64> = ks.iter().map(|k| td[k]).collect();
            let ok = err.len() >= TRUST_KEYS && rms(&err) <= TRUST_MM && rms(&err) < TRUST_SHARE * rms(&spread);
            eprintln!(
                "strike: comb {}–{} as fitted (each key on its layers): {} keys, error {:.2} mm rms against a spread of {:.2}: {}",
                note_name(ks[0]),
                note_name(*ks.last().unwrap()),
                err.len(),
                rms(&err),
                rms(&spread),
                if ok { "trusted" } else { "not used" }
            );
            checked.push(json!({ "from": note_name(ks[0]), "to": note_name(*ks.last().unwrap()), "keys": err.len(), "error_mm_rms": rms(&err), "model_spread_mm_rms": rms(&spread), "trusted": ok }));
            if !ok {
                failed.push(o);
            }
        }
        if failed.is_empty() {
            out.extend(checked);
            return (joint, out);
        }
        out.extend(checked.into_iter().filter(|c| c["trusted"] == false));
        joint.retain(|&k| !failed.contains(&octave(k)));
    }
}

/// `keys` without those that have no other of them within a trend's reach
/// (whose trend would be themselves), until each has one.
fn with_neighbours(mut keys: Vec<u8>) -> Vec<u8> {
    loop {
        let kept: Vec<u8> = keys.iter().copied().filter(|&k| keys.iter().any(|&j| j != k && j.abs_diff(k) as usize <= retouch::SPAN)).collect();
        if kept.len() == keys.len() {
            return kept;
        }
        keys = kept;
    }
}

/// The values of `v` at `keys` alone.
fn only(v: &BTreeMap<u8, f64>, keys: &[u8]) -> BTreeMap<u8, f64> {
    keys.iter().filter_map(|k| Some((*k, *v.get(k)?))).collect()
}

/// Each value's departure from the running median of its neighbours.
fn departures(v: &BTreeMap<u8, f64>) -> BTreeMap<u8, f64> {
    let t = retouch::trend(v);
    v.iter().map(|(k, x)| (*k, x - t[k])).collect()
}

fn rms(v: &[f64]) -> f64 {
    if v.is_empty() { f64::NAN } else { (v.iter().map(|x| x * x).sum::<f64>() / v.len() as f64).sqrt() }
}

pub fn run(
    mut sources: Vec<Source>,
    root: &Path,
    model: &PianoModel,
    quality: Quality,
    preset: Option<&Path>,
    cache_file: PathBuf,
    opts: &Options,
) -> Result<(), Box<dyn std::error::Error>> {
    let start = Instant::now();
    low_priority(true);
    let files = Outputs::new(&opts.out, preset, "--strike-out")?;
    let text = match preset {
        Some(p) => std::fs::read_to_string(p).map_err(|e| format!("{}: {e}", p.display()))?,
        None => piano_host::preset_toml(&PianoModel::default()),
    };
    let replay = |m: PianoModel| crate::model::with_listening(root, m);
    let read: PianoModel = toml::from_str(&text).map_err(|e| format!("the input preset: {e}"))?;
    if replay(read)? != *model {
        return Err(format!("the input preset read again is not the model loaded; it differs at {}", retouch::differences(&replay(read)?, model, 10).join(", ")).into());
    }
    let reference = if opts.target == Target::Even && opts.reference == "none" {
        None
    } else {
        let Some(pos) = sources.iter().position(|s| s.key == opts.reference) else {
            let keys: Vec<&str> = sources.iter().map(|s| s.key.as_str()).collect();
            return Err(format!("--strike: no note set {:?}; available: {}{}", opts.reference, keys.join(", "), if opts.target == Target::Even { ", none" } else { "" }).into());
        };
        let s = &mut sources[pos];
        s.scan();
        let cache = Mutex::new(Cache::open(cache_file));
        let r = score::recordings(s, &cache, opts.threads)?;
        cache.lock().unwrap().save();
        Some(r)
    };
    let (layers, recorded, shared) = choose_layers(reference.as_ref(), &opts.layers, "strike")?;
    let lname = |l: u8| LAYERS.iter().find(|x| x.0 == l).map_or("?", |x| x.1);
    let lnames: Vec<&str> = layers.iter().map(|&l| lname(l)).collect();
    let line = Line::of(model, quality);
    let x_in: [f64; 88] = std::array::from_fn(|i| model.technician.strike.at(LOW + i as u8));
    let mut x = x_in;
    // Rendered as the player's button renders it (the bench's listening,
    // touch and flat desk whatever the preset says).
    let heard = piano_technician::render::bench_model(model)?;
    let progress = Progress::default();
    let mut bench = Bench { quality, layers: layers.clone(), threads: opts.threads, progress: &progress, renders: 0, log: true };
    let recorded: Notes = recorded.iter().map(|(k, a)| (*k, a.partials.clone())).collect();
    eprintln!("strike: {} ({}), layers {}", opts.reference, opts.target.name(), lnames.join(", "));
    let all: Vec<u8> = (LOW..=HIGH).collect();
    let base = bench.render(&heard, &all, "the model as it is, every key")?;
    let notes_of = |r: &Notes, k: u8| -> Vec<Vec<Option<f32>>> { layers.iter().filter(|&&l| !shared.contains(&(k, l))).filter_map(|&l| r.get(&(k, l)).cloned()).collect() };
    let read = |r: &Notes, k: u8| -> Option<(f64, bool)> {
        let n = notes_of(r, k);
        let refs: Vec<&[Option<f32>]> = n.iter().map(|v| v.as_slice()).collect();
        comb(&refs, line.beta_law[idx(k)], line.length_mm[idx(k)])
    };
    // A key's layers that read apart (enough partials), and its reading on
    // given layers alone: the model and the reference are compared on the
    // same (key, layer) pairs.
    let readable = |r: &Notes, k: u8| -> Vec<u8> {
        layers
            .iter()
            .copied()
            .filter(|&l| !shared.contains(&(k, l)))
            .filter(|&l| r.get(&(k, l)).is_some_and(|p| comb(&[p.as_slice()], line.beta_law[idx(k)], line.length_mm[idx(k)]).is_some()))
            .collect()
    };
    // (Every layer asked for read, or none: a layer that falls short of
    // enough partials is not silently left out of the pooled reading.)
    let read_on = |r: &Notes, k: u8, ls: &[u8]| -> Option<f64> {
        let refs: Vec<&[Option<f32>]> = ls.iter().filter_map(|l| r.get(&(k, *l)).map(|p| p.as_slice())).collect();
        if refs.len() < ls.len() || refs.iter().any(|p| levels(p).len() < MIN_PARTIALS) {
            return None;
        }
        comb(&refs, line.beta_law[idx(k)], line.length_mm[idx(k)]).filter(|c| !c.1).map(|c| c.0)
    };

    // The comb: read on the model where its strike points are known.
    let comb_keys: Vec<u8> = (LOW..=COMB_LAST).collect();
    // (A reading with no other within its trend's reach would be its own
    // trend, a departure of zero proving nothing: left out of every check.)
    let model_read: BTreeMap<u8, f64> = comb_keys.iter().filter_map(|&k| read(&base, k).filter(|r| !r.1).map(|r| (k, r.0))).collect();
    let model_read = only(&model_read, &with_neighbours(model_read.keys().copied().collect()));
    let model_dep = departures(&model_read);
    let true_dep = departures(&model_read.keys().map(|&k| (k, line.played_mm[idx(k)])).collect());
    let mut octaves = Vec::new();
    for o in octave(LOW)..=octave(COMB_LAST) {
        let ks: Vec<u8> = comb_keys.iter().copied().filter(|&k| octave(k) == o).collect();
        let err: Vec<f64> = ks.iter().filter_map(|k| Some(model_dep.get(k)? - true_dep.get(k)?)).collect();
        let spread: Vec<f64> = ks.iter().filter_map(|k| true_dep.get(k).copied()).collect();
        let ok = err.len() >= TRUST_KEYS && rms(&err) <= TRUST_MM && rms(&err) < TRUST_SHARE * rms(&spread);
        let (lo, hi) = (*ks.first().unwrap(), *ks.last().unwrap());
        eprintln!("strike: comb {}–{}, every layer: {} keys read, error {:.2} mm rms against a spread of {:.2}: {}", note_name(lo), note_name(hi), err.len(), rms(&err), rms(&spread), if ok { "passes" } else { "fails" });
        octaves.push(json!({ "from": note_name(lo), "to": note_name(hi), "keys_read": err.len(), "error_mm_rms": rms(&err), "model_spread_mm_rms": rms(&spread), "trusted": ok }));
    }

    // The reference's line, where the comb is trusted.
    let mut ref_keys = Vec::new();
    let mut ref_read: BTreeMap<u8, f64> = BTreeMap::new();
    let mut set_comb: BTreeMap<u8, f64> = BTreeMap::new();
    let mut joint: Vec<u8> = Vec::new();
    // Per key read on both sides: its common layers, the model's reading
    // and the reference's on them.
    let mut pairs: Pairs = BTreeMap::new();
    let mut combinations = Vec::new();
    let mut as_fitted: Vec<serde_json::Value> = Vec::new();
    let mut register = Vec::new();
    if reference.is_some() {
        for &k in &comb_keys {
            let Some((mm, edge)) = read(&recorded, k) else { continue };
            // Each layer read apart: the ones the pooled reading used (those
            // with enough partials), none of them at the search's edge.
            let apart: Vec<(f64, bool)> = notes_of(&recorded, k).iter().filter_map(|n| comb(&[n.as_slice()], line.beta_law[idx(k)], line.length_mm[idx(k)])).collect();
            let any_edge = apart.iter().any(|r| r.1);
            let apart: Vec<f64> = apart.iter().map(|r| r.0).collect();
            let sd = if apart.len() >= 2 {
                let m = apart.iter().sum::<f64>() / apart.len() as f64;
                (apart.iter().map(|v| (v - m).powi(2)).sum::<f64>() / (apart.len() - 1) as f64).sqrt()
            } else {
                0.0
            };
            let kept = !edge && !any_edge && sd <= AGREE_MM;
            ref_keys.push(json!({ "key": note_name(k), "midi": k, "read_mm": mm, "at_edge": edge, "a_layer_at_edge": any_edge, "layers_sd_mm": sd, "kept": kept }));
            if kept {
                ref_read.insert(k, mm);
            }
        }
        // Each reference key kept, read again with the model on the layers
        // both have: neither side's reading pools a layer the other lacks.
        for &k in ref_read.keys() {
            let ls: Vec<u8> = readable(&recorded, k).into_iter().filter(|l| readable(&base, k).contains(l)).collect();
            if ls.is_empty() {
                continue;
            }
            if let (Some(m), Some(r)) = (read_on(&base, k, &ls), read_on(&recorded, k, &ls)) {
                pairs.insert(k, (ls, m, r));
            }
        }
        for o in octave(LOW)..=octave(COMB_LAST) {
            let both: Vec<u8> = pairs.keys().copied().filter(|&k| octave(k) == o).collect();
            let v: Vec<f64> = side(&pairs, true, &both).into_values().collect();
            let m: Vec<f64> = side(&pairs, false, &both).into_values().collect();
            let ks: Vec<u8> = comb_keys.iter().copied().filter(|&k| octave(k) == o).collect();
            register.push(json!({ "from": note_name(ks[0]), "to": note_name(*ks.last().unwrap()), "reference_median_mm": median(v.clone()), "model_median_mm": median(m), "keys": v.len() }));
        }
        // The comb is trusted per octave on the layers each key is read on:
        // the model's renders read on those same layers must find its known
        // strike points (a pooled reading may pass where one layer alone
        // does not).
        let mut on_layers: BTreeMap<Vec<u8>, BTreeMap<u8, f64>> = BTreeMap::new();
        let mut trusted_on: BTreeMap<(u8, Vec<u8>), bool> = BTreeMap::new();
        for (ls, o) in pairs.iter().map(|(k, p)| (p.0.clone(), octave(*k))).collect::<std::collections::BTreeSet<_>>() {
            let mr = on_layers.entry(ls.clone()).or_insert_with(|| {
                let mr: BTreeMap<u8, f64> = comb_keys.iter().filter_map(|&k| Some((k, read_on(&base, k, &ls)?))).collect();
                only(&mr, &with_neighbours(mr.keys().copied().collect()))
            });
            let md = departures(mr);
            let td = departures(&mr.keys().map(|&k| (k, line.played_mm[idx(k)])).collect());
            let ks: Vec<u8> = md.keys().copied().filter(|&k| octave(k) == o).collect();
            let err: Vec<f64> = ks.iter().map(|k| md[k] - td[k]).collect();
            let spread: Vec<f64> = ks.iter().map(|k| td[k]).collect();
            let ok = err.len() >= TRUST_KEYS && rms(&err) <= TRUST_MM && rms(&err) < TRUST_SHARE * rms(&spread);
            let names: Vec<&str> = ls.iter().map(|&l| lname(l)).collect();
            let ks_all: Vec<u8> = comb_keys.iter().copied().filter(|&k| octave(k) == o).collect();
            let (lo, hi) = (ks_all[0], *ks_all.last().unwrap());
            eprintln!(
                "strike: comb {}–{} on {}: {} keys read, error {:.2} mm rms against a spread of {:.2}: {}",
                note_name(lo),
                note_name(hi),
                names.join("+"),
                err.len(),
                rms(&err),
                rms(&spread),
                if ok { "passes" } else { "fails" }
            );
            combinations.push(json!({ "from": note_name(lo), "to": note_name(hi), "layers": names, "keys_read": err.len(), "error_mm_rms": rms(&err), "model_spread_mm_rms": rms(&spread), "trusted": ok }));
            trusted_on.insert((o, ls), ok);
        }
        // The keys judged: read on both sides on layers trusted in their
        // octave, each with another such key within its trend's reach (a key
        // alone would be its own trend). Both trends are taken on these keys
        // alone, so that a key missing on one side moves neither's.
        joint = pairs.iter().filter(|(k, p)| trusted_on.get(&(octave(**k), p.0.clone())) == Some(&true)).map(|(k, _)| *k).collect();
        // Then the departures the fit will use, each key on its own layers and
        // its trend over the keys judged, checked against the model's known
        // strike points octave by octave: layer choices that differ along a
        // trend may bring back a bias each combination cancels on its own.
        // An octave that fails is dropped, and the rest checked again.
        let truth: BTreeMap<u8, f64> = pairs.keys().map(|&k| (k, line.played_mm[idx(k)])).collect();
        (joint, as_fitted) = as_fitted_check(&side(&pairs, false, &pairs.keys().copied().collect::<Vec<_>>()), &truth, joint);
        if opts.target == Target::Match {
            // Each judged key moved by what its comb, read the same way on
            // the model as it plays (its table included) and on the
            // reference, still misses: a key already matched stays.
            set_comb = comb_moves(&side(&pairs, false, &joint), &side(&pairs, true, &joint), &joint, &x_in);
            for (&k, &v) in &set_comb {
                x[idx(k)] = v;
            }
        }
    }
    // The comb read again on the model with the keys set: does it now follow?
    let mut closure = serde_json::Value::Null;
    if !set_comb.is_empty() {
        let after = bench.render(&with_strike(&heard, &x), &comb_keys, "the comb's keys set")?;
        // Read on the same layers as before and as the reference: a key set
        // that no longer reads on them all cannot be judged, and the comb is
        // not kept.
        let after_read: BTreeMap<u8, f64> = joint.iter().filter_map(|&k| Some((k, read_on(&after, k, &pairs[&k].0)?))).collect();
        let lost: Vec<u8> = set_comb.keys().copied().filter(|k| !after_read.contains_key(k)).collect();
        // On every judged key still read after (the keys set and their
        // neighbours, whose trends they move), each trend on those keys.
        let common: Vec<u8> = joint.iter().copied().filter(|k| after_read.contains_key(k)).collect();
        let refd = departures(&side(&pairs, true, &common));
        let gap = |r: &BTreeMap<u8, f64>| {
            let d = departures(&only(r, &common));
            rms(&common.iter().map(|k| d[k] - refd[k]).collect::<Vec<_>>())
        };
        let (b, a) = (gap(&side(&pairs, false, &common)), gap(&after_read));
        // A comb that follows the reference less than before is not kept.
        let reverted = common.is_empty() || !lost.is_empty() || a.partial_cmp(&b) != Some(std::cmp::Ordering::Less);
        let lost_names: Vec<String> = lost.iter().map(|&k| note_name(k)).collect();
        eprintln!(
            "strike: the model's comb against the reference's line, {} keys: {b:.2} -> {a:.2} mm rms{}{}",
            common.len(),
            if lost.is_empty() { String::new() } else { format!(", {} no longer read on their layers", lost_names.join(", ")) },
            if reverted { ": not kept, the keys back as they came" } else { "" }
        );
        closure = json!({ "keys": set_comb.len(), "keys_compared": common.len(), "keys_unread": lost_names, "before_mm_rms": b, "after_mm_rms": a, "reverted": reverted });
        if reverted {
            for k in set_comb.keys() {
                x[idx(*k)] = x_in[idx(*k)];
            }
        }
    }
    let comb_evidence = !joint.is_empty();
    if closure["reverted"] == true {
        set_comb.clear();
    }

    // The treble: trial places on every key, chosen along the keyboard.
    let aim = match opts.target {
        Target::Even => Aim::Even,
        Target::Match => Aim::Match(&recorded),
    };
    let placed = treble(&mut bench, &heard, &base, aim, &shared, x, opts.smooth)?;
    x = placed.x;
    let (before_t, after_t, moved) = (placed.cost_before, placed.cost_after, placed.moved);
    let treble_json: Vec<serde_json::Value> = placed
        .keys
        .iter()
        .map(|p| {
            let tried: Vec<serde_json::Value> = p.trials.iter().map(|(g, c)| json!({ "mm": g, "cost": c })).collect();
            json!({ "key": note_name(p.midi), "midi": p.midi, "mm": p.mm, "cost_before": p.cost_before, "cost_after": p.cost_after, "trials": tried })
        })
        .collect();
    for &(k, beta) in &placed.law_outside {
        eprintln!("strike: the law puts {}'s hammer at 1/{:.1} of its string, outside a real grand's range: the law's business (strike_ratio, strike_ratio_top), not this pass's", note_name(k), 1.0 / beta);
    }
    if !placed.keys.is_empty() {
        eprintln!("strike: treble, {} keys judged, {moved} moved; cost {before_t:.0} -> {after_t:.0}", placed.keys.len());
    }
    let tk = &placed.keys;

    if opts.target == Target::Match && !comb_evidence && tk.is_empty() {
        return Err(format!(
            "--strike {}: no key gives usable evidence (no comb read on both sides on layers trusted in its octave with a neighbour, no balance of partials 2 and 3 in the treble with a neighbour); nothing written",
            opts.reference
        )
        .into());
    }

    // The files.
    let fitted = with_strike(model, &x);
    let comment = format!(
        "Strike points set by unsampled-piano-compare --strike {} --strike-target {} (layers {}, smoothness {}): the comb's\n\
         reading where it is trusted, trial places judged on the partials' balance in the treble. Fitted on measures,\n\
         not measured on a piano: judge them by ear (docs/technician.md, \"The strike point\").",
        opts.reference,
        opts.target.name(),
        lnames.join(", "),
        opts.smooth,
    );
    let section = fragment(&fitted.technician, &comment);
    let back: PianoModel = toml::from_str(&section).map_err(|e| format!("{} does not load back: {e}", retouch::FRAGMENT))?;
    if back.technician != fitted.technician {
        return Err(format!("{} does not read back as the tables found", retouch::FRAGMENT).into());
    }
    let full = export(&text, &section, replay, &fitted)?;
    let values: Vec<serde_json::Value> = (LOW..=HIGH).filter(|&k| x[idx(k)] != 0.0).map(|k| json!([k, x[idx(k)]])).collect();
    let report = json!({
        "reference": opts.reference, "target": opts.target.name(), "layers": lnames, "smoothness": opts.smooth,
        "comb": { "octaves": octaves, "layer_combinations": combinations, "as_fitted": as_fitted, "reference_keys": ref_keys, "register": register, "keys_judged": joint.len(), "keys_set": set_comb.len(), "closure": closure,
                  "note": "mm from the model's law, on the model's string lengths" },
        "treble": { "keys_judged": tk.len(), "keys_moved": moved, "cost_before": before_t, "cost_after": after_t, "keys": treble_json },
        "strike_mm": values, "renders": bench.renders, "seconds": start.elapsed().as_secs_f64(),
    });

    let mut md = String::new();
    let _ = writeln!(md, "# Strike points: {} ({})\n", opts.reference, opts.target.name());
    let _ = writeln!(md, "Layers {}. Values in mm from the model's law, + further from the agraffe. Fitted on measures, not measured: listen before keeping them.\n", lnames.join(" and "));
    let _ = writeln!(md, "## The comb, where it shows\n\nRead on the model's own renders against the strike points it has (key departures from their trend), every layer together:\n\n| keys | keys read | error (mm rms) | the model's spread (mm rms) | passes |\n|---|---|---|---|---|");
    for o in &octaves {
        let _ = writeln!(
            md,
            "| {}–{} | {} | {:.2} | {:.2} | {} |",
            o["from"].as_str().unwrap_or("?"),
            o["to"].as_str().unwrap_or("?"),
            o["keys_read"],
            o["error_mm_rms"].as_f64().unwrap_or(f64::NAN),
            o["model_spread_mm_rms"].as_f64().unwrap_or(f64::NAN),
            if o["trusted"] == true { "yes" } else { "no" }
        );
    }
    if !combinations.is_empty() {
        let _ = writeln!(md, "\nThe same check on the layers each key is read on with the reference (a key goes on only where its octave passes on its layers; what is used is decided below):\n\n| keys | layers | keys read | error (mm rms) | the model's spread (mm rms) | passes |\n|---|---|---|---|---|---|");
        for c in &combinations {
            let names: Vec<&str> = c["layers"].as_array().map(|v| v.iter().filter_map(|x| x.as_str()).collect()).unwrap_or_default();
            let _ = writeln!(
                md,
                "| {}–{} | {} | {} | {:.2} | {:.2} | {} |",
                c["from"].as_str().unwrap_or("?"),
                c["to"].as_str().unwrap_or("?"),
                names.join("+"),
                c["keys_read"],
                c["error_mm_rms"].as_f64().unwrap_or(f64::NAN),
                c["model_spread_mm_rms"].as_f64().unwrap_or(f64::NAN),
                if c["trusted"] == true { "yes" } else { "no" }
            );
        }
    }
    if !as_fitted.is_empty() {
        let _ = writeln!(md, "\nAnd the departures the fit uses (each key on its own layers, its trend over the keys judged), against the model's known strike points; an octave that fails is dropped:\n\n| keys | keys | error (mm rms) | the model's spread (mm rms) | used |\n|---|---|---|---|---|");
        for c in &as_fitted {
            let _ = writeln!(
                md,
                "| {}–{} | {} | {:.2} | {:.2} | {} |",
                c["from"].as_str().unwrap_or("?"),
                c["to"].as_str().unwrap_or("?"),
                c["keys"],
                c["error_mm_rms"].as_f64().unwrap_or(f64::NAN),
                c["model_spread_mm_rms"].as_f64().unwrap_or(f64::NAN),
                if c["trusted"] == true { "yes" } else { "no" }
            );
        }
    }
    if !register.is_empty() {
        let _ = writeln!(md, "\nThe reference's line against the model's law, read the same way (median per octave, mm; the reference's strings are not the model's, so the millimetres are read on the model's lengths). An offset common to a register is the law's business (`strike_ratio`), not a key's:\n\n| keys | reference | model | keys read |\n|---|---|---|---|");
        for r in &register {
            let f = |v: &serde_json::Value| v.as_f64().map_or("–".to_string(), |x| format!("{x:+.2}"));
            let _ = writeln!(md, "| {}–{} | {} | {} | {} |", r["from"].as_str().unwrap_or("?"), r["to"].as_str().unwrap_or("?"), f(&r["reference_median_mm"]), f(&r["model_median_mm"]), r["keys"]);
        }
    }
    let _ = writeln!(md, "\n{} keys judged on the comb, {} set from it.", joint.len(), set_comb.len());
    if !closure.is_null() {
        let (b, a) = (closure["before_mm_rms"].as_f64(), closure["after_mm_rms"].as_f64());
        let n = &closure["keys"];
        let unread = closure["keys_unread"].as_array().map_or(0, |v| v.len());
        let _ = match (closure["reverted"] == true, b, a) {
            (true, _, _) if unread > 0 => writeln!(
                md,
                "The {n} keys it would have set could not all be read again on the model on the layers they were judged on ({}), so nothing shows they follow the reference: not kept, the preset keeps those keys as they came.",
                closure["keys_unread"].as_array().unwrap().iter().filter_map(|v| v.as_str()).collect::<Vec<_>>().join(", ")
            ),
            (false, Some(b), Some(a)) => writeln!(md, "Read again on the model with them, its comb against the reference's line: {b:.2} → {a:.2} mm rms."),
            (true, Some(b), Some(a)) if a > b => writeln!(
                md,
                "The {n} keys it would have set, read again on the model, took its comb further from the reference's line ({b:.2} → {a:.2} mm rms): not kept, the preset keeps those keys as they came ({b:.2} mm rms)."
            ),
            (true, Some(b), Some(a)) => writeln!(
                md,
                "The {n} keys it would have set, read again on the model, brought its comb no closer to the reference's line ({b:.2} → {a:.2} mm rms): not kept, the preset keeps those keys as they came ({b:.2} mm rms)."
            ),
            _ => writeln!(
                md,
                "The {n} keys it would have set could not be read again on the model on any judged key, so nothing shows they follow the reference: not kept, the preset keeps those keys as they came."
            ),
        };
    }
    let _ = writeln!(md, "\n## The treble, from {}\n\n{} keys judged on partials 2 and 3 against the first at the attack, {moved} moved; cost {before_t:.0} → {after_t:.0} (floors of {FLOOR_DB} dB, squared).\n", note_name(TREBLE_FROM), tk.len());
    if !treble_json.is_empty() {
        let _ = writeln!(md, "| key | mm | cost before | after |\n|---|---|---|---|");
        for j in &treble_json {
            let _ = writeln!(md, "| {} | {:+.2} | {:.1} | {:.1} |", j["key"].as_str().unwrap_or("?"), j["mm"].as_f64().unwrap_or(0.0), j["cost_before"].as_f64().unwrap_or(0.0), j["cost_after"].as_f64().unwrap_or(0.0));
        }
    }
    let _ = writeln!(md, "\nThe measures cannot judge levels (the recordings were normalised): in the treble a technician places a hammer for the fullest sound, which only the ear tells here.\n\nFiles: `{}` (the `[technician]` section), `{}` (the input preset with it), `report.json`.", retouch::FRAGMENT, retouch::RETOUCHED);
    write_all(&[
        (&files.fragment, section.as_bytes()),
        (&files.preset, full.as_bytes()),
        (&files.report_json, serde_json::to_string_pretty(&report)?.as_bytes()),
        (&files.report_md, md.as_bytes()),
    ])?;
    eprintln!("strike: written to {} ({} renders, {:.0} s)", opts.out.display(), bench.renders, start.elapsed().as_secs_f64());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Partial levels of a note struck at `beta`: a smooth fall, the comb,
    /// and a fixed ripple of ±1.4 dB standing for the board.
    fn note(beta: f64) -> Vec<Option<f32>> {
        (1..=32)
            .map(|k| {
                let k = k as f64;
                let comb = 20.0 * (k * std::f64::consts::PI * beta).sin().abs().max(10f64.powf(-NOTCH_DB / 20.0)).log10();
                let ripple = 0.7 * ((k * 1.7).sin() + (k * 0.6).cos());
                Some((-1.5 * k + comb + ripple) as f32)
            })
            .collect()
    }

    #[test]
    fn the_comb_finds_a_known_strike_point() {
        let (law, length) = (0.1215, 600.0);
        for mm in [-1.5, -0.4, 0.0, 0.7, 2.0] {
            let n = note(law + mm / length);
            let (got, edge) = comb(&[n.as_slice()], law, length).unwrap();
            assert!(!edge && (got - mm).abs() <= 0.25, "{mm} mm read as {got}");
        }
    }

    #[test]
    fn a_strike_point_beyond_the_window_reads_at_its_edge() {
        let n = note(0.1215 + 6.0 / 600.0);
        assert!(comb(&[n.as_slice()], 0.1215, 600.0).unwrap().1);
    }

    #[test]
    fn too_few_partials_read_nothing() {
        let n: Vec<Option<f32>> = note(0.12).into_iter().take(MIN_PARTIALS - 1).collect();
        assert!(comb(&[n.as_slice()], 0.12, 1000.0).is_none());
    }

    /// A preset already matched stays as it is, though the reference reads
    /// only every other key: both trends are taken on the keys read on both.
    #[test]
    fn a_matched_comb_stays_with_keys_missing() {
        let keys: Vec<u8> = (48..60).collect();
        let x_in: [f64; 88] = std::array::from_fn(|i| if (LOW as usize + i).is_multiple_of(2) { 1.0 } else { -1.0 });
        // The model's line as played, its table in it; the reference's the same.
        let model_read: BTreeMap<u8, f64> = keys.iter().map(|&k| (k, 0.3 * (k as f64 - 54.0) + x_in[idx(k)])).collect();
        let ref_read: BTreeMap<u8, f64> = model_read.iter().filter(|(k, _)| *k % 4 < 2).map(|(k, v)| (*k, *v)).collect();
        let joint: Vec<u8> = ref_read.keys().copied().collect();
        assert!(comb_moves(&model_read, &ref_read, &joint, &x_in).is_empty());
        // A key that does miss moves by what it misses (its neighbours'
        // trends move with it: the closure judges them all).
        let mut off = ref_read.clone();
        let k = joint[3];
        *off.get_mut(&k).unwrap() += 0.6;
        let moved = comb_moves(&model_read, &off, &joint, &x_in);
        assert!((moved[&k] - x_in[idx(k)] - 0.6).abs() < 1e-3, "{moved:?}");
    }

    /// A key judged needs another within its trend's reach; dropping a lone
    /// key may leave another alone in turn.
    #[test]
    fn a_key_alone_is_not_judged() {
        assert_eq!(with_neighbours(vec![84, 96]), Vec::<u8>::new());
        assert_eq!(with_neighbours(vec![48, 52, 60, 70, 74]), vec![48, 52, 70, 74]);
        assert_eq!(with_neighbours(vec![50]), Vec::<u8>::new());
    }

    /// Layer choices that differ along a trend bring back a bias each
    /// combination cancels on its own: the departures the fit uses are
    /// checked as they are, and an octave they fail is not judged.
    #[test]
    fn the_comb_is_checked_as_fitted() {
        let keys: Vec<u8> = (48..60).collect();
        // Hammers hung ±1 mm about their line; read exactly, all is trusted.
        let truth: BTreeMap<u8, f64> = keys.iter().map(|&k| (k, if k % 2 == 0 { 1.0 } else { -1.0 })).collect();
        let (kept, rec) = as_fitted_check(&truth, &truth, keys.clone());
        assert_eq!(kept, keys);
        assert!(rec.iter().all(|r| r["trusted"] == true));
        // Every other key read on mf+ff, the rest on mf alone: a bias of
        // 1.5 mm on the pooled ones that each combination alone cancels.
        let read: BTreeMap<u8, f64> = truth.iter().map(|(&k, &v)| (k, v + if k % 2 == 0 { 1.5 } else { 0.0 })).collect();
        let (kept, rec) = as_fitted_check(&read, &truth, keys);
        assert!(kept.is_empty(), "{kept:?}");
        assert!(rec.iter().any(|r| r["trusted"] == false));
    }

    /// A key whose comb already matches keeps its stored value, between
    /// grid points or not.
    #[test]
    fn a_matched_key_keeps_its_value_off_the_grid() {
        let keys: Vec<u8> = (48..60).collect();
        let mut x_in = [0.0; 88];
        x_in[idx(59)] = 0.1;
        let read: BTreeMap<u8, f64> = keys.iter().map(|&k| (k, 0.3 * (k as f64 - 54.0) + x_in[idx(k)])).collect();
        assert!(comb_moves(&read, &read, &keys, &x_in).is_empty());
    }

    /// A layer asked twice counts once, with a reference or without.
    #[test]
    fn a_layer_asked_twice_counts_once() {
        assert_eq!(choose_layers(None, &[8, 8, 13], "strike").unwrap().0, vec![8, 13]);
        assert_eq!(choose_layers(None, &[13, 8, 13], "strike").unwrap().0, vec![8, 13]);
    }
}
