//! The strike point in the treble, from C6 (docs/technician.md, "The strike
//! point"), where it changes the contact itself and the answer is neither
//! linear nor the same at every velocity: trial places on every key at once
//! (the keys do not hear each other's hammers), the balance of partials 2
//! and 3 against the fundamental at the attack judged by each key's
//! departure from its trend, one place chosen per key along the keyboard
//! with a price on the step from one key to the next, and a key keeps its
//! place only if a render with every key placed bears it out.
//!
//! The compare tool's `--strike` runs it after reading the comb lower down
//! (`even` or matched to a recorded piano); the player's button runs
//! [`even_treble`].

use crate::jobs::{render_partials, Cancelled, Progress};
use crate::keyboard::{chain_choice, trend, SPAN};
use crate::partials::{balance, Partials};
use crate::render::{bench_model, HIGH, LOW, QUALITY};
use piano_core::params::{KeyTable, PianoModel};
use piano_core::Quality;
use std::collections::{BTreeMap, HashSet};
use std::sync::atomic::Ordering;
use std::time::Instant;

/// The treble, where hammers are placed by ear one by one.
pub const TREBLE_FROM: u8 = 84;
/// Trial places (mm from the law), the law itself among them; the key's
/// own value is tried too.
pub const GRID: [f64; 9] = [-2.0, -1.5, -1.0, -0.5, 0.0, 0.5, 1.0, 1.5, 2.0];
/// The last octave, where a hammer is moved by a millimetre or so: from
/// C7, its trials stay within this (mm). ±2 mm at C8 would be 1/24 to
/// 1/10 of the string.
pub const TOP_FROM: u8 = 96;
pub const TOP_MM: f64 = 1.0;
/// No trial puts a hammer nearer the agraffe than this share of the
/// length: a real grand's nearest, its C8 hammer, strikes at 1/12 to 1/17
/// (Conklin, docs/steinway_d_gaps.md). At C8 the trials keep within both.
pub const NEAREST: f64 = 1.0 / 17.0;
pub const FARTHEST_C8: f64 = 1.0 / 12.0;
/// A balance residual is counted in floors of this (dB), at most `CLIP`.
pub const FLOOR_DB: f64 = 3.0;
const CLIP: f64 = 4.0;
/// A trial pays this per mm, and must gain this beyond: against a place
/// that buys nothing.
const COST_PER_MM: f64 = 0.1;
const GAIN: f64 = 0.3;
/// A key keeps its place only if its cost falls by more than this.
const KEEP: f64 = 0.05;
/// Default weight of the step from one key to the next, in the cost's
/// units per (step / 2 mm)²: hammers are placed one by one, less tied to
/// their neighbours than a voicing.
pub const SMOOTH: f64 = 0.5;
/// The layers judged when no recording says otherwise: mf and ff.
pub const LAYERS_JUDGED: [u8; 2] = [8, 13];

/// Partials per (key, layer).
pub type Notes = BTreeMap<(u8, u8), Partials>;

pub fn idx(midi: u8) -> usize {
    (midi - LOW) as usize
}

/// The strike table's bounds (mm), those of the interface's slider.
pub fn bounds() -> (f64, f64) {
    let t = piano_params::KEY_TABLES.iter().find(|t| t.name == "strike").expect("the strike table");
    (t.min, t.max)
}

/// The model's strike points: of the law alone, as hung (the law with its
/// spread) and as played (with the technician's table), per key.
pub struct Line {
    pub length_mm: [f64; 88],
    pub beta_law: [f64; 88],
    pub hung_mm: [f64; 88],
    pub played_mm: [f64; 88],
    /// The model as hung (its table flat), to place one hammer as played.
    hung: PianoModel,
}

impl Line {
    pub fn of(model: &PianoModel, quality: Quality) -> Self {
        let played = quality.apply(model).with_macros();
        let mut hung = played;
        hung.technician.strike = KeyTable::FLAT;
        let mut law = hung;
        law.strike_ratio_spread = 0.0;
        let mut l = Line { length_mm: [0.0; 88], beta_law: [0.0; 88], hung_mm: [0.0; 88], played_mm: [0.0; 88], hung };
        for k in LOW..=HIGH {
            let i = idx(k);
            let (p, h, w) = (played.note(k), hung.note(k), law.note(k));
            l.length_mm[i] = w.length * 1e3;
            l.beta_law[i] = w.strike_pos;
            l.hung_mm[i] = (h.strike_pos - w.strike_pos) * l.length_mm[i];
            l.played_mm[i] = (p.strike_pos - w.strike_pos) * l.length_mm[i];
        }
        l
    }

    /// Key `k`'s strike point (share of its length) as played with its
    /// hammer `mm` from the law: the felt's clearance of the capo included.
    pub fn beta(&self, k: u8, mm: f64) -> f64 {
        let mut m = self.hung;
        m.technician.strike.set(k, mm);
        m.note(k).strike_pos
    }
}

/// Whether a place `mm` is one a technician could give key `k`: within the
/// table's bounds (±1 mm from C7), and where the hammer then strikes as
/// played (the felt's clearance of the capo included) never nearer the
/// agraffe than 1/17, nor at C8 further than 1/12. The law itself (0) is
/// judged the same way: a law outside them is reported, not followed.
pub fn allowed(line: &Line, k: u8, mm: f64) -> bool {
    let (lo, hi) = bounds();
    if mm < lo - 1e-9 || mm > hi + 1e-9 || (k >= TOP_FROM && mm.abs() > TOP_MM + 1e-9) {
        return false;
    }
    let beta = line.beta(k, mm);
    beta >= NEAREST - 1e-9 && (k < HIGH || beta <= FARTHEST_C8 + 1e-9)
}

pub fn with_strike(model: &PianoModel, x: &[f64; 88]) -> PianoModel {
    let mut m = *model;
    for k in LOW..=HIGH {
        m.technician.strike.set(k, x[idx(k)]);
    }
    m
}

/// Renders for a pass: its quality, layers and threads, a count of its
/// renders, and (`log`) a line on stderr for each.
pub struct Bench<'a> {
    pub quality: Quality,
    pub layers: Vec<u8>,
    pub threads: usize,
    pub progress: &'a Progress,
    pub renders: usize,
    pub log: bool,
}

impl Bench<'_> {
    pub fn render(&mut self, model: &PianoModel, keys: &[u8], what: &str) -> Result<Notes, Cancelled> {
        let t = Instant::now();
        let r = render_partials(model, self.quality, keys, &self.layers, self.threads, self.progress, what)?;
        self.renders += 1;
        if self.log {
            eprintln!("  render {}: {what}, {} notes in {:.0} s", self.renders, r.len(), t.elapsed().as_secs_f64());
        }
        Ok(r)
    }
}

/// What the treble's balance is judged against: the model's own trend
/// (`Even`), or a recorded piano's departures from its trend (`Match`).
pub enum Aim<'a> {
    Even,
    Match(&'a Notes),
}

/// One balance residual of the treble: a key, a layer, partial 2 or 3.
struct Row {
    layer: u8,
    which: usize,
    model_trend: f64,
    offset: f64,
}

/// The treble's cost at each key, in floors squared.
struct Treble {
    rows: BTreeMap<u8, Vec<Row>>,
}

impl Treble {
    fn new(aim: &Aim, model: &Notes, layers: &[u8], shared: &HashSet<(u8, u8)>) -> Self {
        let series = |r: &Notes, l: u8, w: usize| -> BTreeMap<u8, f64> { r.iter().filter(|((_, layer), _)| *layer == l).filter_map(|(&(k, _), p)| Some((k, balance(p)[w]?))).collect() };
        let mut rows: BTreeMap<u8, Vec<Row>> = BTreeMap::new();
        for &l in layers {
            for w in 0..2 {
                let mut ms = series(model, l, w);
                let reference = match aim {
                    Aim::Even => None,
                    Aim::Match(r) => {
                        // Both trends on the keys read on both sides at this
                        // layer, so that a key missing on one side moves
                        // neither.
                        let mut rs = series(r, l, w);
                        ms.retain(|k, _| rs.contains_key(k));
                        rs.retain(|k, _| ms.contains_key(k));
                        let rt = trend(&rs);
                        Some((rs, rt))
                    }
                };
                let mt = trend(&ms);
                for k in TREBLE_FROM..=HIGH {
                    // (A key with no other within its trend's reach would be
                    // its own trend: nothing to judge it against.)
                    let alone = !ms.range(k.saturating_sub(SPAN as u8)..=k.saturating_add(SPAN as u8)).any(|(&j, _)| j != k);
                    if shared.contains(&(k, l)) || !ms.contains_key(&k) || alone {
                        continue;
                    }
                    let offset = match &reference {
                        None => 0.0,
                        Some((rs, rt)) => match (rs.get(&k), rt.get(&k)) {
                            (Some(v), Some(t)) => v - t,
                            _ => continue,
                        },
                    };
                    rows.entry(k).or_default().push(Row { layer: l, which: w, model_trend: mt[&k], offset });
                }
            }
        }
        rows.retain(|_, r| r.len() >= 2);
        Self { rows }
    }

    fn cost(&self, k: u8, r: &Notes) -> f64 {
        self.rows.get(&k).map_or(0.0, |rows| {
            rows.iter()
                .map(|row| r.get(&(k, row.layer)).and_then(|p| balance(p)[row.which]).map_or(CLIP, |v| ((v - row.model_trend - row.offset) / FLOOR_DB).clamp(-CLIP, CLIP)).powi(2))
                .sum()
        })
    }

    fn keys(&self) -> Vec<u8> {
        self.rows.keys().copied().collect()
    }
}

/// One treble key's outcome.
pub struct KeyPlaced {
    pub midi: u8,
    /// Its place (mm from the hung law).
    pub mm: f64,
    pub cost_before: f64,
    pub cost_after: f64,
    /// Each place tried: (mm, cost).
    pub trials: Vec<(f64, f64)>,
}

/// The treble placed: the whole strike table, and each key judged.
pub struct Placed {
    pub x: [f64; 88],
    /// The treble keys whose law itself lies outside a real grand's range,
    /// with where it puts them (share of the string): the law's business.
    pub law_outside: Vec<(u8, f64)>,
    pub keys: Vec<KeyPlaced>,
    pub moved: usize,
    pub cost_before: f64,
    pub cost_after: f64,
}

/// Places the treble's hammers of `model` (as the bench hears it), from
/// the strike table `x` and the renders `base` of the model with it (the
/// treble and the [`SPAN`] keys below, for the trends). `shared`: (key,
/// layer) left out, where a recording repeats another layer.
pub fn treble(bench: &mut Bench, model: &PianoModel, base: &Notes, aim: Aim, shared: &HashSet<(u8, u8)>, x: [f64; 88], smooth: f64) -> Result<Placed, Cancelled> {
    let line = Line::of(model, bench.quality);
    let judge = Treble::new(&aim, base, &bench.layers, shared);
    let tk = judge.keys();
    let mut placed = Placed { x, law_outside: Vec::new(), keys: Vec::new(), moved: 0, cost_before: 0.0, cost_after: 0.0 };
    if tk.is_empty() {
        return Ok(placed);
    }
    placed.law_outside = tk.iter().filter(|&&k| !allowed(&line, k, 0.0)).map(|&k| (k, line.beta(k, 0.0))).collect();
    let mut x = x;
    let mut trials: Vec<(f64, Notes)> = Vec::new();
    // Where a candidate is not borne out: the key's own place, or where a
    // technician could not have set it, the law, or the legal trial nearest
    // it; a key with none of them stays as it is.
    let fallback = |k: u8| {
        let i = idx(k);
        let mut near = GRID;
        near.sort_by(|a, b| a.abs().total_cmp(&b.abs()));
        std::iter::once(x[i]).chain(near).find(|&g| allowed(&line, k, g)).unwrap_or(x[i])
    };
    // The best place tried so far at each key, for a display that follows.
    let best_so_far = |trials: &[(f64, Notes)]| -> Vec<(u8, f64)> {
        tk.iter()
            .map(|&k| {
                let i = idx(k);
                let mut best = if allowed(&line, k, x[i]) { (x[i], judge.cost(k, base) + COST_PER_MM * x[i].abs()) } else { (fallback(k), f64::INFINITY) };
                for (g, r) in trials.iter().filter(|(g, _)| *g != x[i] && allowed(&line, k, *g)) {
                    let c = judge.cost(k, r) + COST_PER_MM * g.abs() + GAIN;
                    if c < best.1 {
                        best = (*g, c);
                    }
                }
                (k, best.0)
            })
            .collect()
    };
    bench.progress.set_places(best_so_far(&trials));
    for g in GRID {
        let mut xg = x;
        for &k in tk.iter().filter(|&&k| allowed(&line, k, g)) {
            xg[idx(k)] = g;
        }
        // (At the law with every key already there: the base's renders.)
        let r = if xg == x { base.iter().filter(|((k, _), _)| tk.contains(k)).map(|(key, p)| (*key, p.clone())).collect() } else { bench.render(&with_strike(model, &xg), &tk, &format!("treble at {g:+} mm"))? };
        trials.push((g, r));
        bench.progress.set_places(best_so_far(&trials));
    }
    let (lo, hi) = bounds();
    let cost_at = |k: u8, g: f64| -> f64 {
        if g == x[idx(k)] {
            judge.cost(k, base)
        } else {
            trials.iter().find(|t| t.0 == g).map_or(f64::INFINITY, |t| judge.cost(k, &t.1))
        }
    };
    let chain: Vec<(usize, Vec<(f64, f64)>)> = tk
        .iter()
        .filter_map(|&k| {
            let i = idx(k);
            // A key's own place is a candidate only where a technician could
            // give it (set by hand beyond the bounds, it is not kept).
            let mut c = Vec::new();
            if allowed(&line, k, x[i]) {
                c.push((x[i], judge.cost(k, base) + COST_PER_MM * x[i].abs()));
            }
            c.extend(trials.iter().filter(|(g, _)| *g != x[i] && allowed(&line, k, *g)).map(|(g, r)| (*g, judge.cost(k, r) + COST_PER_MM * g.abs() + GAIN)));
            (!c.is_empty()).then_some((i, c))
        })
        .collect();
    let pick = chain_choice(&chain, smooth, 0.5 * (hi - lo));
    let mut cand = x;
    for (c, &j) in chain.iter().zip(&pick) {
        cand[c.0] = c.1[j].0;
    }
    let shown = |v: &[f64; 88]| tk.iter().map(|&k| (k, v[idx(k)])).collect::<Vec<_>>();
    bench.progress.set_places(shown(&cand));
    let mut final_r = None;
    if cand != x {
        let r = bench.render(&with_strike(model, &cand), &tk, "treble, candidate")?;
        let mut kept = cand;
        for &k in &tk {
            let i = idx(k);
            let fb = fallback(k);
            if cand[i] != fb && judge.cost(k, &r) >= cost_at(k, fb) - KEEP {
                kept[i] = fb;
            }
        }
        bench.progress.set_places(shown(&kept));
        final_r = Some(if kept == cand { r } else { bench.render(&with_strike(model, &kept), &tk, "treble, kept")? });
        x = kept;
    }
    let fin = final_r.as_ref().unwrap_or(base);
    for &k in &tk {
        let i = idx(k);
        let (b, a) = (judge.cost(k, base), judge.cost(k, fin));
        placed.cost_before += b;
        placed.cost_after += a;
        if x[i] != placed.x[i] {
            placed.moved += 1;
        }
        let tried = trials.iter().filter(|(g, _)| allowed(&line, k, *g)).map(|(g, r)| (*g, judge.cost(k, r))).collect();
        placed.keys.push(KeyPlaced { midi: k, mm: x[i], cost_before: b, cost_after: a, trials: tried });
    }
    placed.x = x;
    Ok(placed)
}

/// Notes a treble pass renders at most, `base` included.
fn notes_expected(base_keys: usize, layers: usize) -> usize {
    let treble = (HIGH - TREBLE_FROM + 1) as usize;
    (base_keys + (GRID.len() + 2) * treble) * layers
}

/// What [`even_treble`] hears of an instrument, to tell whether two
/// instruments get the same places: the instrument as the bench hears it
/// ([`bench_model`]) less what plays no part in its renders, which are
/// single notes from C6 less the trend's five keys to C8, struck and held,
/// measured at the attack.
/// - The per-key tables are kept at the keys rendered, the strike table
///   only below C6 (the treble's places are what the pass sets); the
///   unison's also at the undamped keys while the strings answer each
///   other (sympathetic resonance on).
/// - Left out, as no event of the bench sets them off: the pedals (una
///   corda, half-blow, practice mute, the sustain pedal's travel and
///   knock), a re-strike's repetition, and the host's output stage: the
///   limiter, its look-ahead and the compressor (not in the renders).
/// - Left out as acting below the keys rendered: the bass hammers' laws
///   (hardness slope, felt exponent and core depth below C4).
/// - Left out as acting after the attack measured: the Simple page's note
///   endings (the dampers' landing at the release).
pub fn even_inputs(model: &PianoModel) -> Result<PianoModel, String> {
    let mut m = bench_model(model)?;
    let d = PianoModel::default();
    m.limiter = d.limiter;
    m.limiter_ceiling_db = d.limiter_ceiling_db;
    m.limiter_lookahead_ms = d.limiter_lookahead_ms;
    m.compressor = d.compressor;
    m.una_corda_softening = d.una_corda_softening;
    m.una_corda_shift = d.una_corda_shift;
    m.half_blow = d.half_blow;
    m.mute_felt = d.mute_felt;
    m.repetition_time = d.repetition_time;
    m.repetition_floor = d.repetition_floor;
    m.damper.pedal_free = d.damper.pedal_free;
    m.damper.pedal_contact = d.damper.pedal_contact;
    m.damper.pedal_curve = d.damper.pedal_curve;
    m.noise.pedal = d.noise.pedal;
    m.hardness_slope_bass = d.hardness_slope_bass;
    m.p_bass = d.p_bass;
    m.core_depth_bass = d.core_depth_bass;
    m.macros.release = d.macros.release;
    let free = if m.sympathetic.enabled { m.with_macros().damper.highest_note.saturating_add(1) } else { HIGH + 1 };
    let rendered = |k: u8| (TREBLE_FROM - SPAN as u8..=HIGH).contains(&k);
    let t = &mut m.technician;
    for k in LOW..=HIGH {
        if !rendered(k) {
            t.voicing.set(k, 0.0);
            t.blow.set(k, 0.0);
            t.strike.set(k, 0.0);
            if k < free {
                t.unison.set(k, 0.0);
            }
        }
        if k >= TREBLE_FROM {
            t.strike.set(k, 0.0);
        }
    }
    Ok(m)
}

/// The player's pass: the treble of `model` (as edited, whatever its
/// listening) evened on the bench, from the law: the treble's places are
/// put back to the hung law first, so that the outcome depends on the
/// instrument alone. Run again from its own outcome the pass is no fixed
/// point (each key's trend moves with its neighbours: on the Concert grand
/// a second run moved six more keys, three of them to the 2 mm bound), and
/// pressing a button twice must not walk the treble away. The same table as
/// `unsampled-piano-compare --strike none --strike-target even` finds on the
/// preset with its treble at the law. The strike table below C6 is kept.
/// On `threads` threads at the lowest priority; stops between two notes
/// when `progress.cancel` is set.
pub fn even_treble(model: &PianoModel, threads: usize, progress: &Progress) -> Result<Placed, String> {
    let bench_m = bench_model(model)?;
    let keys: Vec<u8> = (TREBLE_FROM - SPAN as u8..=HIGH).collect();
    progress.total.store(notes_expected(keys.len(), LAYERS_JUDGED.len()), Ordering::Relaxed);
    let mut bench = Bench { quality: QUALITY, layers: LAYERS_JUDGED.to_vec(), threads, progress, renders: 0, log: false };
    let x: [f64; 88] = std::array::from_fn(|i| if LOW + i as u8 >= TREBLE_FROM { 0.0 } else { model.technician.strike.at(LOW + i as u8) });
    let bench_m = with_strike(&bench_m, &x);
    let base = bench.render(&bench_m, &keys, "the treble at the law").map_err(|e| e.to_string())?;
    let placed = treble(&mut bench, &bench_m, &base, Aim::Even, &HashSet::new(), x, SMOOTH).map_err(|e| e.to_string())?;
    progress.done.store(progress.total.load(Ordering::Relaxed), Ordering::Relaxed);
    Ok(placed)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The pass hears the strike table only where it renders below C6; the
    /// listening and the treble's own places play no part.
    #[test]
    fn the_pass_hears_what_it_renders() {
        let base = PianoModel::default();
        let same = |m: &PianoModel| even_inputs(m).unwrap() == even_inputs(&base).unwrap();
        let mut m = base;
        m.room.enabled = !base.room.enabled;
        m.technician.strike.set(TREBLE_FROM + 6, 1.0);
        m.technician.strike.set(TREBLE_FROM - SPAN as u8 - 1, 1.0);
        assert!(same(&m), "the room, a treble key, a key it never renders");
        let mut b5 = base;
        b5.technician.strike.set(TREBLE_FROM - 1, 0.5);
        assert!(!same(&b5), "a key the trend reads");
        // Inputs it does not render.
        let mut m = base;
        m.technician.blow.set(60, 0.5);
        m.technician.voicing.set(60, 0.5);
        m.technician.unison.set(60, 0.5);
        m.limiter = 0.0;
        m.limiter_ceiling_db = -6.0;
        m.limiter_lookahead_ms = 2.0;
        m.compressor.enabled = 1.0;
        m.compressor.makeup_db = 3.0;
        m.compressor.ratio = 6.0;
        m.una_corda_softening = 0.2;
        m.half_blow = 0.3;
        m.mute_felt = 4.0;
        m.repetition_time = 0.1;
        m.repetition_floor = 0.5;
        m.damper.pedal_free = 0.5;
        m.noise.pedal = 2.0;
        m.hardness_slope_bass = 0.1;
        m.p_bass = 1.0;
        m.core_depth_bass = 3.0;
        m.macros.release = 1.0;
        assert!(same(&m), "C4's tables, the output stage, the pedals, the repetition, the bass hammers, the note endings");
        // Inputs it does.
        let mut c6 = base;
        c6.technician.voicing.set(TREBLE_FROM, 0.1);
        assert!(!same(&c6), "a rendered key's voicing");
        let free = base.damper.highest_note + 1;
        let mut ringing = base;
        ringing.damper.highest_note = TREBLE_FROM - SPAN as u8 - 4;
        let (lower, mut detuned) = (ringing, ringing);
        detuned.technician.unison.set(TREBLE_FROM - SPAN as u8 - 2, 0.5);
        assert!(even_inputs(&lower).unwrap() != even_inputs(&detuned).unwrap(), "an undamped string's unison, below the keys rendered");
        let (mut lower, mut detuned) = (lower, detuned);
        lower.sympathetic.enabled = false;
        detuned.sympathetic.enabled = false;
        assert!(even_inputs(&lower).unwrap() == even_inputs(&detuned).unwrap(), "not while the strings do not answer");
        assert!(free > TREBLE_FROM - SPAN as u8, "the default's undamped strings are all rendered");
    }

    /// A place stays where a technician could put the hammer: within the
    /// table's ±2 mm, ±1 mm from C7, and C8 as played (the felt's clearance
    /// included) within a real grand's 1/12 to 1/17.
    #[test]
    fn the_trials_keep_a_real_grands_range() {
        let model = PianoModel::default();
        let line = Line::of(&model, Quality::Full);
        for k in TREBLE_FROM..=HIGH {
            assert!(allowed(&line, k, 0.0), "the default law at {k}");
        }
        for g in GRID {
            assert_eq!(allowed(&line, 97, g), g.abs() <= TOP_MM, "{g} mm at C#7");
            if allowed(&line, HIGH, g) {
                let b = line.beta(HIGH, g);
                assert!((NEAREST - 1e-9..=FARTHEST_C8 + 1e-9).contains(&b), "{g} mm at C8: 1/{:.1}", 1.0 / b);
            }
        }
        assert!(!allowed(&line, 100, 2.0) && allowed(&line, 90, 2.0));
        assert!(!allowed(&line, 84, 3.0) && !allowed(&line, 84, -2.5), "beyond the table's bounds below C7");
        // A felt wide enough to push C8's contact off the capo: the trial is
        // judged where it then strikes.
        let mut wide = model;
        wide.contact_width_scale = 2.5;
        let line = Line::of(&wide, Quality::Full);
        for g in GRID.into_iter().filter(|&g| g != 0.0) {
            let b = line.beta(HIGH, g);
            assert_eq!(allowed(&line, HIGH, g), (NEAREST - 1e-9..=FARTHEST_C8 + 1e-9).contains(&b) && g.abs() <= TOP_MM, "{g} mm at C8 with a wide felt: 1/{:.1}", 1.0 / b);
        }
    }
}
