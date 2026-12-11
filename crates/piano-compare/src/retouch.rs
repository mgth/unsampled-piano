//! The technician's retouches, searched key by key (docs/compare_tool.md,
//! "Retouching key by key"): the four tables of `[technician]` (docs/
//! technician.md) set so that the model's unevenness along the keyboard
//! follows one real piano's, or flattens.
//!
//! What is fitted is each key's departure from its own piano's smooth trend,
//! never the level of a measure: the trend is a running median over five
//! keys on either side, the key left out, for the model (the first render,
//! then held) and for the reference. A key whose model sits above its trend
//! where the reference's sits on its own is retouched; a register where the
//! model is off as a whole is the laws' business, not the technician's.
//!
//! Isolated notes are independent to first order: one render with a table
//! moved on every key gives every key's sensitivity at once. `voicing`,
//! `strike` and `blow` are then solved by bounded least squares over the
//! whole keyboard, with a penalty on the step from a key to the next (a
//! technician evens a piano, he does not zigzag it); `unison`, which does
//! not act monotonically, by trials of a few widths, chosen along the
//! keyboard by dynamic programming with the same penalty. Every round ends
//! with a render in which a key keeps its new values only if its own cost
//! went down.

use crate::app::tf;
use crate::jobs::{low_priority, Cache};
use crate::measure::{self, Id};
use crate::model::Renderer;
use crate::score::{self, Results};
use crate::sources::{note_name, Source, HIGH, LAYERS, LOW};
use piano_core::params::{PianoModel, Technician};
use piano_core::Quality;
use serde_json::json;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Instant;

/// Keys of the keyboard, A0 to C8.
const N: usize = 88;
/// The measures fitted: those a technician's gestures move (brightness,
/// the partials' balance, how the note decays and beats, how long the
/// upper partials ring). Never the tuning, the inharmonicity, the rise time
/// (the model's is not a recording's), the level between the partials, the
/// release drops (other pianos), the dynamics (not comparable), the early
/// decays of the lines (a 0.3 s fit the unisons' beats decide) nor the
/// 4-7 kHz lines at 1.2-2.2 s (mostly lost in the recordings' noise).
pub const MEASURES: [Id; 11] = [
    Id::CentroidAttack,
    Id::CentroidSustain,
    Id::UpperSustain,
    Id::Tilt,
    Id::DecayEarly,
    Id::DecayLate,
    Id::T60H1,
    Id::Ripple,
    Id::Lines2540Mid,
    Id::Lines2540Late,
    Id::Lines4070Mid,
];
/// The column after [`MEASURES`]: the note's loudness where the pianist
/// sits, in phons (ISO 532-1, [`crate::loudness`]). No recording's level is
/// used (most sets keep none: Splendid's notes are each normalised to full
/// scale), so this column has no reference: whatever the target, each key's loudness is
/// held to the model's own trend along the keyboard, as a technician evens
/// a piano by ear. The trend itself, a register too soft or too loud, is
/// the laws' business.
const LOUD: usize = MEASURES.len();
const NM: usize = MEASURES.len() + 1;
/// The loudness's floor, phons: about the step a listener just tells apart
/// between two notes. The real grands' keys depart from their trend by
/// 1.4-2.0 phons rms at the player (BiVib, Plath, Liang, C2-C7), against
/// 2.2-4.3 dB in level: what they even is the loudness, not the level.
const LOUD_FLOOR: f64 = 1.0;
/// The loudness is read over this window after the onset, s: the attack,
/// where the ear judges how hard a note is struck.
const LOUD_WINDOW: f64 = 0.3;
/// The window's ends, s: a rise before the onset (one frame of [`onset`],
/// which places it to 5 ms) and a fall over its last 50 ms (2.75 periods of
/// A1). Cut bare, a bass note's loudness depended by up to 13 phons on its
/// phase at the cut; tapered, a tone's by less than 0.1.
const LOUD_RISE: f64 = 0.005;
const LOUD_FALL: f64 = 0.05;
/// The layers whose loudness is held, whatever the layers fitted: pp too,
/// where a technician's needle and the blow show most (pp, mf, ff).
const LOUD_LAYERS: [u8; 3] = [4, 8, 13];
/// The pianist's ears (two omnis where a seated player's head is), laid over
/// the bench's listening in place of its close microphones.
const PLAYER: &str = "archive/presets/listening/Microphones/player.toml";
/// Level the model's C4-B5 at ff are set to at the player, dB SPL over the
/// loudness window: Plath's concert grand at the same place at f, the one
/// recording in pascals (82-84 dB SPL there). Loudness is not linear in
/// level, so its scale needs one; the model's output is not in pascals.
const CALIBRATION_SPL: f64 = 83.4;
/// A residual weighs at most this many floors in the cost: a reference that
/// reads its noise at one key must not decide alone. A measure the model
/// loses (a line fallen under its noise) counts as this far.
const CLIP: f64 = 4.0;
/// Half-width of the running median of the trend, keys.
pub(crate) const SPAN: usize = 5;
/// A key is fitted when it has this many residuals over its layers and
/// measures.
const MIN_ROWS: usize = 6;
/// Ridge of the least squares, on the value over its half-range: keeps a
/// retouch small unless the measures ask for it.
const RIDGE: f64 = 0.35;
/// Share of the least-squares step taken: the measures are not linear.
const DAMP: f64 = 0.7;
/// A key keeps a round's values only if its cost falls by more than this.
const KEEP: f64 = 0.05;
const UNISON_TRIALS: [f64; 5] = [-0.9, -0.6, -0.3, 0.5, 1.0];
/// Cost of a unison trial per unit of width, and the gain it must bring
/// beyond it: against a retouch that buys nothing.
const UNISON_COST: f64 = 0.1;
const UNISON_GAIN: f64 = 0.3;
/// Default weight of the step from one key to the next (`--retouch-smooth`),
/// in the cost's units per (step / half-range)².
pub const SMOOTH: f64 = 2.0;
/// Values are kept on this grid, which f32 (the engine's) and the preset's
/// decimal text hold exactly.
const QUANTUM: f64 = 1.0 / 1024.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Table {
    Voicing,
    Unison,
    Strike,
    Blow,
}

impl Table {
    pub const ALL: [Table; 4] = [Table::Voicing, Table::Unison, Table::Strike, Table::Blow];

    pub fn name(self) -> &'static str {
        match self {
            Table::Voicing => "voicing",
            Table::Unison => "unison",
            Table::Strike => "strike",
            Table::Blow => "blow",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|t| t.name() == s.trim())
    }

    fn meta(self) -> &'static piano_params::KeyTable {
        piano_params::KEY_TABLES.iter().find(|k| k.name == self.name()).expect("a technician's table")
    }

    /// Step of the finite difference.
    fn step(self) -> f64 {
        match self {
            Table::Voicing => 0.3,
            Table::Strike => 0.5,
            Table::Blow => 0.05,
            Table::Unison => 0.5,
        }
    }

    /// A technician's plausible range at a key ([`piano_params::KEY_TABLES`]),
    /// the same on every key: the strike point is in millimetres, which a
    /// hammer's place on its shank is set by (docs/technician.md).
    pub fn bounds(self, _midi: u8) -> (f64, f64) {
        let k = self.meta();
        (k.min, k.max)
    }

    fn half(self, midi: u8) -> f64 {
        let (lo, hi) = self.bounds(midi);
        0.5 * (hi - lo)
    }

    fn get(self, t: &Technician, midi: u8) -> f64 {
        match self {
            Table::Voicing => t.voicing.at(midi),
            Table::Unison => t.unison.at(midi),
            Table::Strike => t.strike.at(midi),
            Table::Blow => t.blow.at(midi),
        }
    }

    fn set(self, t: &mut Technician, midi: u8, v: f64) {
        match self {
            Table::Voicing => t.voicing.set(midi, v),
            Table::Unison => t.unison.set(midi, v),
            Table::Strike => t.strike.set(midi, v),
            Table::Blow => t.blow.set(midi, v),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Target {
    /// The model's departures from its trend follow the reference's.
    Match,
    /// The model's departures from its trend go to 0: its own unevenness
    /// flattened, no reference needed.
    Even,
}

impl Target {
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "match" => Some(Target::Match),
            "even" => Some(Target::Even),
            _ => None,
        }
    }

    pub(crate) fn name(self) -> &'static str {
        match self {
            Target::Match => "match",
            Target::Even => "even",
        }
    }
}

pub struct Options {
    /// Key of the reference set (`splendid`); `none` with `even`.
    pub reference: String,
    pub target: Target,
    pub tables: Vec<Table>,
    /// Layers fitted; empty: mf and ff where the reference has them.
    pub layers: Vec<u8>,
    pub smooth: f64,
    pub out: PathBuf,
    pub threads: usize,
    /// Only measure how far a unison change on other keys leaks into a
    /// key's render (through the undamped strings), then stop.
    pub isolation: bool,
}

/// Values of the four tables, [table][key − 21].
type Values = [[f64; N]; 4];
/// Measures of the model or the reference at (key, layer), each in floors of
/// its measure (log10 first for the log ones).
type Meas = HashMap<(u8, u8), [Option<f64>; NM]>;

fn idx(midi: u8) -> usize {
    (midi - LOW) as usize
}

fn midi(i: usize) -> u8 {
    LOW + i as u8
}

pub(crate) fn quantise(v: f64) -> f64 {
    (v / QUANTUM).round() * QUANTUM
}

/// `v` on the grid and within the table's bounds at the key (the bounds
/// taken to the grid inside them).
fn on_grid(t: Table, midi: u8, v: f64) -> f64 {
    let (lo, hi) = t.bounds(midi);
    quantise(v).clamp((lo / QUANTUM).ceil() * QUANTUM, (hi / QUANTUM).floor() * QUANTUM)
}

/// The measures of [`MEASURES`] in floors; the loudness left empty (it comes
/// from its own render, [`loudness_notes`]).
fn scaled(a: &measure::Analysis) -> [Option<f64>; NM] {
    let mut out = [None; NM];
    for (o, &id) in out.iter_mut().zip(MEASURES.iter()) {
        let d = measure::def(id);
        *o = a.get(id).map(|v| tf(v, d.log) / d.floor).filter(|v| v.is_finite());
    }
    out
}

/// A value in floors back in the measure's own unit.
fn unscaled(m: usize, v: f64) -> f64 {
    if m == LOUD {
        return v * LOUD_FLOOR;
    }
    let d = measure::def(MEASURES[m]);
    if d.log { 10f64.powf(v * d.floor) } else { v * d.floor }
}

fn measure_name(m: usize) -> &'static str {
    if m == LOUD { "Loudness at the player" } else { measure::def(MEASURES[m]).name }
}

/// First sample of the first 5 ms frame whose power (summed over the
/// channels) reaches 1 % of the strongest frame's: the onset of the
/// loudness window alone. The comparison tool's other measures find theirs
/// sample by sample (`piano_analysis::inharm::onset_channels`), and the two can differ: a
/// brief click before the note counts there, not here.
fn onset(ch: &[Vec<f32>; 2], sr: f64) -> usize {
    let fr = ((0.005 * sr) as usize).max(1);
    let p: Vec<f64> = (0..ch[0].len().div_ceil(fr))
        .map(|j| ch.iter().map(|c| c[j * fr..((j + 1) * fr).min(c.len())].iter().map(|&v| (v as f64).powi(2)).sum::<f64>()).sum())
        .collect();
    let peak = p.iter().copied().fold(0.0, f64::max);
    p.iter().position(|&v| v >= 0.01 * peak).unwrap_or(0) * fr
}

/// The window read for the loudness, per channel, in the render's unit:
/// [`LOUD_WINDOW`] s from the onset, with [`LOUD_RISE`] s before it, its
/// ends tapered ([`crate::loudness::taper`]: the fall inside the window,
/// the rise before the onset) and scaled to keep a steady sound's mean
/// square.
fn loud_window(ch: &[Vec<f32>; 2], sr: f64) -> [Vec<f64>; 2] {
    let rise = (LOUD_RISE * sr) as usize;
    let o = onset(ch, sr);
    let a = o.saturating_sub(rise);
    let n = (LOUD_WINDOW * sr) as usize;
    ch.each_ref().map(|c| {
        let mut w: Vec<f64> = c[a.min(c.len())..(o + n).min(c.len())].iter().map(|&v| v as f64).collect();
        crate::loudness::taper(&mut w, o - a, (LOUD_FALL * sr) as usize);
        w
    })
}

/// Pascals per unit of the model's output at the player, set once so that
/// its C4-B5 at ff read [`CALIBRATION_SPL`] (the median of the keys), and
/// the number of attacks rendered for it.
fn calibrate(player: &PianoModel, quality: Quality, threads: usize) -> (f64, usize) {
    let r = Renderer::from_model(player, quality);
    let sr = f64::from(crate::model::SR);
    let ff = LAYERS.iter().find(|x| x.0 == 13).map_or(100, |x| x.2);
    let keys: Vec<u8> = (60..=83).collect();
    let levels = score::parallel(&keys, threads, |&k| {
        let w = loud_window(&r.note_start(k, ff, LOUD_WINDOW + 0.1), sr);
        let e = w.iter().map(|c| c.iter().map(|v| v * v).sum::<f64>() / c.len().max(1) as f64).sum::<f64>() / 2.0;
        10.0 * e.max(1e-30).log10()
    });
    let level = median(levels).unwrap_or(0.0);
    // dB SPL = level + 20 log10(pa) + 20 log10(1 / 20 µPa)
    (10f64.powf((CALIBRATION_SPL - 20.0 * (1.0 / 20e-6f64).log10() - level) / 20.0), keys.len())
}

/// The loudness of `keys` at `layers`, at the player, in floors: the mean
/// of the two ears' loudness (sones), as a level (phons).
fn loudness_notes(player: &PianoModel, quality: Quality, pa: f64, keys: &[u8], layers: &[u8], threads: usize) -> Vec<((u8, u8), f64)> {
    let r = Renderer::from_model(player, quality);
    let sr = f64::from(crate::model::SR);
    let notes: Vec<(u8, u8, u8)> = keys.iter().flat_map(|&k| LAYERS.iter().filter(|x| layers.contains(&x.0)).map(move |x| (k, x.0, x.2))).collect();
    score::parallel(&notes, threads, |&(k, l, v)| {
        let w = loud_window(&r.note_start(k, v, LOUD_WINDOW + 0.1), sr);
        let n = w.iter().map(|c| crate::loudness::sones(&c.iter().map(|x| x * pa).collect::<Vec<_>>(), sr)).sum::<f64>() / 2.0;
        ((k, l), crate::loudness::phons(n) / LOUD_FLOOR)
    })
}

pub(crate) fn median(mut v: Vec<f64>) -> Option<f64> {
    if v.is_empty() {
        return None;
    }
    v.sort_by(f64::total_cmp);
    let n = v.len();
    Some(if n % 2 == 1 { v[n / 2] } else { 0.5 * (v[n / 2 - 1] + v[n / 2]) })
}

/// A measure's smooth trend along the keyboard: at each key, the median of
/// the keys within [`SPAN`] that have the measure, the key itself left out
/// (a key's own oddity must not pull its trend); the value itself where no
/// neighbour has one, which leaves it no residual.
pub fn trend(series: &BTreeMap<u8, f64>) -> BTreeMap<u8, f64> {
    series
        .iter()
        .map(|(&m, &v)| {
            let near: Vec<f64> = series.range(m.saturating_sub(SPAN as u8)..=m.saturating_add(SPAN as u8)).filter(|&(&n, _)| n != m).map(|(_, &x)| x).collect();
            (m, median(near).unwrap_or(v))
        })
        .collect()
}

/// The trends of every (layer, measure) of a set of measures.
fn trends(meas: &Meas, layers: &[u8]) -> HashMap<(u8, usize), BTreeMap<u8, f64>> {
    let mut out = HashMap::new();
    for &l in layers {
        for m in 0..NM {
            let series: BTreeMap<u8, f64> = meas.iter().filter(|((_, layer), _)| *layer == l).filter_map(|(&(k, _), v)| Some((k, v[m]?))).collect();
            out.insert((l, m), trend(&series));
        }
    }
    out
}

#[derive(Clone, Debug)]
struct Row {
    layer: u8,
    m: usize,
    /// The model's trend at the key (the first render's, held).
    model_trend: f64,
    /// The reference's departure from its own trend (0 for `even`).
    offset: f64,
}

impl Row {
    fn residual(&self, v: f64) -> f64 {
        v - self.model_trend - self.offset
    }

    /// What the model's value is aimed at, in floors.
    fn aim(&self) -> f64 {
        self.model_trend + self.offset
    }
}

/// The residuals of every key: one row per layer and measure that the model
/// and (for `match`) the reference have at the key.
struct Objective {
    rows: Vec<Vec<Row>>,
}

impl Objective {
    /// `reference` holds every recording of each layer, the trends are read
    /// on them all; the keys and layers of `shared` (a recording another
    /// layer holds too) give no row, so that a note counts once in the cost.
    /// The loudness ([`LOUD`]) gives a row at each layer of `loud_layers`
    /// the model has it at, aimed at the model's own trend whatever the
    /// target: no recording keeps its level.
    fn new(target: Target, model: &Meas, reference: &Meas, layers: &[u8], loud_layers: &[u8], shared: &HashSet<(u8, u8)>) -> Self {
        let mut all_layers = layers.to_vec();
        all_layers.extend(loud_layers);
        all_layers.sort();
        all_layers.dedup();
        let mt = trends(model, &all_layers);
        let rt = trends(reference, layers);
        let mut rows = vec![Vec::new(); N];
        for (i, r) in rows.iter_mut().enumerate() {
            let k = midi(i);
            for &l in loud_layers {
                if let (Some(_), Some(&model_trend)) = (model.get(&(k, l)).and_then(|v| v[LOUD]), mt[&(l, LOUD)].get(&k)) {
                    r.push(Row { layer: l, m: LOUD, model_trend, offset: 0.0 });
                }
            }
            for &l in layers.iter().filter(|&&l| !shared.contains(&(k, l))) {
                for m in 0..MEASURES.len() {
                    let (Some(_), Some(&model_trend)) = (model.get(&(k, l)).and_then(|v| v[m]), mt[&(l, m)].get(&k)) else { continue };
                    let offset = match target {
                        Target::Even => 0.0,
                        Target::Match => {
                            let (Some(v), Some(t)) = (reference.get(&(k, l)).and_then(|v| v[m]), rt[&(l, m)].get(&k)) else { continue };
                            v - t
                        }
                    };
                    r.push(Row { layer: l, m, model_trend, offset });
                }
            }
            // The loudness alone does not make a key fitted.
            if r.iter().filter(|row| row.m != LOUD).count() < MIN_ROWS {
                r.clear();
            }
        }
        Self { rows }
    }

    fn fitted(&self, i: usize) -> bool {
        !self.rows[i].is_empty()
    }

    fn value(meas: &Meas, k: u8, row: &Row) -> Option<f64> {
        meas.get(&(k, row.layer)).and_then(|v| v[row.m])
    }

    /// Σ of the key's clipped residuals squared.
    fn cost(&self, i: usize, meas: &Meas) -> f64 {
        self.rows[i].iter().map(|row| Self::value(meas, midi(i), row).map_or(CLIP, |v| row.residual(v).clamp(-CLIP, CLIP)).powi(2)).sum()
    }

    fn total(&self, meas: &Meas) -> f64 {
        (0..N).filter(|&i| self.fitted(i)).map(|i| self.cost(i, meas)).sum()
    }
}

/// Bounded least squares on the linearised residuals of every key, jointly
/// over the keyboard: minimises
///
/// Σ_k Σ_r (c_kr + a_kr · (x_k − x0_k))² + Σ_k fitted Σ_t (ridge · x_kt / h_kt)²
/// + smooth · Σ_t Σ_k ((x_kt − x_k+1,t) / s_t)²
///
/// within the bounds, by projected Gauss-Seidel (the quadratic is convex,
/// each coordinate's minimum is clamped to its bounds). A key without data
/// carries no ridge: with `smooth` > 0 it lands on the line between its
/// fitted neighbours.
#[derive(Clone)]
pub(crate) struct Linear {
    /// Per key: rows of (c, a), a one coefficient per table.
    pub data: Vec<Vec<(f64, Vec<f64>)>>,
    pub x0: Vec<Vec<f64>>,
    pub lo: Vec<Vec<f64>>,
    pub hi: Vec<Vec<f64>>,
    /// Ridge's scale per key and table (the half-range there).
    pub half: Vec<Vec<f64>>,
    /// Smoothness's scale per table.
    pub scale: Vec<f64>,
    pub ridge: f64,
    pub smooth: f64,
}

impl Linear {
    pub fn solve(&self) -> Vec<Vec<f64>> {
        let n = self.x0.len();
        let nt = self.scale.len();
        let mut g = vec![vec![vec![0.0; nt]; nt]; n];
        let mut b = vec![vec![0.0; nt]; n];
        for k in 0..n {
            for (c, a) in &self.data[k] {
                let ax0: f64 = a.iter().zip(&self.x0[k]).map(|(a, x)| a * x).sum();
                for t in 0..nt {
                    b[k][t] += a[t] * (c - ax0);
                    for s in 0..nt {
                        g[k][t][s] += a[t] * a[s];
                    }
                }
            }
        }
        let mut x: Vec<Vec<f64>> = (0..n).map(|k| (0..nt).map(|t| self.x0[k][t].clamp(self.lo[k][t], self.hi[k][t])).collect()).collect();
        for _ in 0..200_000 {
            let mut change: f64 = 0.0;
            for k in 0..n {
                let fitted = !self.data[k].is_empty();
                for t in 0..nt {
                    let ws = self.smooth / self.scale[t].powi(2);
                    let mut diag = g[k][t][t];
                    let mut rhs = -b[k][t];
                    for s in (0..nt).filter(|&s| s != t) {
                        rhs -= g[k][t][s] * x[k][s];
                    }
                    if fitted {
                        diag += (self.ridge / self.half[k][t]).powi(2);
                    }
                    for nb in [k.wrapping_sub(1), k + 1].into_iter().filter(|&j| j < n) {
                        diag += ws;
                        rhs += ws * x[nb][t];
                    }
                    if diag <= 0.0 {
                        continue;
                    }
                    let v = (rhs / diag).clamp(self.lo[k][t], self.hi[k][t]);
                    change = change.max((v - x[k][t]).abs());
                    x[k][t] = v;
                }
            }
            if change < 1e-12 {
                break;
            }
        }
        x
    }

    /// The linearised data cost at `x` (the residuals clipped as given).
    pub fn predicted(&self, x: &[Vec<f64>]) -> f64 {
        (0..self.x0.len())
            .map(|k| self.data[k].iter().map(|(c, a)| (c + a.iter().zip(&x[k]).zip(&self.x0[k]).map(|((a, x), x0)| a * (x - x0)).sum::<f64>()).powi(2)).sum::<f64>())
            .sum()
    }
}

/// One choice per fitted key among (value, cost), minimising the costs plus
/// `smooth` · ((v_k − v_next) / scale)² / gap between consecutive fitted
/// keys `gap` keys apart (what a line through the keys between them would
/// pay): dynamic programming along the keyboard. Returns the chosen index
/// per entry of `keys`.
pub(crate) fn chain_choice(keys: &[(usize, Vec<(f64, f64)>)], smooth: f64, scale: f64) -> Vec<usize> {
    if keys.is_empty() {
        return Vec::new();
    }
    let mut best: Vec<f64> = keys[0].1.iter().map(|c| c.1).collect();
    let mut from: Vec<Vec<usize>> = vec![vec![0; keys[0].1.len()]];
    for w in 1..keys.len() {
        let gap = (keys[w].0 - keys[w - 1].0).max(1) as f64;
        let (prev, cur) = (&keys[w - 1].1, &keys[w].1);
        let mut next = Vec::with_capacity(cur.len());
        let mut arg = Vec::with_capacity(cur.len());
        for &(v, c) in cur {
            let (j, b) = prev
                .iter()
                .enumerate()
                .map(|(j, &(pv, _))| (j, best[j] + smooth * ((v - pv) / scale).powi(2) / gap))
                .min_by(|a, b| a.1.total_cmp(&b.1))
                .unwrap();
            next.push(c + b);
            arg.push(j);
        }
        best = next;
        from.push(arg);
    }
    let mut out = vec![0; keys.len()];
    out[keys.len() - 1] = best.iter().enumerate().min_by(|a, b| a.1.total_cmp(b.1)).unwrap().0;
    for w in (1..keys.len()).rev() {
        out[w - 1] = from[w][out[w]];
    }
    out
}

/// The keys without data get the line between their nearest fitted keys
/// (the nearest one's value beyond the last), within the bounds, in the
/// tables retouched only: the others keep every value as it came in.
fn fill_gaps(x: &mut Values, fitted: &[bool], tables: &[Table]) {
    let f: Vec<usize> = (0..N).filter(|&i| fitted[i]).collect();
    if f.is_empty() {
        return;
    }
    for &t in tables {
        let row = &mut x[t as usize];
        for i in (0..N).filter(|&i| !fitted[i]) {
            let p = f.iter().rev().find(|&&j| j < i);
            let q = f.iter().find(|&&j| j > i);
            let v = match (p, q) {
                (Some(&p), Some(&q)) => row[p] + (row[q] - row[p]) * (i - p) as f64 / (q - p) as f64,
                (Some(&p), None) => row[p],
                (None, Some(&q)) => row[q],
                (None, None) => row[i],
            };
            row[i] = on_grid(t, midi(i), v);
        }
    }
}

fn technician(base: &Technician, x: &Values) -> Technician {
    let mut t = *base;
    for table in Table::ALL {
        for (i, &v) in x[table as usize].iter().enumerate() {
            table.set(&mut t, midi(i), v);
        }
    }
    t
}

/// What the search measures its candidates with: the engine ([`Bench`]),
/// or a synthetic keyboard in the tests.
trait Measurer {
    /// The keys of `keys` with these tables, one model for all.
    fn measure(&mut self, x: &Values, keys: &[u8], what: &str) -> Meas;
    /// One key at a time, each with its own model: `items` (key, tables).
    fn measure_each(&mut self, items: &[(u8, Values)], what: &str) -> Vec<Meas>;
}

/// The keys whose strings have no damper in the instrument as it is built
/// (the musician's controls applied: the resonance moves the dampers' top):
/// they answer every note.
fn undamped(model: &PianoModel, quality: Quality) -> Vec<bool> {
    let top = quality.apply(model).with_macros().damper.highest_note;
    (0..N).map(|i| midi(i) > top).collect()
}

/// Renders models with the given tables and measures them, counting.
struct Bench {
    base: PianoModel,
    /// The same instrument heard from the pianist's seat ([`PLAYER`]).
    player: PianoModel,
    /// Pascals per unit of `player`'s output ([`calibrate`]).
    pa: f64,
    quality: Quality,
    layers: Vec<u8>,
    threads: usize,
    renders: usize,
    notes: usize,
}

/// The instrument as the pianist hears it, without the recording chain
/// after the microphones: the output equaliser off. It is not part of the
/// piano and the seated pianist does not hear it: an EQ bell left in a
/// preset moved F4's loudness against its neighbours by 1.7 phons, more than
/// the fit's floor, and the retouch would mend the piano for it. (The
/// output limiter is the live host's, piano-control, and never acts on
/// these offline renders.)
fn without_recording_chain(mut m: PianoModel) -> PianoModel {
    m.eq.enabled = 0.0;
    m
}

/// `base` with the tables `x`.
fn with_tables(base: &PianoModel, x: &Values) -> PianoModel {
    let mut m = *base;
    m.technician = technician(&base.technician, x);
    m
}

/// The measures of `res` with the loudness of `loud` put in.
fn merged(res: &Results, loud: Vec<((u8, u8), f64)>) -> Meas {
    let mut meas: Meas = res.iter().map(|(k, a)| (*k, scaled(a))).collect();
    for (k, v) in loud {
        meas.entry(k).or_insert([None; NM])[LOUD] = Some(v).filter(|v| v.is_finite());
    }
    meas
}

impl Bench {
    fn new(base: PianoModel, root: &Path, quality: Quality, layers: Vec<u8>, threads: usize) -> Result<Self, String> {
        let player = without_recording_chain(piano_host::load_listening(&root.join(PLAYER), &base)?);
        let (pa, notes) = calibrate(&player, quality, threads);
        eprintln!("retouch: loudness at the player, {:.1} Pa per unit of the output ({CALIBRATION_SPL} dB SPL at C4-B5, ff)", pa);
        Ok(Self { base, player, pa, quality, layers, threads, renders: 0, notes })
    }

    fn model(&self, x: &Values) -> PianoModel {
        with_tables(&self.base, x)
    }
}

impl Measurer for Bench {
    fn measure(&mut self, x: &Values, keys: &[u8], what: &str) -> Meas {
        let t = Instant::now();
        let r = Renderer::from_model(&self.model(x), self.quality);
        let res: Results = score::render_notes(&r, keys, &self.layers, &[], self.threads);
        let loud = loudness_notes(&with_tables(&self.player, x), self.quality, self.pa, keys, &LOUD_LAYERS, self.threads);
        self.renders += 1;
        self.notes += res.len() + loud.len();
        eprintln!("  render {}: {what}, {} notes and {} attacks at the player in {:.0} s", self.renders, res.len(), loud.len(), t.elapsed().as_secs_f64());
        merged(&res, loud)
    }

    fn measure_each(&mut self, items: &[(u8, Values)], what: &str) -> Vec<Meas> {
        let t = Instant::now();
        let (base, player, pa, quality, layers) = (self.base, self.player, self.pa, self.quality, self.layers.clone());
        let done = Mutex::new(Vec::new());
        score::parallel(&(0..items.len()).collect::<Vec<_>>(), self.threads, |&j| {
            let (k, x) = &items[j];
            let r = Renderer::from_model(&with_tables(&base, x), quality);
            let res = score::render_notes(&r, &[*k], &layers, &[], 1);
            let loud = loudness_notes(&with_tables(&player, x), quality, pa, &[*k], &LOUD_LAYERS, 1);
            let n = res.len() + loud.len();
            done.lock().unwrap().push((j, merged(&res, loud), n));
        });
        let mut out: Vec<(usize, Meas, usize)> = done.into_inner().unwrap();
        out.sort_by_key(|x| x.0);
        self.renders += items.len();
        self.notes += out.iter().map(|x| x.2).sum::<usize>();
        eprintln!("  {} renders of one key: {what}, in {:.0} s", items.len(), t.elapsed().as_secs_f64());
        out.into_iter().map(|x| x.1).collect()
    }
}

struct Search<B: Measurer> {
    bench: B,
    obj: Objective,
    tables: Vec<Table>,
    smooth: f64,
    fitted: Vec<bool>,
    /// Keys whose unison is tried one at a time (their strings answer every
    /// note: a width tried on all of them at once leaks into the others).
    undamped: Vec<bool>,
}

impl<B: Measurer> Search<B> {
    fn fitted_keys(&self) -> Vec<u8> {
        (0..N).filter(|&i| self.fitted[i]).map(midi).collect()
    }

    /// Keeps the new values of a key only where its cost fell, then renders
    /// the state kept: a key's measures depend on the undamped strings'
    /// unisons, so the old render of a key put back does not describe the
    /// keyboard kept. Returns its measures at the fitted keys.
    fn verify(&mut self, old: &Values, old_meas: &Meas, new: &mut Values, label: &str) -> (Meas, usize) {
        let keys = self.fitted_keys();
        let tried = *new;
        let new_meas = self.bench.measure(new, &keys, &format!("{label}, candidate"));
        let mut kept = 0;
        for i in (0..N).filter(|&i| self.fitted[i]) {
            let moved = Table::ALL.iter().any(|&t| new[t as usize][i] != old[t as usize][i]);
            if moved && self.obj.cost(i, &new_meas) < self.obj.cost(i, old_meas) - KEEP {
                kept += 1;
            } else {
                for t in Table::ALL {
                    new[t as usize][i] = old[t as usize][i];
                }
            }
        }
        fill_gaps(new, &self.fitted, &self.tables);
        if *new == tried {
            return (new_meas, kept);
        }
        let meas = if *new == *old { old_meas.clone() } else { self.bench.measure(new, &keys, &format!("{label}, kept")) };
        (meas, kept)
    }

    /// `voicing`, `strike` and `blow` (those selected): one render per table
    /// moved on every key, the joint least squares, the verification.
    fn linear_round(&mut self, x: &Values, meas: &Meas, label: &str, sweep: bool) -> (Values, Meas, usize) {
        let lin: Vec<Table> = self.tables.iter().copied().filter(|&t| t != Table::Unison).collect();
        if lin.is_empty() {
            return (*x, meas.clone(), 0);
        }
        let keys = self.fitted_keys();
        let mut jac = Vec::new();
        for &t in &lin {
            let mut xp = *x;
            let mut h = [0.0; N];
            for i in 0..N {
                let (_, hi) = t.bounds(midi(i));
                h[i] = if x[t as usize][i] + t.step() <= hi { t.step() } else { -t.step() };
                xp[t as usize][i] = x[t as usize][i] + h[i];
            }
            let m = self.bench.measure(&xp, &keys, &format!("{label}: {} moved on every key", t.name()));
            jac.push((m, h));
        }
        let nt = lin.len();
        let mut p = Linear {
            data: vec![Vec::new(); N],
            x0: (0..N).map(|i| lin.iter().map(|&t| x[t as usize][i]).collect()).collect(),
            lo: (0..N).map(|i| lin.iter().map(|&t| t.bounds(midi(i)).0).collect()).collect(),
            hi: (0..N).map(|i| lin.iter().map(|&t| t.bounds(midi(i)).1).collect()).collect(),
            half: (0..N).map(|i| lin.iter().map(|&t| t.half(midi(i))).collect()).collect(),
            scale: lin.iter().map(|&t| t.half(60)).collect(),
            ridge: RIDGE,
            smooth: self.smooth,
        };
        for i in (0..N).filter(|&i| self.fitted[i]) {
            let k = midi(i);
            for row in &self.obj.rows[i] {
                let Some(v0) = Objective::value(meas, k, row) else { continue };
                let a: Option<Vec<f64>> = jac.iter().map(|(m, h)| Some((Objective::value(m, k, row)? - v0) / h[i])).collect();
                if let Some(a) = a {
                    p.data[i].push((row.residual(v0).clamp(-CLIP, CLIP), a));
                }
            }
        }
        if sweep {
            // What the smoothness costs, on the linearised residuals.
            for mu in [0.0, 0.5, 1.0, 2.0, 4.0, 8.0] {
                let q = Linear { smooth: mu, ..p.clone() };
                let xs = q.solve();
                let steps: Vec<String> = (0..nt)
                    .map(|t| {
                        let v: Vec<f64> = (0..N).filter(|&i| self.fitted[i]).map(|i| xs[i][t]).collect();
                        format!("{} {:.3}", lin[t].name(), step_rms(&v))
                    })
                    .collect();
                eprintln!("  smoothness {mu}: linearised cost {:.0} (from {:.0}); key-to-key step rms {}", q.predicted(&xs), q.predicted(&q.x0), steps.join(", "));
            }
        }
        let xs = p.solve();
        let mut new = *x;
        for i in (0..N).filter(|&i| self.fitted[i]) {
            for (j, &t) in lin.iter().enumerate() {
                new[t as usize][i] = on_grid(t, midi(i), x[t as usize][i] + DAMP * (xs[i][j] - x[t as usize][i]));
            }
        }
        fill_gaps(&mut new, &self.fitted, &self.tables);
        let (m, kept) = self.verify(x, meas, &mut new, label);
        (new, m, kept)
    }

    /// `unison`: trial widths, all keys at once for the damped keys, one key
    /// at a time for the undamped ones; chosen along the keyboard with the
    /// smoothness; then the verification.
    fn unison_round(&mut self, x: &Values, meas: &Meas, label: &str) -> (Values, Meas, usize) {
        if !self.tables.contains(&Table::Unison) {
            return (*x, meas.clone(), 0);
        }
        let u = Table::Unison as usize;
        let keys = self.fitted_keys();
        let damped: Vec<u8> = keys.iter().copied().filter(|&k| !self.undamped[idx(k)]).collect();
        let lone: Vec<u8> = keys.iter().copied().filter(|&k| self.undamped[idx(k)]).collect();
        // costs[i][trial]
        let mut costs = vec![[f64::NAN; UNISON_TRIALS.len()]; N];
        for (j, &w) in UNISON_TRIALS.iter().enumerate() {
            if damped.is_empty() {
                break;
            }
            let mut xp = *x;
            for i in (0..N).filter(|&i| !self.undamped[i]) {
                xp[u][i] = w;
            }
            let m = self.bench.measure(&xp, &damped, &format!("{label}: width {w:+} on every damped key"));
            for &k in &damped {
                costs[idx(k)][j] = self.obj.cost(idx(k), &m);
            }
        }
        if !lone.is_empty() {
            let items: Vec<(u8, Values)> = lone
                .iter()
                .flat_map(|&k| {
                    UNISON_TRIALS.iter().map(move |&w| {
                        let mut xp = *x;
                        xp[u][idx(k)] = w;
                        (k, xp)
                    })
                })
                .collect();
            let ms = self.bench.measure_each(&items, &format!("{label}: widths on the undamped keys"));
            for (n, m) in ms.iter().enumerate() {
                let (k, j) = (lone[n / UNISON_TRIALS.len()], n % UNISON_TRIALS.len());
                costs[idx(k)][j] = self.obj.cost(idx(k), m);
            }
        }
        let chain: Vec<(usize, Vec<(f64, f64)>)> = keys
            .iter()
            .map(|&k| {
                let i = idx(k);
                let mut c = vec![(x[u][i], self.obj.cost(i, meas))];
                c.extend(UNISON_TRIALS.iter().zip(&costs[i]).map(|(&w, &c)| (w, c + UNISON_COST * w.abs() + UNISON_GAIN)));
                (i, c)
            })
            .collect();
        let pick = chain_choice(&chain, self.smooth, Table::Unison.half(60));
        let mut new = *x;
        for (c, &j) in chain.iter().zip(&pick) {
            new[u][c.0] = c.1[j].0;
        }
        fill_gaps(&mut new, &self.fitted, &self.tables);
        let (m, kept) = self.verify(x, meas, &mut new, label);
        (new, m, kept)
    }
}

/// Root mean square of the step from one value to the next.
fn step_rms(v: &[f64]) -> f64 {
    if v.len() < 2 {
        return 0.0;
    }
    (v.windows(2).map(|w| (w[1] - w[0]).powi(2)).sum::<f64>() / (v.len() - 1) as f64).sqrt()
}

fn rms(v: &[f64]) -> f64 {
    if v.is_empty() { 0.0 } else { (v.iter().map(|x| x * x).sum::<f64>() / v.len() as f64).sqrt() }
}

/// (key, layer) pairs.
pub(crate) type Keys = HashSet<(u8, u8)>;

/// The reference's layers to fit: those asked (or mf and ff), that it
/// recorded; its recordings at them, all of them (each layer's trend is read
/// on its own keys, whatever other layers are asked); and the keys and
/// layers whose recording a louder layer holds too (equal measures:
/// Splendid's pp and mf are the same files), which give no row in the cost:
/// a note counts once. A layer left with no row of its own is not fitted
/// (nor rendered).
/// `pass` names the run in its messages ("retouch", "strike"), its option
/// `--<pass>-layers`. A layer asked twice is counted once.
pub(crate) fn choose_layers(reference: Option<&Results>, asked: &[u8], pass: &str) -> Result<(Vec<u8>, Results, Keys), String> {
    let lname = |l: u8| LAYERS.iter().find(|x| x.0 == l).map_or("?", |x| x.1);
    let mut asked = asked.to_vec();
    asked.sort();
    asked.dedup();
    let Some(r) = reference else {
        return Ok((if asked.is_empty() { vec![8, 13] } else { asked }, Results::new(), HashSet::new()));
    };
    let has = |l: u8| r.keys().any(|k| k.1 == l);
    let mut layers: Vec<u8> = if asked.is_empty() {
        [8u8, 13].into_iter().filter(|&l| has(l)).collect()
    } else {
        if let Some(&l) = asked.iter().find(|&&l| !has(l)) {
            return Err(format!("--{pass}-layers: the reference has no {} layer", lname(l)));
        }
        asked
    };
    layers.sort();
    layers.dedup();
    let all: Results = r.iter().filter(|(k, _)| layers.contains(&k.1)).map(|(k, a)| (*k, a.clone())).collect();
    let mut shared = HashSet::new();
    for (n, &l) in layers.iter().enumerate() {
        let mut dropped = Vec::new();
        for k in LOW..=HIGH {
            let Some(a) = all.get(&(k, l)) else { continue };
            if let Some(&o) = layers[n + 1..].iter().find(|&&o| all.get(&(k, o)).is_some_and(|b| b.values == a.values)) {
                dropped.push((k, o));
            }
        }
        if let Some(&(_, o)) = dropped.first() {
            eprintln!(
                "{pass}: the reference's {} and {} are the same recording at {} key{}: counted once there, as {}",
                lname(l),
                lname(o),
                dropped.len(),
                if dropped.len() > 1 { "s" } else { "" },
                lname(o)
            );
        }
        shared.extend(dropped.into_iter().map(|(k, _)| (k, l)));
    }
    layers.retain(|&l| all.keys().any(|k| k.1 == l && !shared.contains(k)));
    if layers.is_empty() {
        return Err("the reference has none of the layers to fit (mf, ff)".into());
    }
    let all = all.into_iter().filter(|(k, _)| layers.contains(&k.1)).collect();
    Ok((layers, all, shared))
}

/// The `[technician]` section of a preset, written by [`KeyTable`]'s own
/// serialisation (pairs of MIDI note and value).
///
/// [`KeyTable`]: piano_core::params::KeyTable
pub fn fragment(tech: &Technician, comment: &str) -> String {
    let table = toml::Table::try_from(tech).expect("tables serialise");
    let mut out = String::from("[technician]\n");
    for c in comment.lines() {
        let _ = writeln!(out, "# {c}");
    }
    for t in Table::ALL {
        let pairs: Vec<String> = table
            .get(t.name())
            .and_then(|v| v.as_array())
            .into_iter()
            .flatten()
            .filter_map(|p| {
                let p = p.as_array()?;
                let (k, v) = (p.first()?.as_float()?, p.get(1)?.as_float()?);
                Some(format!("[{k}, {}]", toml::Value::Float(v)))
            })
            .collect();
        if pairs.is_empty() {
            let _ = writeln!(out, "{} = []", t.name());
        } else {
            // Eight keys to a line.
            let _ = writeln!(out, "{} = [", t.name());
            for chunk in pairs.chunks(8) {
                let _ = writeln!(out, "    {},", chunk.join(", "));
            }
            out.push_str("]\n");
        }
    }
    out
}

/// One table header of a TOML text: its line, its key (the dotted parts,
/// quotes taken off) and whether it opens an array of tables (`[[…]]`).
#[derive(Debug, PartialEq)]
struct Header {
    line: usize,
    key: Vec<String>,
    array: bool,
}

/// The key of a header line, `[a . "b c"]` or `[[a.b]]` with any blank
/// before it and a comment after; None if the line is not one.
fn parse_header(line: &str) -> Option<(Vec<String>, bool)> {
    let t = line.trim_start();
    let array = t.starts_with("[[");
    let mut rest: Vec<char> = t[if array { 2 } else { 1 }..].chars().collect();
    rest.reverse();
    let mut key = Vec::new();
    let skip = |r: &mut Vec<char>| {
        while r.last().is_some_and(|c| *c == ' ' || *c == '\t') {
            r.pop();
        }
    };
    loop {
        skip(&mut rest);
        let mut part = String::new();
        match rest.pop()? {
            q @ ('"' | '\'') => loop {
                match rest.pop()? {
                    c if c == q => break,
                    '\\' if q == '"' => part.push(rest.pop()?),
                    c => part.push(c),
                }
            },
            c if c.is_ascii_alphanumeric() || c == '_' || c == '-' => {
                part.push(c);
                while rest.last().is_some_and(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-') {
                    part.push(rest.pop()?);
                }
            }
            _ => return None,
        }
        key.push(part);
        skip(&mut rest);
        match rest.pop()? {
            '.' => continue,
            ']' => {
                if array && rest.pop()? != ']' {
                    return None;
                }
                skip(&mut rest);
                return (rest.is_empty() || rest.last() == Some(&'#')).then_some((key, array));
            }
            _ => return None,
        }
    }
}

/// The table headers of a TOML text, found as a parser finds them: a line
/// that starts (after any blank) with `[` outside every string, multi-line
/// string, array or inline table of a value.
fn headers(text: &str) -> Vec<Header> {
    #[derive(Clone, Copy, PartialEq)]
    enum S {
        Code,
        Basic,
        Literal,
        MultiBasic,
        MultiLiteral,
    }
    let (mut state, mut depth, mut out) = (S::Code, 0i32, Vec::new());
    for (n, line) in text.lines().enumerate() {
        if state == S::Code && depth == 0 && line.trim_start().starts_with('[') {
            if let Some((key, array)) = parse_header(line) {
                out.push(Header { line: n, key, array });
            }
            continue;
        }
        let c: Vec<char> = line.chars().collect();
        let three = |i: usize, q: char| c.len() >= i + 3 && c[i] == q && c[i + 1] == q && c[i + 2] == q;
        let mut i = 0;
        while i < c.len() {
            match state {
                S::Code => match c[i] {
                    '#' => break,
                    '"' if three(i, '"') => {
                        state = S::MultiBasic;
                        i += 2;
                    }
                    '\'' if three(i, '\'') => {
                        state = S::MultiLiteral;
                        i += 2;
                    }
                    '"' => state = S::Basic,
                    '\'' => state = S::Literal,
                    '[' | '{' => depth += 1,
                    ']' | '}' => depth -= 1,
                    _ => {}
                },
                S::Basic => match c[i] {
                    '\\' => i += 1,
                    '"' => state = S::Code,
                    _ => {}
                },
                S::Literal => {
                    if c[i] == '\'' {
                        state = S::Code;
                    }
                }
                S::MultiBasic => {
                    if c[i] == '\\' {
                        i += 1;
                    } else if three(i, '"') {
                        // Up to two more quotes belong to the string.
                        while i + 3 < c.len() && c[i + 3] == '"' {
                            i += 1;
                        }
                        state = S::Code;
                        i += 2;
                    }
                }
                S::MultiLiteral => {
                    if three(i, '\'') {
                        while i + 3 < c.len() && c[i + 3] == '\'' {
                            i += 1;
                        }
                        state = S::Code;
                        i += 2;
                    }
                }
            }
            i += 1;
        }
        // A one-line string ends with its line (or the text is not TOML).
        if matches!(state, S::Basic | S::Literal) {
            state = S::Code;
        }
    }
    out
}

/// A preset's text with its `[technician]` section replaced by `section`
/// (appended if it has none): every other line, comments included, kept as
/// it was. The comments just before the next section stay with it.
pub fn with_section(text: &str, section: &str) -> String {
    let lines: Vec<&str> = text.lines().collect();
    let hs = headers(text);
    let mut out = String::new();
    let Some(h) = hs.iter().position(|h| !h.array && h.key == ["technician"]) else {
        out.push_str(text);
        if !text.is_empty() && !text.ends_with('\n') {
            out.push('\n');
        }
        if !text.trim().is_empty() {
            out.push('\n');
        }
        out.push_str(section);
        return out;
    };
    let start = hs[h].line;
    let end = hs.get(h + 1).map_or(lines.len(), |n| n.line);
    let mut keep = end;
    while keep > start + 1 && {
        let t = lines[keep - 1].trim();
        t.is_empty() || t.starts_with('#')
    } {
        keep -= 1;
    }
    // A blank line between the section and the comments of the next stays.
    for l in &lines[..start] {
        out.push_str(l);
        out.push('\n');
    }
    out.push_str(section);
    for l in &lines[keep..] {
        out.push_str(l);
        out.push('\n');
    }
    out
}

/// The files of a run, in its output folder.
pub(crate) struct Outputs {
    pub fragment: PathBuf,
    pub preset: PathBuf,
    pub report_json: PathBuf,
    pub report_md: PathBuf,
    isolation: PathBuf,
}

/// The fragment and the retouched preset: fixed names, whatever the input
/// preset is called.
pub const FRAGMENT: &str = "technician.toml";
pub const RETOUCHED: &str = "retouched.toml";

impl Outputs {
    /// Creates the folder; refuses one where a file would overwrite the
    /// input preset.
    pub(crate) fn new(out: &Path, input: Option<&Path>, option: &str) -> Result<Self, String> {
        std::fs::create_dir_all(out).map_err(|e| format!("{}: {e}", out.display()))?;
        let dir = out.canonicalize().map_err(|e| format!("{}: {e}", out.display()))?;
        let o = Self {
            fragment: dir.join(FRAGMENT),
            preset: dir.join(RETOUCHED),
            report_json: dir.join("report.json"),
            report_md: dir.join("report.md"),
            isolation: dir.join("isolation.json"),
        };
        if let Some(p) = input {
            let p = p.canonicalize().map_err(|e| format!("{}: {e}", p.display()))?;
            for f in [&o.fragment, &o.preset, &o.report_json, &o.report_md, &o.isolation] {
                if *f == p || f.canonicalize().is_ok_and(|g| g == p) || same_file(f, &p) {
                    return Err(format!("{option}: {} would overwrite the input preset; choose another folder", f.display()));
                }
            }
        }
        Ok(o)
    }
}

/// Two paths naming one file: a hard link (same device and inode) as well
/// as a symbolic one.
fn same_file(a: &Path, b: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if let (Ok(x), Ok(y)) = (std::fs::metadata(a), std::fs::metadata(b)) {
            return x.dev() == y.dev() && x.ino() == y.ino();
        }
    }
    #[cfg(not(unix))]
    let _ = (a, b);
    false
}

/// Writes the files, each to a new temporary file beside it then renamed
/// over it: an existing file is never truncated in place, so a file another
/// path links to (the input preset through a hard link) keeps its text. All
/// are written before any is renamed; on a failure the temporaries go.
pub(crate) fn write_all(files: &[(&Path, &[u8])]) -> Result<(), String> {
    let tmp = |p: &Path| {
        let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("out");
        p.with_file_name(format!(".{name}.{}.part", std::process::id()))
    };
    let mut written: Vec<PathBuf> = Vec::new();
    let result = (|| {
        for (p, bytes) in files {
            let t = tmp(p);
            written.push(t.clone());
            std::fs::write(&t, bytes).map_err(|e| format!("{}: {e}", t.display()))?;
        }
        for (p, _) in files {
            std::fs::rename(tmp(p), p).map_err(|e| format!("{}: {e}", p.display()))?;
        }
        Ok(())
    })();
    if result.is_err() {
        for t in &written {
            let _ = std::fs::remove_file(t);
        }
    }
    result
}

/// The paths where two models differ, as their presets would write them
/// (at most `max`).
pub(crate) fn differences(a: &PianoModel, b: &PianoModel, max: usize) -> Vec<String> {
    fn walk(a: &toml::Value, b: &toml::Value, path: &str, out: &mut Vec<String>) {
        match (a, b) {
            (toml::Value::Table(x), toml::Value::Table(y)) => {
                let mut keys: Vec<&String> = x.keys().chain(y.keys()).collect();
                keys.sort();
                keys.dedup();
                for k in keys {
                    let p = if path.is_empty() { k.clone() } else { format!("{path}.{k}") };
                    match (x.get(k), y.get(k)) {
                        (Some(u), Some(v)) => walk(u, v, &p, out),
                        _ => out.push(p),
                    }
                }
            }
            _ if a != b => out.push(path.to_string()),
            _ => {}
        }
    }
    let t = |m: &PianoModel| toml::Value::Table(toml::Table::try_from(m).expect("model serialises"));
    let mut out = Vec::new();
    walk(&t(a), &t(b), "", &mut out);
    if out.is_empty() && a != b {
        out.push("(a value the preset text cannot tell apart)".into());
    }
    out.truncate(max);
    out
}

/// The input preset's text with `section` in place of its `[technician]`,
/// checked: read back as a preset and `replay`ed (the bench's listening laid
/// over it), it must be `expected`, the model the search ended on, in every
/// parameter.
pub(crate) fn export(text: &str, section: &str, replay: impl Fn(PianoModel) -> Result<PianoModel, String>, expected: &PianoModel) -> Result<String, String> {
    let full = with_section(text, section);
    let back: PianoModel = toml::from_str(&full).map_err(|e| format!("the retouched preset does not load: {e}"))?;
    let back = replay(back)?;
    if back != *expected {
        return Err(format!("the retouched preset does not replay the model fitted (nothing written); it differs at {}", differences(&back, expected, 10).join(", ")));
    }
    Ok(full)
}

/// How far a width set on other keys leaks into a key's measures: at each
/// key, the width on that key alone against the same width on every key, in
/// floors (the largest over layers and measures), beside the width's own
/// effect on the key.
fn isolation(bench: &mut Bench, x: &Values, obj: &Objective, free: &[bool]) -> serde_json::Value {
    let u = Table::Unison as usize;
    let highest = (0..N).rev().find(|&i| !free[i]).map_or(LOW, midi);
    let mut keys: Vec<u8> = vec![48, 72, 84.min(highest)];
    keys.extend([highest + 2, 96, 103].into_iter().filter(|&k| k > highest && k <= HIGH));
    keys.sort();
    keys.dedup();
    let base = bench.measure(x, &keys, "isolation: as it is");
    let mut out = Vec::new();
    for w in [1.0, -0.9] {
        let mut all = *x;
        all[u] = [w; N];
        let m_all = bench.measure(&all, &keys, &format!("isolation: width {w:+} on every key"));
        let items: Vec<(u8, Values)> = keys
            .iter()
            .map(|&k| {
                let mut xp = *x;
                xp[u][idx(k)] = w;
                (k, xp)
            })
            .collect();
        let ones = bench.measure_each(&items, &format!("isolation: width {w:+} on one key"));
        for (&k, one) in keys.iter().zip(&ones) {
            let (mut leak, mut effect): (f64, f64) = (0.0, 0.0);
            let mut worst = String::new();
            let mut layers = bench.layers.clone();
            layers.extend(LOUD_LAYERS.iter().filter(|l| !bench.layers.contains(l)));
            for &l in &layers {
                for m in 0..NM {
                    let g = |s: &Meas| s.get(&(k, l)).and_then(|v| v[m]);
                    if let (Some(a), Some(b)) = (g(one), g(&m_all))
                        && (a - b).abs() > leak
                    {
                        leak = (a - b).abs();
                        worst = format!("{} {}", measure_name(m), LAYERS.iter().find(|x| x.0 == l).map_or("", |x| x.1));
                    }
                    if let (Some(a), Some(b)) = (g(one), g(&base)) {
                        effect = effect.max((a - b).abs());
                    }
                }
            }
            let i = idx(k);
            let cost = obj.fitted(i).then(|| (obj.cost(i, one), obj.cost(i, &m_all)));
            eprintln!(
                "  {} width {w:+}{}: leak {leak:.2} floors ({worst}), the width's own effect {effect:.2}{}",
                note_name(k),
                if k > highest { " (undamped)" } else { "" },
                cost.map_or(String::new(), |(a, b)| format!("; cost {a:.1} alone, {b:.1} with every key"))
            );
            out.push(json!({ "key": note_name(k), "width": w, "undamped": k > highest, "leak": leak, "worst": worst, "effect": effect,
                             "cost_alone": cost.map(|c| c.0), "cost_all": cost.map(|c| c.1) }));
        }
    }
    json!(out)
}

/// A line per layer for the report: the fitted keys' loudness departures
/// from the model's trend, rms and largest, before and after.
fn loudness_summary<B: Measurer>(search: &Search<B>, before: &Meas, after: &Meas) -> String {
    let mut out = String::from("| loudness at the player | rms before | rms after | largest after |\n|---|---|---|---|");
    for l in LOUD_LAYERS {
        let dev = |m: &Meas| -> Vec<(u8, f64)> {
            (0..N)
                .filter(|&i| search.fitted[i])
                .flat_map(|i| search.obj.rows[i].iter().filter(|r| r.m == LOUD && r.layer == l).filter_map(move |r| Some((midi(i), r.residual(Objective::value(m, midi(i), r)?) * LOUD_FLOOR))))
                .collect()
        };
        let (b, a) = (dev(before), dev(after));
        if a.is_empty() {
            continue;
        }
        let worst = a.iter().max_by(|x, y| x.1.abs().total_cmp(&y.1.abs())).unwrap();
        let name = LAYERS.iter().find(|x| x.0 == l).map_or("?", |x| x.1);
        let r = |v: &[(u8, f64)]| rms(&v.iter().map(|x| x.1).collect::<Vec<_>>());
        let _ = write!(out, "\n| {name} | {:.1} phon | {:.1} phon | {:+.1} at {} |", r(&b), r(&a), worst.1, note_name(worst.0));
    }
    out
}

/// "min" or "max" when `v` is at an end of what `t` can take at `midi`: the
/// grid inside the bounds ([`on_grid`]), where a value is kept.
fn at_bound(t: Table, midi: u8, v: f64) -> Option<&'static str> {
    let (lo, hi) = t.bounds(midi);
    if v <= on_grid(t, midi, lo) + 1e-9 {
        Some("min")
    } else if v >= on_grid(t, midi, hi) - 1e-9 {
        Some("max")
    } else {
        None
    }
}

/// Brings the retouched `tables` within their bounds, the others left as
/// they are: a value an older range allowed would otherwise be kept
/// wherever its key's cost did not fall. A value moved goes to the grid
/// inside the bounds ([`on_grid`]), which the preset's `f32` keeps exactly:
/// the bound itself (0.05) would read back above it. Returns the keys
/// moved, per table.
fn within_bounds(x: &mut Values, tables: &[Table]) -> Vec<(Table, Vec<String>)> {
    let mut moved = Vec::new();
    for &t in tables {
        let out: Vec<String> = (0..N)
            .filter_map(|i| {
                let (lo, hi) = t.bounds(midi(i));
                let v = x[t as usize][i];
                (v < lo || v > hi).then(|| {
                    x[t as usize][i] = on_grid(t, midi(i), v);
                    format!("{} {v:+.3}", note_name(midi(i)))
                })
            })
            .collect();
        if !out.is_empty() {
            moved.push((t, out));
        }
    }
    moved
}

#[allow(clippy::too_many_arguments)]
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
    // Before any render: where the files go, and the input's text, read once
    // (the default instrument written whole, as a preset of it would be).
    let files = Outputs::new(&opts.out, preset, "--retouch-out")?;
    let text = match preset {
        Some(p) => std::fs::read_to_string(p).map_err(|e| format!("{}: {e}", p.display()))?,
        None => piano_host::preset_toml(&PianoModel::default()),
    };
    let replay = |m: PianoModel| crate::model::with_listening(root, m);
    let read: PianoModel = toml::from_str(&text).map_err(|e| format!("the input preset: {e}"))?;
    if replay(read)? != *model {
        return Err(format!("the input preset read again is not the model loaded; it differs at {}", differences(&replay(read)?, model, 10).join(", ")).into());
    }
    let reference = if opts.target == Target::Even && opts.reference == "none" {
        None
    } else {
        let Some(pos) = sources.iter().position(|s| s.key == opts.reference) else {
            let keys: Vec<&str> = sources.iter().map(|s| s.key.as_str()).collect();
            return Err(format!("--retouch: no note set {:?}; available: {}{}", opts.reference, keys.join(", "), if opts.target == Target::Even { ", none" } else { "" }).into());
        };
        let s = &mut sources[pos];
        s.scan();
        let cache = Mutex::new(Cache::open(cache_file));
        let r = score::recordings(s, &cache, opts.threads)?;
        cache.lock().unwrap().save();
        Some(r)
    };
    let (layers, recorded, shared) = choose_layers(reference.as_ref(), &opts.layers, "retouch")?;
    let lnames: Vec<&str> = layers.iter().filter_map(|&l| LAYERS.iter().find(|x| x.0 == l).map(|x| x.1)).collect();
    let ref_meas: Meas = recorded.iter().map(|(k, a)| (*k, scaled(a))).collect();
    let mut x: Values = [[0.0; N]; 4];
    for t in Table::ALL {
        for (i, v) in x[t as usize].iter_mut().enumerate() {
            *v = t.get(&model.technician, midi(i));
        }
    }
    let x_in = x;
    for (t, out) in within_bounds(&mut x, &opts.tables) {
        eprintln!("retouch: {} brought within its bounds before the fit at {}", t.name(), out.join(", "));
    }
    let free = undamped(model, quality);
    // Calibrated on the instrument the fit starts from (its tables brought
    // within their bounds), which the first render measures too.
    let mut bench = Bench::new(with_tables(model, &x), root, quality, layers.clone(), opts.threads)?;
    eprintln!("retouch: {} ({}), layers {}, tables {}, smoothness {}", opts.reference, opts.target.name(), lnames.join(", "), opts.tables.iter().map(|t| t.name()).collect::<Vec<_>>().join(", "), opts.smooth);
    let all: Vec<u8> = (LOW..=HIGH).collect();
    let base = bench.measure(&x, &all, "the model as it is, every key");
    let obj = Objective::new(opts.target, &base, &ref_meas, &layers, &LOUD_LAYERS, &shared);
    let fitted: Vec<bool> = (0..N).map(|i| obj.fitted(i)).collect();
    let n_fit = fitted.iter().filter(|&&f| f).count();
    if n_fit == 0 {
        return Err("no key has enough measures to fit".into());
    }
    let first = obj.total(&base);
    eprintln!("retouch: {n_fit} keys fitted, cost {first:.0}");
    if opts.isolation {
        let iso = isolation(&mut bench, &x, &obj, &free);
        write_all(&[(&files.isolation, serde_json::to_string_pretty(&iso)?.as_bytes())])?;
        eprintln!("retouch: isolation check written to {} ({:.0} s)", files.isolation.display(), start.elapsed().as_secs_f64());
        return Ok(());
    }
    let mut search = Search { bench, obj, tables: opts.tables.clone(), smooth: opts.smooth, fitted, undamped: free };
    let mut meas = base.clone();
    let mut log = Vec::new();
    // The rounds of the tables asked for, the linear ones labelled by the
    // tables they fit: a round with none of its tables is not run.
    let linear: Vec<&str> = opts.tables.iter().filter(|&&t| t != Table::Unison).map(|t| t.name()).collect();
    let unison = opts.tables.contains(&Table::Unison);
    let mut steps: Vec<(String, bool)> = Vec::new();
    if !linear.is_empty() {
        steps.push((format!("{} (1)", linear.join(", ")), true));
    }
    if unison {
        steps.push(("unison".into(), false));
    }
    if !linear.is_empty() {
        steps.push((format!("{} (2)", linear.join(", ")), true));
    }
    for (n, (label, linear)) in steps.iter().enumerate() {
        let (label, linear) = (label.as_str(), *linear);
        let (nx, nm, kept) = if linear { search.linear_round(&x, &meas, label, n == 0) } else { search.unison_round(&x, &meas, label) };
        x = nx;
        meas = nm;
        let c = search.obj.total(&meas);
        eprintln!("retouch: {label}: {kept} keys moved; cost {c:.0}");
        log.push(json!({ "round": label, "keys_moved": kept, "cost": c }));
    }
    // The last round's measures are those of the state kept, rendered.
    let after = meas;
    let last = search.obj.total(&after);
    if let Some(t) = Table::ALL.into_iter().find(|t| !opts.tables.contains(t) && x[*t as usize] != x_in[*t as usize]) {
        return Err(format!("internal: the {} table, not retouched, changed", t.name()).into());
    }
    eprintln!("retouch: cost {first:.0} -> {last:.0} ({} renders, {} notes, {:.0} s)", search.bench.renders, search.bench.notes, start.elapsed().as_secs_f64());

    // The files.
    let tech = technician(&model.technician, &x);
    let comment = format!(
        "Retouches fitted by unsampled-piano-compare --retouch {} --retouch-target {} (layers {}, smoothness {}): the\n\
         keys' departures from the keyboard's trend {} on the measures. Fitted, not measured: judge them by ear\n\
         (docs/compare_tool.md, \"Retouching key by key\").",
        opts.reference,
        opts.target.name(),
        lnames.join(", "),
        opts.smooth,
        if opts.target == Target::Match { format!("brought towards {}'s", opts.reference) } else { "flattened".to_string() },
    );
    let section = fragment(&tech, &comment);
    let back: PianoModel = toml::from_str(&section).map_err(|e| format!("{FRAGMENT} does not load back: {e}"))?;
    if back.technician != tech {
        return Err(format!("{FRAGMENT} does not read back as the tables found").into());
    }
    let full = export(&text, &section, replay, &search.bench.model(&x))?;

    let lname = |l: u8| LAYERS.iter().find(|x| x.0 == l).map_or("?", |x| x.1);
    let mut keys_json = Vec::new();
    let mut summary: Vec<(u8, f64, f64, f64, Vec<String>)> = Vec::new(); // key, size, before, after, bounds
    for i in 0..N {
        let k = midi(i);
        let fit = search.fitted[i];
        let tables: serde_json::Map<String, serde_json::Value> = Table::ALL.iter().map(|&t| (t.name().to_string(), json!(x[t as usize][i]))).collect();
        let bounds: Vec<String> = Table::ALL
            .iter()
            .filter(|t| search.tables.contains(t) && x[**t as usize][i] != x_in[**t as usize][i])
            .filter_map(|&t| at_bound(t, k, x[t as usize][i]).map(|end| format!("{} {end}", t.name())))
            .collect();
        let size = Table::ALL.iter().map(|&t| (x[t as usize][i] - x_in[t as usize][i]).abs() / t.half(k)).fold(0.0, f64::max);
        let mut j = json!({ "key": note_name(k), "midi": k, "fitted": fit, "interpolated": !fit, "tables": tables, "bounds": bounds });
        if fit {
            let (b, a) = (search.obj.cost(i, &base), search.obj.cost(i, &after));
            j["cost_before"] = json!(b);
            j["cost_after"] = json!(a);
            let rows: Vec<serde_json::Value> = search.obj.rows[i]
                .iter()
                .map(|row| {
                    let v = |m: &Meas| Objective::value(m, k, row);
                    json!({
                        "measure": measure_name(row.m), "layer": lname(row.layer),
                        "before": v(&base).map(|x| unscaled(row.m, x)), "after": v(&after).map(|x| unscaled(row.m, x)),
                        "target": unscaled(row.m, row.aim()),
                        "residual_before": v(&base).map(|x| row.residual(x)), "residual_after": v(&after).map(|x| row.residual(x)),
                    })
                })
                .collect();
            j["measures"] = rows.into();
            summary.push((k, size, b, a, bounds.clone()));
        } else {
            summary.push((k, size, f64::NAN, f64::NAN, bounds.clone()));
        }
        keys_json.push(j);
    }
    let fitted_idx: Vec<usize> = (0..N).filter(|&i| search.fitted[i]).collect();
    let stats: serde_json::Map<String, serde_json::Value> = Table::ALL
        .iter()
        .map(|&t| {
            let all: Vec<f64> = x[t as usize].to_vec();
            let fv: Vec<f64> = fitted_idx.iter().map(|&i| x[t as usize][i]).collect();
            let (lo, hi) = all.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), &v| (a.min(v), b.max(v)));
            (t.name().to_string(), json!({ "rms": rms(&all), "min": lo, "max": hi, "step_rms_fitted": step_rms(&fv) }))
        })
        .collect();
    let improved = summary.iter().filter(|s| s.2.is_finite() && s.3 < s.2 - KEEP).count();
    let report = json!({
        "reference": opts.reference, "target": opts.target.name(), "layers": lnames,
        "tables_fitted": opts.tables.iter().map(|t| t.name()).collect::<Vec<_>>(),
        "smoothness": opts.smooth, "measures": (0..NM).map(measure_name).collect::<Vec<_>>(),
        "loudness": { "floor_phons": LOUD_FLOOR, "window_s": LOUD_WINDOW, "layers": LOUD_LAYERS.map(lname), "calibration_db_spl": CALIBRATION_SPL, "pa_per_unit": search.bench.pa },
        "measure_version": measure::VERSION,
        "keys_fitted": n_fit, "keys_interpolated": N - n_fit, "keys_improved": improved,
        "cost_before": first, "cost_after": last, "rounds": log, "tables": stats,
        "renders": search.bench.renders, "notes_rendered": search.bench.notes, "seconds": start.elapsed().as_secs_f64(),
        "keys": keys_json,
    });
    let report_json = serde_json::to_string_pretty(&report)?;

    // The summary for a reader.
    let mut md = String::new();
    let _ = writeln!(md, "# Technician's retouches: {} ({})\n", opts.reference, opts.target.name());
    let _ = writeln!(
        md,
        "{} keys were fitted on the {} layer{} of {}; {} keys the reference lacks took the values between their fitted neighbours. \
         The cost (the keys' departures from their trend, {}, in floors of each measure squared) went from {first:.0} to {last:.0}; \
         {improved} of the {n_fit} fitted keys improved.\n",
        n_fit,
        lnames.join(" and "),
        if lnames.len() > 1 { "s" } else { "" },
        if opts.target == Target::Match { opts.reference.as_str() } else { "the model" },
        N - n_fit,
        if opts.target == Target::Match { "against the reference's own" } else { "flattened" },
    );
    let _ = writeln!(md, "These values are fitted on measures, not measured on a piano: listen to the preset before keeping them. Whatever the reference, each key's loudness at the player (ISO 532-1, pp, mf and ff, floor {LOUD_FLOOR} phon) is held to the model's own trend, as a technician evens a piano by ear: no key is aimed at a recording's loudness (most sets are normalised and keep no level). A match copies the reference's microphones and quirks too.\n");
    let _ = writeln!(md, "{}\n", loudness_summary(&search, &base, &after));
    let _ = writeln!(md, "| table | rms | min | max | key-to-key step (rms, fitted keys) |\n|---|---|---|---|---|");
    for t in Table::ALL {
        let s = &stats[t.name()];
        let _ = writeln!(md, "| {} | {:.3} | {:+.3} | {:+.3} | {:.3} |", t.name(), s["rms"].as_f64().unwrap_or(0.0), s["min"].as_f64().unwrap_or(0.0), s["max"].as_f64().unwrap_or(0.0), s["step_rms_fitted"].as_f64().unwrap_or(0.0));
    }
    let _ = writeln!(md, "\n## The ten largest retouches\n\n| key | voicing | unison | strike | blow | cost before | after | at a bound |\n|---|---|---|---|---|---|---|---|");
    let mut by_size: Vec<&(u8, f64, f64, f64, Vec<String>)> = summary.iter().filter(|s| s.1 > 0.0).collect();
    by_size.sort_by(|a, b| b.1.total_cmp(&a.1));
    for s in by_size.iter().take(10) {
        let i = idx(s.0);
        let c = |v: f64| if v.is_finite() { format!("{v:.1}") } else { "(interpolated)".into() };
        let _ = writeln!(
            md,
            "| {} | {:+.3} | {:+.3} | {:+.3} | {:+.3} | {} | {} | {} |",
            note_name(s.0),
            x[0][i],
            x[1][i],
            x[2][i],
            x[3][i],
            c(s.2),
            c(s.3),
            s.4.join(", ")
        );
    }
    let worse: Vec<String> = summary.iter().filter(|s| s.2.is_finite() && s.3 >= s.2 - KEEP).map(|s| format!("{} ({:.1} -> {:.1})", note_name(s.0), s.2, s.3)).collect();
    let _ = writeln!(md, "\n## Keys that could not be improved\n\n{}", if worse.is_empty() { "None.".to_string() } else { worse.join(", ") });
    let _ = writeln!(md, "\nFiles: `{FRAGMENT}` (the `[technician]` section alone), `{RETOUCHED}` (the input preset with it, every other line kept), `report.json` (every key's values, costs and measures).");
    // Everything checked: the files, together.
    write_all(&[
        (&files.fragment, section.as_bytes()),
        (&files.preset, full.as_bytes()),
        (&files.report_json, report_json.as_bytes()),
        (&files.report_md, md.as_bytes()),
    ])?;
    eprintln!("retouch: written to {}", opts.out.display());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A synthetic keyboard: every key has `rows` residuals that a known
    /// retouch `truth` zeroes, linear in the tables.
    fn problem(truth: &[Vec<f64>], fitted: &[bool], smooth: f64) -> Linear {
        let n = truth.len();
        let nt = truth[0].len();
        let mut data = vec![Vec::new(); n];
        for k in 0..n {
            if !fitted[k] {
                continue;
            }
            for r in 0..8 {
                let a: Vec<f64> = (0..nt).map(|t| ((r * 7 + t * 3 + k) % 5) as f64 - 2.0 + if r % nt == t { 4.0 } else { 0.0 }).collect();
                let c = -a.iter().zip(&truth[k]).map(|(a, x)| a * x).sum::<f64>();
                data[k].push((c, a));
            }
        }
        Linear {
            data,
            x0: vec![vec![0.0; nt]; n],
            lo: vec![vec![-0.5; nt]; n],
            hi: vec![vec![1.0; nt]; n],
            half: vec![vec![0.75; nt]; n],
            scale: vec![0.75; nt],
            ridge: 0.0,
            smooth,
        }
    }

    #[test]
    fn the_solver_recovers_known_retouches() {
        let truth: Vec<Vec<f64>> = (0..12).map(|k| vec![0.1 * (k % 4) as f64, -0.2 + 0.03 * k as f64, 0.05]).collect();
        let x = problem(&truth, &[true; 12], 0.0).solve();
        for (a, b) in x.iter().flatten().zip(truth.iter().flatten()) {
            assert!((a - b).abs() < 1e-6, "{a} against {b}");
        }
    }

    #[test]
    fn the_solver_keeps_the_bounds() {
        let truth: Vec<Vec<f64>> = (0..6).map(|k| vec![if k % 2 == 0 { 3.0 } else { -2.0 }]).collect();
        let mut p = problem(&truth, &[true; 6], 0.0);
        p.ridge = RIDGE;
        let x = p.solve();
        assert!(x.iter().flatten().all(|&v| (-0.5..=1.0).contains(&v)));
        assert_eq!(x[0][0], 1.0);
        assert_eq!(x[1][0], -0.5);
    }

    #[test]
    fn a_gap_gets_the_mean_of_its_neighbours() {
        let truth: Vec<Vec<f64>> = (0..7).map(|k| vec![0.1 * k as f64]).collect();
        let mut fitted = [true; 7];
        fitted[3] = false;
        let mut p = problem(&truth, &fitted, 0.5);
        p.ridge = RIDGE;
        let x = p.solve();
        assert!((x[3][0] - 0.5 * (x[2][0] + x[4][0])).abs() < 1e-9, "{x:?}");
        // Without smoothness the gap is filled afterwards, the same way.
        let mut v: Values = [[0.0; N]; 4];
        let mut f = [true; N];
        v[0][10] = 0.2;
        v[0][12] = 0.4;
        f[11] = false;
        fill_gaps(&mut v, &f, &Table::ALL);
        assert!((v[0][11] - 0.3).abs() <= QUANTUM, "{}", v[0][11]);
        // Beyond the last fitted key: its value, within the bounds.
        let mut f = [false; N];
        f[40] = true;
        v[Table::Strike as usize][40] = 2.5;
        fill_gaps(&mut v, &f, &Table::ALL);
        assert_eq!(v[Table::Strike as usize][0], 2.0);
        assert_eq!(v[Table::Strike as usize][87], 2.0);
    }

    #[test]
    fn smoothness_damps_a_zigzag() {
        let truth: Vec<Vec<f64>> = (0..20).map(|k| vec![if k % 2 == 0 { 0.6 } else { -0.3 }]).collect();
        let rough = problem(&truth, &[true; 20], 0.0).solve();
        let smooth = problem(&truth, &[true; 20], 50.0).solve();
        let col = |x: &[Vec<f64>]| x.iter().map(|r| r[0]).collect::<Vec<_>>();
        assert!(step_rms(&col(&smooth)) < 0.5 * step_rms(&col(&rough)), "{} against {}", step_rms(&col(&smooth)), step_rms(&col(&rough)));
        // The mean retouch survives.
        let mean = |v: Vec<f64>| v.iter().sum::<f64>() / v.len() as f64;
        assert!((mean(col(&smooth)) - 0.15).abs() < 0.05);
    }

    #[test]
    fn the_chain_choice_trades_cost_against_steps() {
        // Alternate keys gain a little from +1: alone they take it, with a
        // strong smoothness none does.
        let keys: Vec<(usize, Vec<(f64, f64)>)> = (0..6).map(|k| (k, vec![(0.0, 1.0), (1.0, if k % 2 == 0 { 0.5 } else { 1.5 })])).collect();
        let free = chain_choice(&keys, 0.0, 1.0);
        assert_eq!(free, vec![1, 0, 1, 0, 1, 0]);
        let tied = chain_choice(&keys, 10.0, 1.0);
        assert!(tied.iter().all(|&j| j == tied[0]));
    }

    #[test]
    fn the_trend_leaves_the_key_out() {
        let flat: BTreeMap<u8, f64> = (21..=60).map(|k| (k, 2.5)).collect();
        assert!(trend(&flat).iter().all(|(k, t)| (t - flat[k]).abs() < 1e-12));
        // A key standing out: its trend is its neighbours', so all of the
        // step is its residual, and the neighbours' trends barely move.
        let mut odd = flat.clone();
        odd.insert(40, 10.0);
        let t = trend(&odd);
        assert_eq!(t[&40], 2.5);
        assert_eq!(t[&41], 2.5);
        // A lone key has no neighbour: no residual.
        let one: BTreeMap<u8, f64> = [(30, 1.0), (50, 4.0)].into_iter().collect();
        assert_eq!(trend(&one)[&30], 1.0);
    }

    #[test]
    fn a_constant_has_no_residual() {
        let mut model = Meas::new();
        let mut reference = Meas::new();
        for k in LOW..=HIGH {
            for l in [8u8, 13] {
                model.insert((k, l), [Some(1.5); NM]);
                reference.insert((k, l), [Some(-3.0); NM]);
            }
        }
        let obj = Objective::new(Target::Match, &model, &reference, &[8, 13], &[8, 13], &HashSet::new());
        assert!((0..N).all(|i| obj.fitted(i)));
        assert!(obj.total(&model).abs() < 1e-12);
        // A measure the model loses counts at the clip.
        let mut lost = model.clone();
        lost.get_mut(&(60, 8)).unwrap()[0] = None;
        assert!((obj.cost(idx(60), &lost) - CLIP * CLIP).abs() < 1e-12);
        // Keys the reference lacks have no rows; with `even` they do.
        reference.retain(|k, _| k.0 % 3 == 0);
        let obj = Objective::new(Target::Match, &model, &reference, &[8, 13], &[8, 13], &HashSet::new());
        assert!(!obj.fitted(idx(61)) && obj.fitted(idx(60)));
        assert!((0..N).all(|i| Objective::new(Target::Even, &model, &Meas::new(), &[8, 13], &[8, 13], &HashSet::new()).fitted(i)));
    }

    #[test]
    fn the_player_hears_no_recording_chain() {
        let mut m = PianoModel::default();
        m.eq.enabled = 1.0;
        let p = without_recording_chain(m);
        assert!(!p.eq.is_on());
        // Nothing else moves.
        assert_eq!(PianoModel { eq: m.eq, ..p }, m);
    }

    #[test]
    fn an_older_preset_s_values_are_brought_within_the_bounds_retouched() {
        let mut x: Values = [[0.0; N]; 4];
        x[Table::Blow as usize][idx(65)] = 0.125;
        x[Table::Blow as usize][idx(66)] = -0.02;
        x[Table::Voicing as usize][idx(65)] = 1.5;
        let moved = within_bounds(&mut x, &[Table::Blow]);
        assert_eq!(moved.len(), 1);
        assert_eq!(moved[0].1, vec!["F4 +0.125".to_string()]);
        let v = x[Table::Blow as usize][idx(65)];
        let hi = Table::Blow.bounds(65).1;
        assert!(v <= hi && v > hi - QUANTUM, "{v}");
        // The preset keeps it in f32: it must read back within the bound.
        assert_eq!(f64::from(v as f32), v);
        assert_eq!(x[Table::Blow as usize][idx(66)], -0.02);
        // A table not retouched is left as it is.
        assert_eq!(x[Table::Voicing as usize][idx(65)], 1.5);
        // The value moved is at the end of the range the report names.
        assert_eq!(at_bound(Table::Blow, 65, v), Some("max"));
        assert_eq!(at_bound(Table::Blow, 65, -v), Some("min"));
        assert_eq!(at_bound(Table::Blow, 65, 0.02), None);
    }

    #[test]
    fn the_loudness_is_held_to_the_model_s_own_trend() {
        // The model: every measure flat, the loudness zigzagging by ±1 floor
        // at pp, mf and ff; the reference has no loudness (normalised).
        let mut model = Meas::new();
        let mut reference = Meas::new();
        for k in LOW..=HIGH {
            for l in [4u8, 8, 13] {
                let mut v = [Some(0.5); NM];
                v[LOUD] = Some(80.0 + if k % 2 == 0 { 1.0 } else { -1.0 });
                model.insert((k, l), v);
            }
            for l in [8u8, 13] {
                let mut v = [Some(0.5); NM];
                v[LOUD] = None;
                reference.insert((k, l), v);
            }
        }
        let obj = Objective::new(Target::Match, &model, &reference, &[8, 13], &LOUD_LAYERS, &HashSet::new());
        // Each key's loudness rows aim at its neighbours' median, at every
        // loudness layer, whatever the reference lacks: around C4 (81), the
        // ten keys within five are six odd ones (79) and four even (81).
        let i = idx(60);
        let loud: Vec<&Row> = obj.rows[i].iter().filter(|r| r.m == LOUD).collect();
        assert_eq!(loud.len(), 3);
        assert!(loud.iter().all(|r| r.offset == 0.0 && (r.aim() - 79.0).abs() < 1e-12));
        assert!((obj.cost(i, &model) - 3.0 * 2.0f64.powi(2)).abs() < 1e-12);
        // The loudness alone does not make a key fitted.
        reference.retain(|k, _| k.0 != 61);
        let obj = Objective::new(Target::Match, &model, &reference, &[8, 13], &LOUD_LAYERS, &HashSet::new());
        assert!(!obj.fitted(idx(61)) && obj.fitted(idx(60)));
    }

    #[test]
    fn the_fragment_reads_back_through_the_key_tables() {
        let mut x: Values = [[0.0; N]; 4];
        x[0][60 - 21] = quantise(0.3141);
        x[1][30 - 21] = quantise(-0.9);
        x[2][100 - 21] = quantise(0.12);
        x[3][21 - 21] = quantise(-0.15);
        let tech = technician(&Technician::NONE, &x);
        let text = fragment(&tech, "a comment\non two lines");
        assert!(text.starts_with("[technician]\n# a comment\n# on two lines\n"), "{text}");
        let back: PianoModel = toml::from_str(&text).unwrap();
        assert_eq!(back.technician, tech);
        for t in Table::ALL {
            for (i, &v) in x[t as usize].iter().enumerate() {
                assert_eq!(t.get(&back.technician, midi(i)), v);
            }
        }
    }

    #[test]
    fn the_preset_keeps_everything_outside_its_technician_section() {
        let tech = {
            let mut x: Values = [[0.0; N]; 4];
            x[0][10] = 0.25;
            technician(&Technician::NONE, &x)
        };
        let section = fragment(&tech, "new");
        let text = "# A preset\n[hammer]\n# the felt\nq0 = 1.0 # comment\n\n[technician]\nvoicing = [\n[30, 0.5],\n]\nblow = [[40, 0.1]]\n\n# The damper, next\n[damper]\nhighest_note = 86\n";
        let out = with_section(text, &section);
        assert!(out.starts_with("# A preset\n[hammer]\n# the felt\nq0 = 1.0 # comment\n\n[technician]\n# new\n"), "{out}");
        assert!(out.ends_with("\n# The damper, next\n[damper]\nhighest_note = 86\n"), "{out}");
        assert!(!out.contains("[30, 0.5]") && !out.contains("[40, 0.1]"));
        let back: toml::Table = out.parse().unwrap();
        assert_eq!(back["damper"]["highest_note"].as_integer(), Some(86));
        // None yet: appended, the text untouched before it.
        let plain = "[hammer]\nq0 = 1.0";
        let out = with_section(plain, &section);
        assert!(out.starts_with("[hammer]\nq0 = 1.0\n\n[technician]\n"), "{out}");
        let m: PianoModel = toml::from_str(&out).unwrap();
        assert_eq!(m.technician, tech);
    }

    fn recording(v: f64) -> measure::Analysis {
        measure::Analysis { values: vec![Some(v); measure::DEFS.len()], ..Default::default() }
    }

    #[test]
    fn duplicate_layers_are_fitted_once() {
        let mut r = Results::new();
        for k in [40u8, 60] {
            r.insert((k, 4), recording(k as f64));
            r.insert((k, 8), recording(k as f64));
            r.insert((k, 13), recording(1.0));
        }
        assert_eq!(choose_layers(Some(&r), &[], "retouch").unwrap().0, vec![8, 13]);
        let (layers, kept, shared) = choose_layers(Some(&r), &[4, 8, 13], "retouch").unwrap();
        assert_eq!(layers, vec![8, 13]);
        assert!(!kept.keys().any(|k| k.1 == 4));
        assert!(shared.contains(&(40, 4)) && shared.contains(&(60, 4)));
        assert!(choose_layers(Some(&r), &[4], "retouch").is_ok());
        r.retain(|k, _| k.1 != 13);
        assert_eq!(choose_layers(Some(&r), &[], "retouch").unwrap().0, vec![8]);
    }

    #[test]
    fn a_layer_shared_at_one_key_keeps_its_other_keys() {
        // The review's case: mf at 60 and 61, ff at 60 and 62, the same
        // recording at 60.
        let mut r = Results::new();
        r.insert((60, 8), recording(5.0));
        r.insert((61, 8), recording(6.0));
        r.insert((60, 13), recording(5.0));
        r.insert((62, 13), recording(7.0));
        let (layers, kept, shared) = choose_layers(Some(&r), &[], "retouch").unwrap();
        assert_eq!(layers, vec![8, 13]);
        assert_eq!(kept.len(), 4);
        assert_eq!(shared, HashSet::from([(60, 8)]));
    }

    #[test]
    fn a_key_s_target_does_not_depend_on_the_other_layers_asked() {
        // The review's case: B3 and C#4 the same recording in mf and ff, C4
        // in mf only, D4 in ff only. C4's mf target is read on its mf
        // neighbours, with or without ff.
        let mut r = Results::new();
        for (k, v) in [(59u8, 2.0), (61, 3.0)] {
            r.insert((k, 8), recording(v));
            r.insert((k, 13), recording(v));
        }
        r.insert((60, 8), recording(9.0));
        r.insert((62, 13), recording(5.0));
        let model: Meas = (LOW..=HIGH).flat_map(|k| [8u8, 13].map(|l| ((k, l), [Some(1.0); NM]))).collect();
        let objective = |asked: &[u8]| {
            let (layers, rec, shared) = choose_layers(Some(&r), asked, "retouch").unwrap();
            let reference: Meas = rec.iter().map(|(k, a)| (*k, scaled(a))).collect();
            (layers.clone(), Objective::new(Target::Match, &model, &reference, &layers, &[], &shared))
        };
        let (l1, alone) = objective(&[8]);
        let (l2, both) = objective(&[8, 13]);
        assert_eq!((l1, l2), (vec![8], vec![8, 13]));
        let c4 = |o: &Objective| o.rows[idx(60)].iter().filter(|r| r.layer == 8).map(|r| (r.m, r.aim())).collect::<Vec<_>>();
        assert!(!c4(&alone).is_empty());
        assert_eq!(c4(&alone), c4(&both));
        // The shared notes count once: in ff, not in mf, when both are asked.
        for k in [59u8, 61] {
            assert!(both.rows[idx(k)].iter().all(|r| r.layer == 13), "{}", note_name(k));
            assert!(alone.rows[idx(k)].iter().all(|r| r.layer == 8));
        }
    }

    #[test]
    fn the_strings_free_of_dampers_are_those_the_engine_builds() {
        let mut m = PianoModel::default();
        m.damper.highest_note = 86;
        assert!(undamped(&m, Quality::Full).iter().enumerate().all(|(i, &f)| f == (midi(i) > 86)));
        // The resonance control moves the dampers' top down to 82.
        m.macros.resonance = 1.0;
        let top = m.with_macros().damper.highest_note;
        assert_eq!(top, 82);
        let free = undamped(&m, Quality::Full);
        assert!((83..=86).all(|k| free[idx(k)]));
        assert!(!free[idx(82)]);
    }

    /// A synthetic keyboard: each measure linear (and for the unison
    /// quadratic) in the key's own tables, around an uneven base; the
    /// undamped keys' unison widths spill into every other key's measures.
    struct Synthetic {
        layers: Vec<u8>,
        free: Vec<bool>,
        leak: f64,
    }

    impl Synthetic {
        fn values(&self, x: &Values, k: u8) -> [Option<f64>; NM] {
            let i = idx(k);
            let spill: f64 = (0..N).filter(|&j| self.free[j] && j != i).map(|j| x[1][j]).sum::<f64>() * self.leak;
            std::array::from_fn(|m| {
                let odd = ((m % 3) as f64 - 1.0) * if i.is_multiple_of(2) { 2.0 } else { -2.0 };
                let base = ((i * 7 + m * 3) % 5) as f64 * 0.6 + odd;
                Some(base + (1.0 + m as f64 * 0.3) * x[0][i] + 2.0 * ((m % 3) as f64 - 1.0) * x[1][i] + 0.5 * (x[1][i] - 0.3).powi(2) + 10.0 * x[2][i] * (m % 2) as f64 - 4.0 * x[3][i] + spill)
            })
        }
    }

    impl Measurer for Synthetic {
        fn measure(&mut self, x: &Values, keys: &[u8], _: &str) -> Meas {
            keys.iter().flat_map(|&k| self.layers.iter().map(move |&l| (k, l))).map(|(k, l)| ((k, l), self.values(x, k))).collect()
        }

        fn measure_each(&mut self, items: &[(u8, Values)], what: &str) -> Vec<Meas> {
            items.iter().map(|(k, x)| self.measure(x, &[*k], what)).collect()
        }
    }

    fn synthetic_search(tables: Vec<Table>, fitted_keys: &[u8], leak: f64, x: &Values) -> (Search<Synthetic>, Meas) {
        let free: Vec<bool> = (0..N).map(|i| midi(i) > 100).collect();
        let mut bench = Synthetic { layers: vec![8, 13], free: free.clone(), leak };
        let all: Vec<u8> = (LOW..=HIGH).collect();
        let base = bench.measure(x, &all, "");
        let mut obj = Objective::new(Target::Even, &base, &Meas::new(), &[8, 13], &[], &HashSet::new());
        for (i, r) in obj.rows.iter_mut().enumerate() {
            if !fitted_keys.contains(&midi(i)) {
                r.clear();
            }
        }
        let fitted = (0..N).map(|i| obj.fitted(i)).collect();
        (Search { bench, obj, tables, smooth: 0.0, fitted, undamped: free }, base)
    }

    #[test]
    fn a_table_not_retouched_comes_out_as_it_came_in() {
        // The review's case: blow alone, the reference at 59 and 61, and a
        // voicing set by hand at 60, between them.
        let mut x: Values = [[0.0; N]; 4];
        x[0][idx(60)] = 0.25;
        x[0][idx(30)] = -0.1;
        let (mut search, base) = synthetic_search(vec![Table::Blow], &[59, 61], 0.0, &x);
        let (new, _, _) = search.linear_round(&x, &base, "test", false);
        assert_eq!(new[0], x[0]);
        assert_eq!(new[1], x[1]);
        assert_eq!(new[2], x[2]);
        assert!(new[3][idx(59)] != 0.0 || new[3][idx(61)] != 0.0);
        assert!((new[3][idx(60)] - 0.5 * (new[3][idx(59)] + new[3][idx(61)])).abs() <= QUANTUM);
        let mut v = x;
        fill_gaps(&mut v, &search.fitted, &[Table::Blow]);
        assert_eq!(v[0], x[0]);
    }

    #[test]
    fn a_round_returns_the_measures_of_the_keyboard_it_keeps() {
        // The undamped keys' widths leak into every key: the measures a
        // round hands on must be those of its kept state, not a mix of two
        // renders. Fitted: every key; the even target, so that some keys
        // gain from a width and others lose.
        let keys: Vec<u8> = (LOW..=HIGH).collect();
        let x: Values = [[0.0; N]; 4];
        let (mut search, base) = synthetic_search(vec![Table::Unison], &keys, 0.4, &x);
        // An undamped key whose width helps it (kept), and a damped one whose
        // width hurts it (put back): the one put back still hears the other.
        let mut new = x;
        new[1][idx(105)] = -1.0;
        new[1][idx(60)] = -1.0;
        let (m, kept) = search.verify(&x, &base, &mut new, "test");
        assert_eq!((kept, new[1][idx(105)], new[1][idx(60)]), (1, -1.0, 0.0));
        let fresh = search.bench.measure(&new, &search.fitted_keys(), "");
        assert_ne!(m.get(&(60, 8)), base.get(&(60, 8)), "the key put back is not as it was");
        for k in search.fitted_keys() {
            for l in [8u8, 13] {
                assert_eq!(m.get(&(k, l)), fresh.get(&(k, l)), "{}", note_name(k));
            }
        }
        // A whole round, the same.
        let (new, meas, _) = search.unison_round(&x, &base, "test");
        let fresh = search.bench.measure(&new, &search.fitted_keys(), "");
        assert!(search.fitted_keys().iter().all(|&k| meas.get(&(k, 8)) == fresh.get(&(k, 8))));
        let (new, meas, _) = search.linear_round(&new, &meas, "test", false);
        let fresh = search.bench.measure(&new, &search.fitted_keys(), "");
        assert!(search.fitted_keys().iter().all(|&k| meas.get(&(k, 8)) == fresh.get(&(k, 8))));
    }

    #[test]
    fn known_retouches_are_recovered_on_a_synthetic_keyboard() {
        // The base made of a known voicing's effect: the search finds it back.
        let keys: Vec<u8> = (LOW..=HIGH).collect();
        let mut x: Values = [[0.0; N]; 4];
        for i in (0..N).step_by(3) {
            x[0][i] = 0.3;
        }
        let (mut search, base) = synthetic_search(vec![Table::Voicing], &keys, 0.0, &x);
        let before = search.obj.total(&base);
        let (new, meas, _) = search.linear_round(&x, &base, "test", false);
        assert!(search.obj.total(&meas) < before);
        assert!(new[0].iter().all(|&v| (-0.5..=1.0).contains(&v)));
    }

    fn scratch(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("piano-retouch-test-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn the_output_never_overwrites_the_input() {
        // The review's case: a preset named technician.toml, its own folder
        // as the output.
        let d = scratch("paths");
        let input = d.join(FRAGMENT);
        std::fs::write(&input, "[tuning]\na4 = 442.0\n").unwrap();
        assert!(Outputs::new(&d, Some(&input), "--retouch-out").is_err());
        let input2 = d.join(RETOUCHED);
        std::fs::write(&input2, "").unwrap();
        assert!(Outputs::new(&d.join("."), Some(&input2), "--retouch-out").is_err());
        // Elsewhere, any name: two files that never share one.
        let out = d.join("out");
        let o = Outputs::new(&out, Some(&input), "--retouch-out").unwrap();
        assert_ne!(o.fragment, o.preset);
        assert_eq!(std::fs::read_to_string(&input).unwrap(), "[tuning]\na4 = 442.0\n");
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn a_hard_link_to_the_input_is_refused_and_never_written_through() {
        // The review's case: the output folder's technician.toml is a hard
        // link to the input preset.
        let d = scratch("links");
        let input = d.join("concert.toml");
        std::fs::write(&input, "[tuning]\na4 = 442.0\n").unwrap();
        let out = d.join("out");
        std::fs::create_dir_all(&out).unwrap();
        std::fs::hard_link(&input, out.join(FRAGMENT)).unwrap();
        let err = Outputs::new(&out, Some(&input), "--retouch-out").err().expect("refused");
        assert!(err.contains("overwrite the input"), "{err}");
        assert_eq!(std::fs::read_to_string(&input).unwrap(), "[tuning]\na4 = 442.0\n");
        // Writing over a file that a third path links to: replaced as a
        // directory entry, the other file untouched, no temporary left.
        let third = d.join("third.toml");
        std::fs::write(&third, "kept\n").unwrap();
        let target = out.join("report.md");
        std::fs::hard_link(&third, &target).unwrap();
        write_all(&[(&target, b"new\n"), (&out.join("report.json"), b"{}")]).unwrap();
        assert_eq!(std::fs::read_to_string(&third).unwrap(), "kept\n");
        assert_eq!(std::fs::read_to_string(&target).unwrap(), "new\n");
        assert!(std::fs::read_dir(&out).unwrap().flatten().all(|e| !e.file_name().to_string_lossy().ends_with(".part")));
        // A failure (a folder that does not exist) leaves no temporary.
        let missing = d.join("nowhere").join("x.toml");
        assert!(write_all(&[(&out.join("a.json"), b"1"), (&missing, b"2")]).is_err());
        assert!(std::fs::read_dir(&out).unwrap().flatten().all(|e| !e.file_name().to_string_lossy().ends_with(".part")));
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn the_sections_after_the_technician_survive() {
        let tech = {
            let mut x: Values = [[0.0; N]; 4];
            x[3][40] = 0.0625;
            technician(&Technician::NONE, &x)
        };
        let section = fragment(&tech, "new");
        // An indented header right after the tables.
        let text = "[technician]\nvoicing = [[60, 0.25]]\n  [damper]\nhighest_note = 72\n";
        let out = with_section(text, &section);
        let m: PianoModel = toml::from_str(&out).unwrap();
        assert_eq!(m.damper.highest_note, 72);
        assert_eq!(m.technician, tech);
        // An array of tables after it: its microphone stays.
        let text = "[technician]\nblow = [\n  [40, 0.1],\n]\n\n[[soundboard.mics]]\nx = 0.5\n";
        let out = with_section(text, &section);
        assert!(out.contains("[[soundboard.mics]]\nx = 0.5\n"), "{out}");
        let t: toml::Table = out.parse().unwrap();
        assert_eq!(t["soundboard"]["mics"].as_array().map(|a| a.len()), Some(1));
        // Quoted and dotted keys, a comment on the header, a multi-line
        // string that holds a header's text, an array whose lines start with
        // brackets.
        let text = "[hammer]\nnote = \"\"\"\n[technician]\n\"\"\"\n[ technician ] # here\nvoicing = [\n[60, 0.1],\n]\n[ \"damper\" ]\nhighest_note = 70\n";
        let out = with_section(text, &section);
        assert!(out.starts_with("[hammer]\nnote = \"\"\"\n[technician]\n\"\"\"\n[technician]\n# new\n"), "{out}");
        assert!(out.ends_with("[ \"damper\" ]\nhighest_note = 70\n"), "{out}");
        let hs = headers(text);
        assert_eq!(hs.iter().map(|h| (h.line, h.key.join("."))).collect::<Vec<_>>(), vec![(0, "hammer".into()), (4, "technician".into()), (8, "damper".into())]);
        assert_eq!(parse_header("[[ a . 'b c' ]] # x"), Some((vec!["a".to_string(), "b c".to_string()], true)));
        assert_eq!(parse_header("[30, 0.5],"), None);
    }

    #[test]
    fn the_export_replays_the_model_fitted_or_fails() {
        let tech = {
            let mut x: Values = [[0.0; N]; 4];
            x[0][39] = 0.125;
            technician(&Technician::NONE, &x)
        };
        let section = fragment(&tech, "c");
        let same = |m: PianoModel| Ok(m);
        // The default instrument, written whole: its shank's 700 Hz comes
        // back (a preset without it reads 0, the old presets' rule).
        let text = piano_host::preset_toml(&PianoModel::default());
        let expected = PianoModel { technician: tech, ..Default::default() };
        let full = export(&text, &section, same, &expected).unwrap();
        let back: PianoModel = toml::from_str(&full).unwrap();
        assert_eq!(back, expected);
        let bare: PianoModel = toml::from_str(&section).unwrap();
        assert_ne!(bare, expected, "the bare section is not the default instrument");
        // A preset whose technician the text edit cannot reach (a dotted key
        // at the root): refused, not written wrong.
        let text = "technician.voicing = [[60, 0.25]]\n";
        assert!(export(text, &section, same, &expected).is_err());
        // A parameter that would not come back: refused.
        let mut other = expected;
        other.damper.highest_note = 70;
        let err = export(&piano_host::preset_toml(&PianoModel::default()), &section, same, &other).unwrap_err();
        assert!(err.contains("damper.highest_note"), "{err}");
    }

    #[test]
    fn strike_moves_by_millimetres_on_every_key() {
        assert_eq!(Table::Strike.bounds(60), (-2.0, 2.0));
        assert_eq!(Table::Strike.bounds(108), (-2.0, 2.0));
        assert_eq!(Table::Voicing.bounds(60), (-0.5, 1.0));
        assert_eq!(Table::Unison.bounds(60), (-1.0, 2.0));
    }
}
