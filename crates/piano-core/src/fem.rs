//! The soundboard as it is built, by finite elements: a spruce plate whose
//! thickness varies, ribs under it across the grain, bridges over it, held
//! along the outline (docs/real_board.md).
//!
//! Every point of the board is a stack of orthotropic layers, reduced to its
//! bending stiffness about its own neutral plane (classical laminate theory:
//! D* = D − B·A⁻¹·B), its transverse shear stiffness, its surface mass and
//! rotary inertia. A Reissner–Mindlin plate: the shear across the grain
//! matters, spruce being 300 times softer there than along it; without it
//! the board has half its modes at 6 kHz. Elements: MITC4 rectangles (w, θx,
//! θy at each corner, assumed shear, no locking) on a regular grid, each
//! integrated on 4 × 4 points, so that a rib lies where it does. Their mass
//! matrix is a blend of the lumped and the consistent ones ([`MASS_OVER`]),
//! which keeps the plate's short waves, across the grain, at their own
//! frequencies as far as the grid holds them.
//!
//! Solver: the modes below a frequency, by spectrum slicing. Each slice's
//! number of modes comes from the inertia of K − λ·M (Sylvester), and a
//! shift-invert Lanczos with full reorthogonalisation runs in its middle until
//! it has them all. A slice per thread; the result is kept on disk, by a hash
//! of what it depends on.

use crate::complex::C64;
use crate::soundboard::{Outline, SoundboardParams};
use std::collections::HashMap;
use std::f64::consts::TAU;
use std::sync::{Arc, Mutex, OnceLock};

/// Rib entries of [`BoardStructure::ribs`].
pub const RIB_POINTS: usize = 20;
/// Points of the main bridge's thickness curve.
pub const MAIN_BRIDGE_POINTS: usize = 8;
/// Points of the bass bridge's thickness curve.
pub const BASS_BRIDGE_POINTS: usize = 3;
/// Points of the curve of the strings' rear lengths.
pub const BACK_POINTS: usize = 6;

/// What each key's strings hold the bridge with (N/m), A0 first: filled from
/// the scale by [`crate::params::PianoModel::board`], not a setting.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StringHold(pub [f32; 88]);

impl Default for StringHold {
    fn default() -> Self {
        Self([0.0; 88])
    }
}

/// What the board is made of and where, for [`BoardFem`]. The default is the
/// Steinway D of Chabassier's thesis and RT-425, switched off.
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize), serde(default))]
pub struct BoardStructure {
    /// The board's modes below `below` come from this structure.
    pub enabled: bool,
    /// The air on it: each mode's own radiation, as a resistance and an added
    /// mass ([`air_on`]).
    pub air: bool,
    /// How the rim holds it: clamped (no rotation), or simply supported, the
    /// transverse movement alone held at the nodes along the outline.
    pub clamped: bool,
    /// When not clamped, a spring against the board's turning at the rim
    /// (N·m/rad per metre of edge): the glued ledge, which neither holds the
    /// edge square nor lets it turn freely. 0: simply supported.
    pub edge_spring: f64,
    /// Grid step (m) and highest own mode (Hz).
    pub step: f64,
    pub below: f64,
    /// The plate's grain, degrees from the board's length towards +y.
    pub grain_angle: f64,
    /// Plate and ribs: density (kg/m³), moduli along and across the grain,
    /// in-plane shear modulus (Pa), Poisson's ratio, transverse shear moduli
    /// along the grain and across it (Pa).
    pub spruce_density: f64,
    pub spruce_el: f64,
    pub spruce_er: f64,
    pub spruce_g: f64,
    pub spruce_nu: f64,
    pub spruce_gl: f64,
    pub spruce_gr: f64,
    /// The bridges, the same.
    pub bridge_density: f64,
    pub bridge_el: f64,
    pub bridge_er: f64,
    pub bridge_g: f64,
    pub bridge_nu: f64,
    pub bridge_gl: f64,
    pub bridge_gr: f64,
    /// Plate thickness (m): `plate_center` away from the rim, falling towards
    /// `plate_edge` at it over a distance `plate_taper` (exponentially).
    pub plate_center: f64,
    pub plate_edge: f64,
    pub plate_taper: f64,
    /// Each rib: its two ends in normalised plate coordinates (as the
    /// outline), its thickness plate included at the middle and at the ends
    /// (m), parabolic between them. From the treble to the bass; unused
    /// entries have no length.
    pub ribs: [(f64, f64, f64, f64, f64, f64); RIB_POINTS],
    /// A rib's ends as they are cut: over its last `rib_feather` metres (a
    /// quarter of its length at most) the rib falls from its full height to
    /// `rib_tip` (m, under the plate), as measured on a concert grand
    /// (Plath 2019: 19.55·exp(−0.024·d) + 4 mm, d mm into the notch). A rib
    /// then keeps its middle thickness up to there, and its entry's end
    /// thickness is not read. 0: the parabola between middle and end.
    pub rib_feather: f64,
    pub rib_tip: f64,
    /// Width of the first rib and of the last (m), linear between them.
    pub rib_width_treble: f64,
    pub rib_width_bass: f64,
    /// Bridge thickness, plate included: pairs of MIDI note and metres,
    /// ascending, on the main and on the bass bridge; its width (m). The
    /// bridge's fibres follow its curve.
    pub main_bridge_thickness: [(f64, f64); MAIN_BRIDGE_POINTS],
    pub bass_bridge_thickness: [(f64, f64); BASS_BRIDGE_POINTS],
    pub bridge_width: f64,
    /// The two bridges are one: beyond its lowest key the main bridge turns
    /// round and comes back as the bass bridge, as on a Steinway grand (its
    /// ring bridge; RT-425's figure 2 has it). An arc of a circle from the
    /// main bridge's lowest point to the bass bridge's, on the tail's side,
    /// this far (m) from the straight line between them at its middle; 0: two
    /// separate bridges, each ending free on the board.
    pub bridge_ring: f64,
    /// The strings hold the bridge. A string under tension T that crosses the
    /// bridge between its speaking length L and its rear length l, up to the
    /// hitch pin, pulls the bridge back by T·(1/L + 1/l) per metre it is
    /// moved: a spring under each key's bridge point, in the stiffness the
    /// modes are computed with. A board measured without its strings has
    /// none (docs/real_board.md).
    pub strings: bool,
    /// The strings hold the bridge's top as well. Where the board tilts by θ
    /// along a string, the bridge's top, a height h over the stack's neutral
    /// plane, moves by h·θ along it and stretches one side of the string as
    /// it slackens the other: E·A·(1/L + 1/l)·h² per radian, the string
    /// pinned on the bridge. A stiffness on the board's slope, which raises
    /// a mode the more the shorter its waves along the strings; with
    /// `strings`.
    pub strings_grip: bool,
    /// What gives between a string and the bridge's top (N/m per string): the
    /// string bears on two pins driven into the cap, which bend and bed into
    /// the wood before the steel stretches. In series with the string's own
    /// E·A·(1/L + 1/l); 0: pins that do not give. With `strings_grip`.
    pub grip_pin_stiffness: f64,
    /// The strings' rear length, from the bridge to the hitch pin or to the
    /// duplex bar: pairs of MIDI note and metres, ascending.
    pub back_length: [(f64, f64); BACK_POINTS],
    /// The hold of each key's strings, from the scale's tensions and lengths.
    #[cfg_attr(feature = "serde", serde(skip))]
    pub hold: StringHold,
    /// Each key's strings along their length, E·A·(1/L + 1/l) summed (N/m),
    /// from the scale as well.
    #[cfg_attr(feature = "serde", serde(skip))]
    pub grip: StringHold,
}

impl Default for BoardStructure {
    fn default() -> Self {
        Self::STEINWAY_D
    }
}

impl BoardStructure {
    /// Rear length (m) of a key's strings.
    pub fn back_length_at(&self, note: u8) -> f64 {
        curve(&self.back_length, note as f64)
    }

    /// Bridge thickness (m), plate included, under key `key` on the main
    /// bridge or on the bass one.
    pub fn bridge_thickness_at(&self, key: f64, main: bool) -> f64 {
        if main { curve(&self.main_bridge_thickness, key) } else { curve(&self.bass_bridge_thickness, key) }
    }

    /// A rib's thickness (m), the plate included, `along` metres from one
    /// end of its `len`, where the plate is `plate` thick: `rib` is its
    /// entry of [`Self::ribs`]. Feathered ([`Self::rib_feather`]), it keeps
    /// its middle thickness up to the notch; else the parabola from its
    /// middle to its ends.
    pub fn rib_thickness_at(&self, rib: &(f64, f64, f64, f64, f64, f64), along: f64, len: f64, plate: f64) -> f64 {
        if self.rib_feather > 0.0 {
            // Into the notch from where it starts, 24 per metre.
            let feather = self.rib_feather.min(0.25 * len);
            let into = feather - along.min(len - along);
            if into > 0.0 { plate + self.rib_tip + (rib.4 - plate - self.rib_tip).max(0.0) * (-24.0 * into).exp() } else { rib.4 }
        } else {
            let u = 2.0 * along / len.max(1e-12) - 1.0;
            rib.4 - (rib.4 - rib.5) * u * u
        }
    }

    /// Plate thickness (m) at `edge` m from the rim.
    pub fn plate_thickness_at(&self, edge: f64) -> f64 {
        self.plate_center - (self.plate_center - self.plate_edge) * (-edge / self.plate_taper.max(1e-6)).exp()
    }

    /// The ribs in use, from the treble to the bass: each one's entry of
    /// [`Self::ribs`] and its width (m).
    pub fn ribs_in_use(&self) -> impl Iterator<Item = ((f64, f64, f64, f64, f64, f64), f64)> + '_ {
        let used = self.ribs.iter().filter(|r| r.0 != r.2 || r.1 != r.3);
        let n = used.clone().count();
        used.enumerate().map(move |(i, &r)| (r, self.rib_width_treble + (self.rib_width_bass - self.rib_width_treble) * i as f64 / (n.max(2) - 1) as f64))
    }

    /// RT-425's woods and its figure 2's thicknesses, read in metres off the
    /// figure (docs/real_board.md): its 16 ribs, 2–2.6 cm wide (the thesis
    /// measured them on the piano and counted 17).
    pub const STEINWAY_D: Self = Self {
        enabled: false,
        air: true,
        clamped: true,
        edge_spring: 0.0,
        step: 0.01,
        below: 3000.0,
        grain_angle: 40.0,
        spruce_density: 390.0,
        spruce_el: 11.6e9,
        spruce_er: 0.9e9,
        spruce_g: 0.75e9,
        spruce_nu: 0.37,
        spruce_gl: 0.72e9,
        spruce_gr: 0.039e9,
        bridge_density: 750.0,
        bridge_el: 13.7e9,
        bridge_er: 2.24e9,
        bridge_g: 1.61e9,
        bridge_nu: 0.3,
        bridge_gl: 1.06e9,
        bridge_gr: 0.46e9,
        plate_center: 0.009,
        plate_edge: 0.0068,
        plate_taper: 0.1,
        ribs: [
            (0.0765, 0.2213, 0.1312, 0.1098, 0.0154, 0.0125),
            (0.0812, 0.346, 0.166, 0.1732, 0.0183, 0.013),
            (0.0821, 0.4835, 0.1942, 0.2549, 0.0201, 0.0154),
            (0.0961, 0.5893, 0.2246, 0.3272, 0.0233, 0.0182),
            (0.1185, 0.6782, 0.2634, 0.3826, 0.0271, 0.021),
            (0.1595, 0.7338, 0.3126, 0.4216, 0.0299, 0.0234),
            (0.2083, 0.7782, 0.3669, 0.4548, 0.0327, 0.0253),
            (0.2606, 0.8252, 0.4356, 0.4683, 0.0342, 0.0249),
            (0.3202, 0.8622, 0.5143, 0.4662, 0.0335, 0.0234),
            (0.3789, 0.896, 0.5813, 0.4833, 0.0339, 0.0216),
            (0.4504, 0.9086, 0.6582, 0.4849, 0.033, 0.0203),
            (0.5344, 0.9101, 0.7367, 0.4975, 0.0309, 0.0198),
            (0.6148, 0.9095, 0.8143, 0.5024, 0.0293, 0.0184),
            (0.6957, 0.9125, 0.8871, 0.5222, 0.0263, 0.0168),
            (0.777, 0.9099, 0.9301, 0.5976, 0.0226, 0.0161),
            (0.8579, 0.9129, 0.9454, 0.7344, 0.0174, 0.0154),
            (0.0, 0.0, 0.0, 0.0, 0.0, 0.0),
            (0.0, 0.0, 0.0, 0.0, 0.0, 0.0),
            (0.0, 0.0, 0.0, 0.0, 0.0, 0.0),
            (0.0, 0.0, 0.0, 0.0, 0.0, 0.0),
        ],
        rib_feather: 0.0,
        rib_tip: 0.004,
        rib_width_treble: 0.02,
        rib_width_bass: 0.026,
        main_bridge_thickness: [(41.0, 0.055), (49.0, 0.067), (53.0, 0.07), (61.0, 0.064), (69.0, 0.055), (81.0, 0.042), (97.0, 0.032), (108.0, 0.029)],
        bass_bridge_thickness: [(21.0, 0.052), (32.0, 0.058), (40.0, 0.06)],
        bridge_width: 0.03,
        bridge_ring: 0.0,
        strings: false,
        strings_grip: false,
        grip_pin_stiffness: 0.0,
        back_length: [(21.0, 0.24), (40.0, 0.18), (41.0, 0.22), (60.0, 0.105), (84.0, 0.058), (108.0, 0.045)],
        hold: StringHold([0.0; 88]),
        grip: StringHold([0.0; 88]),
    };
}

/// One layer of a stack: density, in-plane stiffness Q̄ (11, 12, 16, 22, 26,
/// 66), transverse shear (xx, xy, yy), bottom, top.
#[derive(Clone, Copy)]
struct Layer {
    density: f64,
    q: [f64; 6],
    shear: [f64; 3],
    z0: f64,
    z1: f64,
}

/// A stack reduced to the plate's terms.
#[derive(Clone, Copy)]
struct Section {
    /// D11, D12, D16, D22, D26, D66.
    d: [f64; 6],
    /// κ²·G·h: xx, xy, yy.
    shear: [f64; 3],
    rho: f64,
    /// Rotary inertia about the stack's centre of mass.
    inertia: f64,
}

/// Mindlin's shear correction.
const KAPPA2: f64 = 5.0 / 6.0;

fn reduce(layers: &[Layer]) -> Section {
    let (mut a, mut b, mut d, mut rho, mut moment, mut shear) = ([0.0; 6], [0.0; 6], [0.0; 6], 0.0, 0.0, [0.0; 3]);
    for l in layers {
        let (z0, z1) = (l.z0, l.z1);
        rho += l.density * (z1 - z0);
        moment += l.density * (z1 * z1 - z0 * z0) / 2.0;
        for i in 0..6 {
            a[i] += l.q[i] * (z1 - z0);
            b[i] += l.q[i] * (z1 * z1 - z0 * z0) / 2.0;
            d[i] += l.q[i] * (z1 * z1 * z1 - z0 * z0 * z0) / 3.0;
        }
        for (sum, g) in shear.iter_mut().zip(l.shear) {
            *sum += KAPPA2 * g * (z1 - z0);
        }
    }
    let centre = moment / rho;
    let inertia = layers.iter().map(|l| l.density * ((l.z1 - centre).powi(3) - (l.z0 - centre).powi(3)) / 3.0).sum();
    let m = |v: &[f64; 6]| [[v[0], v[1], v[2]], [v[1], v[3], v[4]], [v[2], v[4], v[5]]];
    let (ma, mb) = (m(&a), m(&b));
    let (c00, c01, c02) = (ma[1][1] * ma[2][2] - ma[1][2] * ma[2][1], ma[1][2] * ma[2][0] - ma[1][0] * ma[2][2], ma[1][0] * ma[2][1] - ma[1][1] * ma[2][0]);
    let det = ma[0][0] * c00 + ma[0][1] * c01 + ma[0][2] * c02;
    let inv = [
        [c00 / det, (ma[0][2] * ma[2][1] - ma[0][1] * ma[2][2]) / det, (ma[0][1] * ma[1][2] - ma[0][2] * ma[1][1]) / det],
        [c01 / det, (ma[0][0] * ma[2][2] - ma[0][2] * ma[2][0]) / det, (ma[0][2] * ma[1][0] - ma[0][0] * ma[1][2]) / det],
        [c02 / det, (ma[0][1] * ma[2][0] - ma[0][0] * ma[2][1]) / det, (ma[0][0] * ma[1][1] - ma[0][1] * ma[1][0]) / det],
    ];
    let mut bab = [[0.0; 3]; 3];
    for i in 0..3 {
        for j in 0..3 {
            for k in 0..3 {
                for l in 0..3 {
                    bab[i][j] += mb[i][k] * inv[k][l] * mb[l][j];
                }
            }
        }
    }
    Section { d: [d[0] - bab[0][0], d[1] - bab[0][1], d[2] - bab[0][2], d[3] - bab[1][1], d[4] - bab[1][2], d[5] - bab[2][2]], shear, rho, inertia }
}

/// Transverse shear of a wood whose fibres point along (c, s).
fn rotated_shear(gl: f64, gr: f64, c: f64, s: f64) -> [f64; 3] {
    [c * c * gl + s * s * gr, c * s * (gl - gr), s * s * gl + c * c * gr]
}

/// Plane-stress stiffness of an orthotropic wood whose fibres point along
/// (c, s), in the board's axes (Q̄11, Q̄12, Q̄16, Q̄22, Q̄26, Q̄66).
fn rotated(el: f64, er: f64, g: f64, nu: f64, c: f64, s: f64) -> [f64; 6] {
    let k = 1.0 / (1.0 - nu * nu * er / el);
    let (q11, q22, q12, q66) = (k * el, k * er, k * nu * er, g);
    let (c2, s2) = (c * c, s * s);
    let (c4, s4, sc2) = (c2 * c2, s2 * s2, s2 * c2);
    [
        q11 * c4 + 2.0 * (q12 + 2.0 * q66) * sc2 + q22 * s4,
        (q11 + q22 - 4.0 * q66) * sc2 + q12 * (s4 + c4),
        (q11 - q12 - 2.0 * q66) * s * c * c2 + (q12 - q22 + 2.0 * q66) * s * s2 * c,
        q11 * s4 + 2.0 * (q12 + 2.0 * q66) * sc2 + q22 * c4,
        (q11 - q12 - 2.0 * q66) * s * s2 * c + (q12 - q22 + 2.0 * q66) * s * c * c2,
        (q11 + q22 - 2.0 * q12 - 2.0 * q66) * sc2 + q66 * (s4 + c4),
    ]
}

/// Linear interpolation on (key, value) points, flat outside them.
fn curve(points: &[(f64, f64)], key: f64) -> f64 {
    let mut last = points[0];
    if key <= last.0 {
        return last.1;
    }
    for &q in &points[1..] {
        if key <= q.0 {
            return last.1 + (q.1 - last.1) * (key - last.0) / (q.0 - last.0).max(1e-9);
        }
        last = q;
    }
    last.1
}

struct Rib {
    p: (f64, f64),
    dir: (f64, f64),
    len: f64,
    entry: (f64, f64, f64, f64, f64, f64),
    half_width: f64,
}

struct BridgePiece {
    p: (f64, f64),
    dir: (f64, f64),
    len: f64,
    thickness: (f64, f64),
}

/// The arc that joins the two bridges ([`BoardStructure::bridge_ring`]), from
/// the main bridge's lowest point to the bass bridge's, in metres on the
/// plate; empty when they are two. Its thickness runs from the one bridge's
/// to the other's along it.
pub fn ring_line(p: &SoundboardParams) -> Vec<(f64, f64)> {
    let ring = p.structure.bridge_ring;
    let (p0, p1) = (p.bridge_curve_at(p.main_bridge_from as f64, true), p.bridge_curve_at(21.0, false));
    let chord = (p1.0 - p0.0).hypot(p1.1 - p0.1);
    if ring <= 0.0 || chord <= 0.0 {
        return Vec::new();
    }
    let e = ((p1.0 - p0.0) / chord, (p1.1 - p0.1) / chord);
    // The normal on the tail's side.
    let n = if e.1 < 0.0 { (-e.1, e.0) } else { (e.1, -e.0) };
    let half = 2.0 * (2.0 * ring / chord).atan();
    let radius = 0.5 * chord / half.sin();
    let centre = (0.5 * (p0.0 + p1.0) + n.0 * (ring - radius), 0.5 * (p0.1 + p1.1) + n.1 * (ring - radius));
    let pieces = ((2.0 * half * radius / 0.02).ceil() as usize).max(2);
    (0..=pieces)
        .map(|i| {
            let t = half * (2.0 * i as f64 / pieces as f64 - 1.0);
            (centre.0 + radius * (n.0 * t.cos() + e.0 * t.sin()), centre.1 + radius * (n.1 * t.cos() + e.1 * t.sin()))
        })
        .collect()
}

/// The board's materials, point by point.
struct Structure {
    s: BoardStructure,
    outline: Option<Outline>,
    a: f64,
    b: f64,
    ribs: Vec<Rib>,
    bridges: Vec<BridgePiece>,
    grain: [f64; 6],
    grain_shear: [f64; 3],
    rib_q: Vec<([f64; 6], [f64; 3])>,
}

impl Structure {
    fn new(p: &SoundboardParams) -> Self {
        let s = p.structure;
        let (ca, sa) = (s.grain_angle.to_radians().cos(), s.grain_angle.to_radians().sin());
        let ribs: Vec<Rib> = s
            .ribs_in_use()
            .map(|(r, width)| {
                let (x0, y0, x1, y1) = (r.0 * p.a, r.1 * p.b, r.2 * p.a, r.3 * p.b);
                let len = (x1 - x0).hypot(y1 - y0);
                Rib { p: (x0, y0), dir: ((x1 - x0) / len, (y1 - y0) / len), len, entry: r, half_width: 0.5 * width }
            })
            .collect();
        let rib_q = ribs.iter().map(|r| (rotated(s.spruce_el, s.spruce_er, s.spruce_g, s.spruce_nu, r.dir.0, r.dir.1), rotated_shear(s.spruce_gl, s.spruce_gr, r.dir.0, r.dir.1))).collect();
        let main = p.main_bridge_from as f64;
        let mut bridges = Vec::new();
        for (lo, hi, on_main) in [(main, 108.0, true), (21.0, main - 1.0, false)] {
            let n = (((hi - lo) * 2.0) as usize).max(1);
            let at = |i: usize| lo + (hi - lo) * i as f64 / n as f64;
            for i in 0..n {
                let (q0, q1) = (p.bridge_curve_at(at(i), on_main), p.bridge_curve_at(at(i + 1), on_main));
                let len = (q1.0 - q0.0).hypot(q1.1 - q0.1);
                if len <= 0.0 {
                    continue;
                }
                let th = |k: f64| s.bridge_thickness_at(k, on_main);
                bridges.push(BridgePiece { p: q0, dir: ((q1.0 - q0.0) / len, (q1.1 - q0.1) / len), len, thickness: (th(at(i)), th(at(i + 1))) });
            }
        }
        let ring = ring_line(p);
        let (t0, t1) = (s.bridge_thickness_at(main, true), s.bridge_thickness_at(21.0, false));
        let th = |i: usize| t0 + (t1 - t0) * i as f64 / (ring.len().max(2) - 1) as f64;
        for (i, w) in ring.windows(2).enumerate() {
            let (q0, q1) = (w[0], w[1]);
            let len = (q1.0 - q0.0).hypot(q1.1 - q0.1);
            if len > 0.0 {
                bridges.push(BridgePiece { p: q0, dir: ((q1.0 - q0.0) / len, (q1.1 - q0.1) / len), len, thickness: (th(i), th(i + 1)) });
            }
        }
        Self { s, outline: Outline::new(p), a: p.a, b: p.b, ribs, bridges, grain: rotated(s.spruce_el, s.spruce_er, s.spruce_g, s.spruce_nu, ca, sa), grain_shear: rotated_shear(s.spruce_gl, s.spruce_gr, ca, sa), rib_q }
    }

    fn plate_thickness(&self, x: f64, y: f64) -> f64 {
        let d = self.outline.as_ref().map_or_else(|| x.min(self.a - x).min(y).min(self.b - y).max(0.0), |o| o.edge_distance(x, y));
        self.s.plate_thickness_at(d)
    }

    /// Height (m) of the stack's top over its neutral plane at (x, y), for a
    /// bending along (c, s): where a string sits on the bridge.
    fn top_arm(&self, x: f64, y: f64, c: f64, s: f64) -> f64 {
        let all: Vec<usize> = (0..self.bridges.len()).collect();
        let (layers, n) = self.layers(x, y, &all);
        let (mut a, mut b, mut top) = (0.0, 0.0, 0.0f64);
        for l in &layers[..n] {
            // Q̄ along (c, s): Q11·c⁴ + 2·(Q12 + 2·Q66)·c²s² + Q22·s⁴ + 4·(Q16·c³s + Q26·c·s³).
            let q = l.q[0] * c.powi(4) + 2.0 * (l.q[1] + 2.0 * l.q[5]) * c * c * s * s + l.q[3] * s.powi(4) + 4.0 * (l.q[2] * c.powi(3) * s + l.q[4] * c * s.powi(3));
            a += q * (l.z1 - l.z0);
            b += q * (l.z1 * l.z1 - l.z0 * l.z0) / 2.0;
            top = top.max(l.z1);
        }
        top - b / a
    }

    /// The stack at (x, y). `near`: the bridge pieces worth looking at for
    /// this element.
    fn section(&self, x: f64, y: f64, near: &[usize]) -> Section {
        let (layers, n) = self.layers(x, y, near);
        reduce(&layers[..n])
    }

    fn layers(&self, x: f64, y: f64, near: &[usize]) -> ([Layer; 3], usize) {
        let s = &self.s;
        let t = self.plate_thickness(x, y);
        let empty = Layer { density: 0.0, q: [0.0; 6], shear: [0.0; 3], z0: 0.0, z1: 0.0 };
        let mut layers = [Layer { density: s.spruce_density, q: self.grain, shear: self.grain_shear, z0: 0.0, z1: t }, empty, empty];
        let mut n = 1;
        for (r, (q, sh)) in self.ribs.iter().zip(&self.rib_q) {
            let (dx, dy) = (x - r.p.0, y - r.p.1);
            let along = dx * r.dir.0 + dy * r.dir.1;
            if along < 0.0 || along > r.len || (dy * r.dir.0 - dx * r.dir.1).abs() > r.half_width {
                continue;
            }
            let total = s.rib_thickness_at(&r.entry, along, r.len, t);
            layers[n] = Layer { density: s.spruce_density, q: *q, shear: *sh, z0: t - total.max(t), z1: 0.0 };
            n += 1;
            break;
        }
        let half = 0.5 * s.bridge_width;
        let mut bridge: Option<(f64, usize, f64)> = None;
        for &i in near {
            let b = &self.bridges[i];
            let (dx, dy) = (x - b.p.0, y - b.p.1);
            let along = (dx * b.dir.0 + dy * b.dir.1).clamp(0.0, b.len);
            let dist = (dx - along * b.dir.0).hypot(dy - along * b.dir.1);
            if dist <= half && bridge.is_none_or(|(d, _, _)| dist < d) {
                bridge = Some((dist, i, along / b.len));
            }
        }
        if let Some((_, i, u)) = bridge {
            let b = &self.bridges[i];
            let total = b.thickness.0 + (b.thickness.1 - b.thickness.0) * u;
            let q = rotated(s.bridge_el, s.bridge_er, s.bridge_g, s.bridge_nu, b.dir.0, b.dir.1);
            layers[n] = Layer { density: s.bridge_density, q, shear: rotated_shear(s.bridge_gl, s.bridge_gr, b.dir.0, b.dir.1), z0: t, z1: total.max(t) };
            n += 1;
        }
        (layers, n)
    }
}

/// Symmetric band matrix: `at[i·(band + 1) + d]` is the entry (i, i + d).
#[derive(Clone)]
struct Band {
    n: usize,
    band: usize,
    at: Vec<f64>,
}

impl Band {
    fn new(n: usize, band: usize) -> Self {
        Self { n, band, at: vec![0.0; n * (band + 1)] }
    }

    fn add(&mut self, i: usize, j: usize, v: f64) {
        let (i, j) = if i <= j { (i, j) } else { (j, i) };
        self.at[i * (self.band + 1) + j - i] += v;
    }

    fn mul(&self, x: &[f64], y: &mut [f64]) {
        y.iter_mut().for_each(|v| *v = 0.0);
        let w = self.band + 1;
        for i in 0..self.n {
            let row = &self.at[i * w..(i + 1) * w];
            y[i] += row[0] * x[i];
            let top = (self.n - i).min(w);
            let (mut acc, xi) = (0.0, x[i]);
            for d in 1..top {
                acc += row[d] * x[i + d];
                y[i + d] += row[d] * xi;
            }
            y[i] += acc;
        }
    }
}

/// LDLᵀ of K − σ·M, without pivoting: what a modal slice needs. Band solvers
/// of this kind stay stable as long as σ is no eigenvalue; the Lanczos
/// residuals check it.
struct Ldl {
    n: usize,
    band: usize,
    at: Vec<f64>,
}

impl Ldl {
    fn new(k: &Band, m: &Band, sigma: f64) -> Self {
        let (n, band) = (k.n, k.band);
        let w = band + 1;
        let mut at: Vec<f64> = k.at.iter().zip(&m.at).map(|(a, b)| a - sigma * b).collect();
        let mut row = vec![0.0; w];
        for i in 0..n {
            let top = (n - i).min(w);
            row[..top].copy_from_slice(&at[i * w..i * w + top]);
            let d = if row[0].abs() < 1e-300 { 1e-300 } else { row[0] };
            for j in 1..top {
                let l = row[j] / d;
                if l != 0.0 {
                    let target = &mut at[(i + j) * w..(i + j) * w + top - j];
                    for (t, r) in target.iter_mut().zip(&row[j..top]) {
                        *t -= l * r;
                    }
                }
                at[i * w + j] = l;
            }
            at[i * w] = d;
        }
        Self { n, band, at }
    }

    /// Eigenvalues of the pencil below σ.
    fn below(&self) -> usize {
        (0..self.n).filter(|i| self.at[i * (self.band + 1)] < 0.0).count()
    }

    fn solve(&self, x: &mut [f64]) {
        let w = self.band + 1;
        for i in 0..self.n {
            let top = (self.n - i).min(w);
            let (xi, row) = (x[i], &self.at[i * w..i * w + top]);
            for (t, l) in x[i + 1..i + top].iter_mut().zip(&row[1..]) {
                *t -= l * xi;
            }
        }
        for i in (0..self.n).rev() {
            let top = (self.n - i).min(w);
            let row = &self.at[i * w..i * w + top];
            let sum: f64 = x[i + 1..i + top].iter().zip(&row[1..]).map(|(a, b)| a * b).sum();
            x[i] = x[i] / row[0] - sum;
        }
    }
}

fn dot(a: &[f64], b: &[f64]) -> f64 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}

/// The `count` eigenpairs of K·x = λ·M·x in [lo, hi) (M-normalised), by
/// shift-invert Lanczos at their middle.
fn slice(k: &Band, m: &Band, lo: f64, hi: f64, count: usize, seed: u64) -> Vec<(f64, Vec<f64>)> {
    if count == 0 {
        return Vec::new();
    }
    let n = k.n;
    let sigma = 0.5 * (lo.sqrt() + hi.sqrt());
    let ldl = Ldl::new(k, m, sigma * sigma);
    let sigma = sigma * sigma;
    let mut state = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
    let mut random = |v: &mut [f64]| {
        for x in v.iter_mut() {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            *x = (state >> 11) as f64 / (1u64 << 53) as f64 - 0.5;
        }
    };
    let mut v = vec![0.0; n];
    random(&mut v);
    let mut mv = vec![0.0; n];
    m.mul(&v, &mut mv);
    let norm = dot(&v, &mv).sqrt();
    v.iter_mut().chain(mv.iter_mut()).for_each(|x| *x /= norm);
    let (mut basis, mut mbasis) = (vec![v], vec![mv]);
    let (mut alpha, mut beta): (Vec<f64>, Vec<f64>) = (Vec::new(), Vec::new());
    let mut w = vec![0.0; n];
    let mut mw = vec![0.0; n];
    let limit = (count * 12 + 400).min(n);
    let mut next_check = 2 * count + 20;
    loop {
        let j = basis.len() - 1;
        w.copy_from_slice(&mbasis[j]);
        ldl.solve(&mut w);
        let a = dot(&w, &mbasis[j]);
        alpha.push(a);
        for _ in 0..2 {
            for (q, mq) in basis.iter().zip(&mbasis) {
                let c = dot(&w, mq);
                for (t, x) in w.iter_mut().zip(q) {
                    *t -= c * x;
                }
            }
        }
        m.mul(&w, &mut mw);
        let b = dot(&w, &mw).max(0.0).sqrt();
        let steps = alpha.len();
        if steps >= next_check || steps >= limit {
            next_check = steps + 20;
            let mut t = vec![0.0; steps * steps];
            for i in 0..steps {
                t[i * steps + i] = alpha[i];
                if i + 1 < steps {
                    t[i * steps + i + 1] = beta[i];
                    t[(i + 1) * steps + i] = beta[i];
                }
            }
            let (theta, s) = crate::eigen::symmetric_ql(&t, steps);
            let good: Vec<usize> = (0..steps)
                .filter(|&i| {
                    let lambda = sigma + 1.0 / theta[i];
                    theta[i] != 0.0 && lambda >= lo && lambda < hi && (b * s[i][steps - 1]).abs() <= 1e-7 * theta[i].abs()
                })
                .collect();
            if good.len() >= count || steps >= limit {
                return good
                    .into_iter()
                    .map(|i| {
                        let mut x = vec![0.0; n];
                        for (q, c) in basis.iter().zip(&s[i]) {
                            for (t, y) in x.iter_mut().zip(q) {
                                *t += c * y;
                            }
                        }
                        (sigma + 1.0 / theta[i], x)
                    })
                    .collect();
            }
        }
        beta.push(b);
        if b > 1e-12 * a.abs() {
            basis.push(w.iter().map(|x| x / b).collect());
            mbasis.push(mw.iter().map(|x| x / b).collect());
        } else {
            // An invariant subspace: on with a vector orthogonal to it.
            random(&mut w);
            for _ in 0..2 {
                for (q, mq) in basis.iter().zip(&mbasis) {
                    let c = dot(&w, mq);
                    for (t, x) in w.iter_mut().zip(q) {
                        *t -= c * x;
                    }
                }
            }
            m.mul(&w, &mut mw);
            let r = dot(&w, &mw).sqrt();
            *beta.last_mut().unwrap() = 0.0;
            basis.push(w.iter().map(|x| x / r).collect());
            mbasis.push(mw.iter().map(|x| x / r).collect());
        }
    }
}

/// The elements' mass matrix is (1 + MASS_OVER)·lumped − MASS_OVER·consistent.
/// On a 1 cm grid of these elements, a 9 mm spruce plate's waves come out
/// 4 % too high in frequency at 3 kHz and 12 % at 6 kHz with the consistent
/// mass (mean over the directions), 1.3 % and 3.5 % with the lumped one, and
/// within 0.3 % up to 10 kHz with this one (tools/mitc4_dispersion.py). On
/// the D's board against a 5 mm grid: 5.5 % at 2.9 kHz and 18 % at 7.3 kHz
/// with the consistent mass, 1.2–1.5 % up to 8.8 kHz with this one
/// (docs/real_board.md, "Above 3 kHz"). Set for spruce, whose short waves
/// are shear waves: on an isotropic plate it overshoots by up to 3 %.
const MASS_OVER: f64 = 0.5;
/// Most modes in a slice of the spectrum.
const SLICE: usize = 64;
/// What the slices running side by side may hold in memory (bytes).
const MEMORY: usize = 6 << 30;

/// 4-point Gauss–Legendre on [0, 1]: (ξ, weight).
const GAUSS: [(f64, f64); 4] = [
    (0.069_431_844_202_973_71, 0.173_927_422_568_726_93),
    (0.330_009_478_207_571_87, 0.326_072_577_431_273_07),
    (0.669_990_521_792_428_1, 0.326_072_577_431_273_07),
    (0.930_568_155_797_026_3, 0.173_927_422_568_726_93),
];

/// The board's modes on a regular grid: the displacement of each at every
/// node that moves, and its reactions on what holds it.
pub struct BoardFem {
    pub nx: usize,
    pub ny: usize,
    pub hx: f64,
    pub hy: f64,
    /// Index of each grid node among those whose w moves, (nx + 1)·(ny + 1),
    /// or −1.
    node: Vec<i32>,
    pub omega: Vec<f64>,
    n_free: usize,
    /// omega.len() × n_free, each mode in 16 bits re its own scale: half the
    /// memory and the file, 90 dB under the mode's largest movement.
    shapes: Vec<i16>,
    scales: Vec<f32>,
    /// Clamped nodes that carry a force, in metres, and for each mode the
    /// force on them per unit modal displacement, omega.len() × supports.
    pub supports: Vec<(f64, f64)>,
    reactions: Vec<f32>,
    /// Mass of the board (kg) and its area (m²).
    pub mass: f64,
    pub area: f64,
}

impl BoardFem {
    /// Mass-normalised mode shape at (x, y).
    pub fn shape(&self, mode: usize, x: f64, y: f64) -> f64 {
        let (u, v) = (x / self.hx, y / self.hy);
        if u < 0.0 || v < 0.0 || u >= self.nx as f64 || v >= self.ny as f64 {
            return 0.0;
        }
        let (i, j) = (u as usize, v as usize);
        let (fx, fy) = (u - i as f64, v - j as f64);
        let table = &self.shapes[mode * self.n_free..(mode + 1) * self.n_free];
        let at = |a: usize, b: usize| -> f64 {
            let n = self.node[a * (self.ny + 1) + b];
            if n < 0 { 0.0 } else { table[n as usize] as f64 }
        };
        self.scales[mode] as f64 * ((1.0 - fx) * ((1.0 - fy) * at(i, j) + fy * at(i, j + 1)) + fx * ((1.0 - fy) * at(i + 1, j) + fy * at(i + 1, j + 1)))
    }

    /// The nodes that move, in metres, and a mode's mass-normalised
    /// displacement at each of them, in the same order.
    pub fn nodes(&self) -> Vec<(f64, f64)> {
        let mut out = vec![(0.0, 0.0); self.n_free];
        for (id, &n) in self.node.iter().enumerate().filter(|(_, n)| **n >= 0) {
            out[n as usize] = ((id / (self.ny + 1)) as f64 * self.hx, (id % (self.ny + 1)) as f64 * self.hy);
        }
        out
    }

    pub fn at_nodes(&self, mode: usize) -> impl Iterator<Item = f64> + '_ {
        let scale = self.scales[mode] as f64;
        self.shapes[mode * self.n_free..(mode + 1) * self.n_free].iter().map(move |&v| scale * v as f64)
    }

    /// The forces with which a mode pushes on the rim, per unit modal
    /// displacement: (x, y, N).
    pub fn forces(&self, mode: usize) -> Vec<(f64, f64, f64)> {
        let n = self.supports.len();
        self.supports.iter().zip(&self.reactions[mode * n..(mode + 1) * n]).map(|(&(x, y), &f)| (x, y, f as f64)).collect()
    }

    fn build(p: &SoundboardParams) -> Self {
        Self::build_with(p, MASS_OVER, MEMORY)
    }

    /// The modes with another mass matrix (`over`, see [`MASS_OVER`]; −1 is
    /// the consistent one, 0 the lumped one), the slices running side by side
    /// within `memory` bytes.
    fn build_with(p: &SoundboardParams, over: f64, memory: usize) -> Self {
        let st = Structure::new(p);
        let s = p.structure;
        let (nx, ny) = ((p.a / s.step).ceil() as usize, (p.b / s.step).ceil() as usize);
        let (hx, hy) = (p.a / nx as f64, p.b / ny as f64);
        let active: Vec<bool> = (0..nx * ny)
            .map(|c| {
                let (x, y) = (((c / ny) as f64 + 0.5) * hx, ((c % ny) as f64 + 0.5) * hy);
                st.outline.as_ref().is_none_or(|o| o.contains(x, y))
            })
            .collect();
        let is_active = |i: i64, j: i64| i >= 0 && j >= 0 && (i as usize) < nx && (j as usize) < ny && active[i as usize * ny + j as usize];
        let node_id = |i: usize, j: usize| i * (ny + 1) + j;
        // Each node's index among those whose w moves; its dofs (w, θx, θy),
        // −1 when held.
        let mut node = vec![-1i32; (nx + 1) * (ny + 1)];
        let mut held = vec![false; (nx + 1) * (ny + 1)];
        let mut dof = vec![-1i32; 3 * (nx + 1) * (ny + 1)];
        let (mut n_free, mut n) = (0, 0usize);
        for i in 0..=nx {
            for j in 0..=ny {
                let (a, b) = (i as i64, j as i64);
                let around = [is_active(a - 1, b - 1), is_active(a, b - 1), is_active(a - 1, b), is_active(a, b)];
                let (any, all) = (around.iter().any(|&x| x), around.iter().all(|&x| x));
                let id = node_id(i, j);
                held[id] = any && !all;
                if !any || (!all && s.clamped) {
                    continue;
                }
                if all {
                    node[id] = n_free;
                    n_free += 1;
                }
                for d in usize::from(!all)..3 {
                    dof[3 * id + d] = n as i32;
                    n += 1;
                }
            }
        }
        // Corners in the order (0,0), (1,0), (0,1), (1,1).
        let corners = |c: usize| -> [usize; 4] {
            let (i, j) = (c / ny, c % ny);
            [node_id(i, j), node_id(i + 1, j), node_id(i, j + 1), node_id(i + 1, j + 1)]
        };
        let elements: Vec<usize> = (0..nx * ny).filter(|&c| active[c]).collect();
        let global = |c: usize, l: usize| -> Option<usize> {
            let v = dof[3 * corners(c)[l / 3] + l % 3];
            (v >= 0).then_some(v as usize)
        };
        let mut band = 0;
        for &c in &elements {
            let used: Vec<usize> = (0..12).filter_map(|l| global(c, l)).collect();
            if let (Some(lo), Some(hi)) = (used.iter().min(), used.iter().max()) {
                band = band.max(hi - lo);
            }
        }
        // Tables at the integration points: curvatures (κxx, κyy, κxy) and
        // assumed shears (γx, γy) per dof, shape values per corner. MITC4: γx
        // tied at the middles of the edges along x, γy along y.
        let mut curv = Vec::with_capacity(16 * 12);
        let mut gamma = Vec::with_capacity(16 * 12);
        let mut value = Vec::with_capacity(16 * 4);
        for &(eta, _) in &GAUSS {
            for &(xi, _) in &GAUSS {
                let nx_ = [1.0 - xi, xi, 1.0 - xi, xi];
                let ny_ = [1.0 - eta, 1.0 - eta, eta, eta];
                let dx_ = [-1.0 / hx, 1.0 / hx, -1.0 / hx, 1.0 / hx];
                let dy_ = [-1.0 / hy, -1.0 / hy, 1.0 / hy, 1.0 / hy];
                for k in 0..4 {
                    let (nd_x, nd_y) = (dx_[k] * ny_[k], nx_[k] * dy_[k]);
                    // Shear tied: γx depends on η alone through its edge, γy on ξ.
                    let (gx_w, gx_t) = (dx_[k] * ny_[k], 0.5 * ny_[k]);
                    let (gy_w, gy_t) = (nx_[k] * dy_[k], 0.5 * nx_[k]);
                    value.push(nx_[k] * ny_[k]);
                    curv.push([0.0, 0.0, 0.0]);
                    gamma.push([gx_w, gy_w]);
                    curv.push([nd_x, 0.0, nd_y]);
                    gamma.push([gx_t, 0.0]);
                    curv.push([0.0, nd_y, nd_x]);
                    gamma.push([0.0, gy_t]);
                }
            }
        }
        // Element matrices, 12 × 12 each.
        let element = |c: usize| -> (Vec<f64>, Vec<f64>, f64, [f64; 12]) {
            let (x0, y0) = ((c / ny) as f64 * hx, (c % ny) as f64 * hy);
            let reach = hx.hypot(hy) + s.bridge_width;
            let (cx, cy) = (x0 + 0.5 * hx, y0 + 0.5 * hy);
            let near: Vec<usize> = st
                .bridges
                .iter()
                .enumerate()
                .filter(|(_, b)| {
                    let along = ((cx - b.p.0) * b.dir.0 + (cy - b.p.1) * b.dir.1).clamp(0.0, b.len);
                    (cx - b.p.0 - along * b.dir.0).hypot(cy - b.p.1 - along * b.dir.1) < reach
                })
                .map(|(i, _)| i)
                .collect();
            let (mut ke, mut me, mut mass) = (vec![0.0; 144], vec![0.0; 144], 0.0);
            for (g2, &(eta, w2)) in GAUSS.iter().enumerate() {
                for (g1, &(xi, w1)) in GAUSS.iter().enumerate() {
                    let g = g2 * 4 + g1;
                    let sec = st.section(x0 + xi * hx, y0 + eta * hy, &near);
                    let (d, sh) = (sec.d, sec.shear);
                    let w = w1 * w2 * hx * hy;
                    mass += w * sec.rho;
                    let (cq, gq, vq) = (&curv[g * 12..(g + 1) * 12], &gamma[g * 12..(g + 1) * 12], &value[g * 4..(g + 1) * 4]);
                    for i in 0..12 {
                        let (b, e) = (cq[i], gq[i]);
                        let db = [d[0] * b[0] + d[1] * b[1] + d[2] * b[2], d[1] * b[0] + d[3] * b[1] + d[4] * b[2], d[2] * b[0] + d[4] * b[1] + d[5] * b[2]];
                        let se = [sh[0] * e[0] + sh[1] * e[1], sh[1] * e[0] + sh[2] * e[1]];
                        for j in 0..12 {
                            let (bj, ej) = (cq[j], gq[j]);
                            ke[i * 12 + j] += w * (db[0] * bj[0] + db[1] * bj[1] + db[2] * bj[2] + se[0] * ej[0] + se[1] * ej[1]);
                            if i % 3 == j % 3 {
                                let m = if i % 3 == 0 { sec.rho } else { sec.inertia };
                                me[i * 12 + j] += w * m * vq[i / 3] * vq[j / 3];
                            }
                        }
                    }
                }
            }
            // The mass the solver uses: the consistent one (as integrated above)
            // makes these elements too stiff, the lumped one less so, and
            // (1 + β)·lumped − β·consistent cancels the error's leading term.
            let mut lumped = [0.0; 12];
            for i in 0..12 {
                let row: f64 = (0..12).map(|j| me[i * 12 + j]).sum();
                for j in 0..12 {
                    me[i * 12 + j] *= -over;
                }
                me[i * 12 + i] += (1.0 + over) * row;
                lumped[i] = row;
            }
            (ke, me, mass, lumped)
        };
        let matrices = crate::par::map(elements.len(), |e| element(elements[e]));
        let (mut k, mut m) = (Band::new(n, band), Band::new(n, band));
        let total_mass: f64 = matrices.iter().map(|x| x.2).sum();
        let mut lumped = vec![0.0; n];
        for (&c, (ke, me, _, rows)) in elements.iter().zip(&matrices) {
            for a in 0..12 {
                let Some(ga) = global(c, a) else { continue };
                lumped[ga] += rows[a];
                for b in 0..12 {
                    let Some(gb) = global(c, b) else { continue };
                    if ga <= gb {
                        k.add(ga, gb, ke[a * 12 + b]);
                        m.add(ga, gb, me[a * 12 + b]);
                    }
                }
            }
        }
        // The ledge: on a board that is not clamped, a spring on each held
        // node's rotations, for the length of edge it stands for (half of each
        // grid side beside it that parts the board from the rim).
        if !s.clamped && s.edge_spring > 0.0 {
            for i in 0..=nx {
                for j in 0..=ny {
                    let id = node_id(i, j);
                    if !held[id] {
                        continue;
                    }
                    let (a, b) = (i as i64, j as i64);
                    let parts = |c: [(i64, i64); 2]| is_active(c[0].0, c[0].1) != is_active(c[1].0, c[1].1);
                    let edge = 0.5
                        * (hx * (parts([(a, b - 1), (a, b)]) as u8 as f64 + parts([(a - 1, b - 1), (a - 1, b)]) as u8 as f64)
                            + hy * (parts([(a - 1, b), (a, b)]) as u8 as f64 + parts([(a - 1, b - 1), (a, b - 1)]) as u8 as f64));
                    for d in 1..3 {
                        if let Ok(g) = usize::try_from(dof[3 * id + d]) {
                            k.add(g, g, s.edge_spring * edge);
                        }
                    }
                }
            }
        }
        // The strings' hold: a spring under each key's bridge point, shared
        // between the corners of its element as the shape is read there.
        if s.strings {
            for (i, &hold) in s.hold.0.iter().enumerate() {
                let (x, y) = p.bridge_point(21 + i as u8);
                let (u, v) = (x / hx, y / hy);
                if hold <= 0.0 || u < 0.0 || v < 0.0 || u >= nx as f64 || v >= ny as f64 {
                    continue;
                }
                let (ci, cj) = (u as usize, v as usize);
                if !active[ci * ny + cj] {
                    continue;
                }
                let (fx, fy) = (u - ci as f64, v - cj as f64);
                let share = [(1.0 - fx) * (1.0 - fy), fx * (1.0 - fy), (1.0 - fx) * fy, fx * fy];
                let c = ci * ny + cj;
                for a in 0..4 {
                    let Some(ga) = global(c, 3 * a) else { continue };
                    for b in 0..4 {
                        let Some(gb) = global(c, 3 * b) else { continue };
                        if ga <= gb {
                            k.add(ga, gb, hold as f64 * share[a] * share[b]);
                        }
                    }
                }
            }
        }
        // Their grip on the bridge's top: a stiffness on the board's slope
        // along each key's strings, at its bridge point.
        if s.strings && s.strings_grip {
            for (i, &grip) in s.grip.0.iter().enumerate() {
                let note = 21 + i as u8;
                let (x, y) = p.bridge_point(note);
                let (u, v) = (x / hx, y / hy);
                if grip <= 0.0 || u < 0.0 || v < 0.0 || u >= nx as f64 || v >= ny as f64 {
                    continue;
                }
                let (ci, cj) = (u as usize, v as usize);
                if !active[ci * ny + cj] {
                    continue;
                }
                let slant = if note >= p.main_bridge_from { p.string_slant(note as f64) } else { 0.0 };
                let dir = [slant.cos(), slant.sin()];
                let arm = st.top_arm(x, y, dir[0], dir[1]);
                let kappa = grip as f64 * arm * arm;
                let (fx, fy) = (u - ci as f64, v - cj as f64);
                let share = [(1.0 - fx) * (1.0 - fy), fx * (1.0 - fy), (1.0 - fx) * fy, fx * fy];
                let c = ci * ny + cj;
                for a in 0..4 {
                    for da in 0..2 {
                        let Some(ga) = global(c, 3 * a + 1 + da) else { continue };
                        for b in 0..4 {
                            for db in 0..2 {
                                let Some(gb) = global(c, 3 * b + 1 + db) else { continue };
                                if ga <= gb {
                                    k.add(ga, gb, kappa * share[a] * share[b] * dir[da] * dir[db]);
                                }
                            }
                        }
                    }
                }
            }
        }
        // Slices of 400 Hz up to the corner, halved until none holds more than
        // SLICE modes: a slice's work and memory grow with its count.
        let top = TAU * s.below;
        let slices = ((s.below / 400.0).ceil() as usize).max(1);
        let ldl_bytes = n * (band + 1) * 8;
        let side = (memory.saturating_sub(2 * ldl_bytes) / ldl_bytes.max(1)).max(1);
        let count_below = |w: f64| if w <= 0.0 { 0 } else { Ldl::new(&k, &m, w * w).below() };
        let mut edges: Vec<(f64, usize)> = {
            let w: Vec<f64> = (0..=slices).map(|i| top * i as f64 / slices as f64).collect();
            let c = crate::par::map_limited(w.len(), side, |i| count_below(w[i]));
            w.into_iter().zip(c).collect()
        };
        loop {
            let wide: Vec<f64> = edges.windows(2).filter(|e| e[1].1 - e[0].1 > SLICE && e[1].0 - e[0].0 > TAU).map(|e| 0.5 * (e[0].0 + e[1].0)).collect();
            if wide.is_empty() {
                break;
            }
            let c = crate::par::map_limited(wide.len(), side, |i| count_below(wide[i]));
            edges.extend(wide.into_iter().zip(c));
            edges.sort_by(|a, b| a.0.total_cmp(&b.0));
        }
        // Lanczos keeps two vectors a step, some 2·count + 40 steps.
        let slice_bytes = ldl_bytes + 2 * (2 * SLICE + 40) * n * 8;
        let side = (memory.saturating_sub(2 * ldl_bytes) / slice_bytes.max(1)).max(1);
        let pairs = crate::par::map_limited(edges.len() - 1, side, |i| slice(&k, &m, edges[i].0.powi(2), edges[i + 1].0.powi(2), edges[i + 1].1 - edges[i].1, i as u64 + 1));
        let mut found: Vec<(f64, Vec<f64>)> = pairs.into_iter().flatten().collect();
        found.sort_by(|x, y| x.0.total_cmp(&y.0));
        // Each shape normalised on the lumped mass, Σ m·φ² = 1 over the nodes:
        // the nodes then move as the plate's own mode does, where the mass
        // the solver uses would have them 0.3 dB low at 3 kHz and 1 dB at 8.
        // And a sign of its own, which the solver leaves to chance: upwards at
        // the first node that moves by half its largest movement or more. What
        // gives each mode a phase of its own (the case's field) then does not
        // change with the slices.
        let moving: Vec<usize> = (0..node.len()).filter(|&id| node[id] >= 0).map(|id| dof[3 * id] as usize).collect();
        for (_, v) in &mut found {
            let norm = v.iter().zip(&lumped).map(|(x, m)| m * x * x).sum::<f64>().sqrt();
            let most = moving.iter().fold(0.0f64, |m, &i| m.max(v[i].abs()));
            let down = moving.iter().find(|&&i| v[i].abs() >= 0.5 * most).is_some_and(|&i| v[i] < 0.0);
            let scale = if down { -1.0 / norm } else { 1.0 / norm };
            v.iter_mut().for_each(|x| *x *= scale);
        }
        let count = found.len();
        // Reactions: F = −K_cf·φ at the held w dofs (the plate's equation
        // there, inertia of the held dofs left out).
        let mut supports = Vec::new();
        let mut support_of = HashMap::new();
        for i in 0..=nx {
            for j in 0..=ny {
                if held[node_id(i, j)] {
                    support_of.insert(node_id(i, j), supports.len());
                    supports.push((i as f64 * hx, j as f64 * hy));
                }
            }
        }
        let mut reactions = vec![0.0f32; count * supports.len()];
        let per_mode: Vec<Vec<f32>> = crate::par::map(count, |mode| {
            let phi = &found[mode].1;
            let mut out = vec![0.0f64; supports.len()];
            for (&c, (ke, _, _, _)) in elements.iter().zip(&matrices) {
                for (corner, id) in corners(c).iter().enumerate() {
                    let Some(&sup) = support_of.get(id) else { continue };
                    let row = corner * 3;
                    for l in 0..12 {
                        if let Some(g) = global(c, l) {
                            out[sup] -= ke[row * 12 + l] * phi[g];
                        }
                    }
                }
            }
            out.into_iter().map(|x| x as f32).collect()
        });
        for (mode, r) in per_mode.iter().enumerate() {
            reactions[mode * supports.len()..(mode + 1) * supports.len()].copy_from_slice(r);
        }
        let omega = found.iter().map(|x| x.0.max(0.0).sqrt()).collect();
        let mut shapes = vec![0i16; count * n_free as usize];
        let mut scales = vec![0.0f32; count];
        for (mode, (_, v)) in found.iter().enumerate() {
            let table = &mut shapes[mode * n_free as usize..(mode + 1) * n_free as usize];
            let moving = || (0..node.len()).filter(|&id| node[id] >= 0).map(|id| (node[id] as usize, v[dof[3 * id] as usize]));
            let scale = (moving().fold(0.0f64, |m, (_, x)| m.max(x.abs())) / i16::MAX as f64) as f32;
            scales[mode] = scale;
            for (at, x) in moving() {
                table[at] = (x / scale.max(f32::MIN_POSITIVE) as f64).round() as i16;
            }
        }
        let area = elements.len() as f64 * hx * hy;
        Self { nx, ny, hx, hy, node, omega, n_free: n_free as usize, shapes, scales, supports, reactions, mass: total_mass, area }
    }

    fn write(&self, path: &std::path::Path) -> std::io::Result<()> {
        let mut out: Vec<u8> = Vec::with_capacity(self.shapes.len() * 2 + self.scales.len() * 4 + self.reactions.len() * 4 + self.node.len() * 4 + 1024);
        for v in [self.nx, self.ny, self.n_free, self.omega.len(), self.supports.len()] {
            out.extend((v as u64).to_le_bytes());
        }
        for v in [self.hx, self.hy, self.mass, self.area] {
            out.extend(v.to_le_bytes());
        }
        self.omega.iter().for_each(|v| out.extend(v.to_le_bytes()));
        self.supports.iter().for_each(|v| {
            out.extend(v.0.to_le_bytes());
            out.extend(v.1.to_le_bytes());
        });
        self.node.iter().for_each(|v| out.extend(v.to_le_bytes()));
        self.scales.iter().for_each(|v| out.extend(v.to_le_bytes()));
        self.shapes.iter().for_each(|v| out.extend(v.to_le_bytes()));
        self.reactions.iter().for_each(|v| out.extend(v.to_le_bytes()));
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        // Whole or nothing: another process may be reading the same file.
        let tmp = path.with_extension(format!("tmp{}", std::process::id()));
        std::fs::write(&tmp, out)?;
        std::fs::rename(&tmp, path)
    }

    fn read(path: &std::path::Path) -> Option<Self> {
        let data = std::fs::read(path).ok()?;
        let mut at = 0;
        let mut take = |n: usize| -> Option<&[u8]> {
            let s = data.get(at..at + n)?;
            at += n;
            Some(s)
        };
        let mut head = [0usize; 5];
        for h in &mut head {
            *h = u64::from_le_bytes(take(8)?.try_into().ok()?) as usize;
        }
        let [nx, ny, n_free, count, nsup] = head;
        let float = |s: &[u8]| s.as_chunks::<8>().0.iter().map(|c| f64::from_le_bytes(*c)).collect::<Vec<f64>>();
        let single = |s: &[u8]| s.as_chunks::<4>().0.iter().map(|c| f32::from_le_bytes(*c)).collect::<Vec<f32>>();
        let scalars = float(take(32)?);
        let omega = float(take(count * 8)?);
        let sup = float(take(nsup * 16)?);
        let node: Vec<i32> = take((nx + 1) * (ny + 1) * 4)?.as_chunks::<4>().0.iter().map(|c| i32::from_le_bytes(*c)).collect();
        let scales = single(take(count * 4)?);
        let shapes: Vec<i16> = take(count * n_free * 2)?.as_chunks::<2>().0.iter().map(|c| i16::from_le_bytes(*c)).collect();
        let reactions = single(take(count * nsup * 4)?);
        Some(Self {
            nx,
            ny,
            hx: scalars[0],
            hy: scalars[1],
            node,
            omega,
            n_free,
            shapes,
            scales,
            supports: sup.as_chunks::<2>().0.iter().map(|c| (c[0], c[1])).collect(),
            reactions,
            mass: scalars[2],
            area: scalars[3],
        })
    }
}

/// In-place FFT of a power-of-two length, `stride` apart.
fn fft(x: &mut [C64], n: usize, start: usize, stride: usize, inverse: bool) {
    let at = |i: usize| start + i * stride;
    let mut j = 0;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j |= bit;
        if i < j {
            x.swap(at(i), at(j));
        }
    }
    let mut len = 2;
    while len <= n {
        let sign = if inverse { 1.0 } else { -1.0 };
        let step = C64::polar(1.0, sign * TAU / len as f64);
        for block in (0..n).step_by(len) {
            let mut w = C64::ONE;
            for k in 0..len / 2 {
                let (a, b) = (x[at(block + k)], x[at(block + k + len / 2)] * w);
                x[at(block + k)] = a + b;
                x[at(block + k + len / 2)] = a - b;
                w = w * step;
            }
        }
        len *= 2;
    }
}

fn fft2(x: &mut [C64], n1: usize, n2: usize, inverse: bool) {
    for i in 0..n1 {
        fft(x, n2, i * n2, 1, inverse);
    }
    for j in 0..n2 {
        fft(x, n1, j, n2, inverse);
    }
}

/// ∫∫ φ(x)·(e^{−ikR}/R − β·e^{−ikR'}/R')·φ(x') dS dS' over a grid of cells
/// dx × dy, R' = √(R² + depth²). The cell on itself is that of a disc of its
/// area, 2π(1 − e^{−ika})/(ik). By FFT on the doubled grid.
#[allow(clippy::too_many_arguments)]
fn self_radiation(phi: &[f64], nx: usize, ny: usize, dx: f64, dy: f64, k: f64, depth: f64, beta: f64) -> C64 {
    let (n1, n2) = ((2 * nx).next_power_of_two(), (2 * ny).next_power_of_two());
    let ds = dx * dy;
    let disc = (ds / std::f64::consts::PI).sqrt();
    let mut kernel = vec![C64::ZERO; n1 * n2];
    for i in 0..n1 {
        let di = if i < n1 / 2 { i as f64 } else { i as f64 - n1 as f64 };
        for j in 0..n2 {
            let dj = if j < n2 / 2 { j as f64 } else { j as f64 - n2 as f64 };
            let r = (di * dx).hypot(dj * dy);
            let direct = if i == 0 && j == 0 {
                let e = C64::polar(1.0, -k * disc);
                let num = C64::new(1.0 - e.re, -e.im);
                let over_ik = C64::new(num.im / k, -num.re / k);
                over_ik.scale(TAU / ds)
            } else {
                C64::polar(1.0 / r, -k * r)
            };
            let image = if beta != 0.0 {
                let rb = r.hypot(depth);
                C64::polar(beta / rb, -k * rb)
            } else {
                C64::ZERO
            };
            kernel[i * n2 + j] = direct - image;
        }
    }
    let mut field = vec![C64::ZERO; n1 * n2];
    for i in 0..nx {
        for j in 0..ny {
            field[i * n2 + j] = C64::new(phi[i * ny + j], 0.0);
        }
    }
    fft2(&mut kernel, n1, n2, false);
    fft2(&mut field, n1, n2, false);
    for (a, b) in field.iter_mut().zip(&kernel) {
        *a = *a * *b;
    }
    fft2(&mut field, n1, n2, true);
    let scale = ds * ds / (n1 * n2) as f64;
    let mut sum = C64::ZERO;
    for i in 0..nx {
        for j in 0..ny {
            sum += field[i * n2 + j].scale(phi[i * ny + j] * scale);
        }
    }
    sum
}

/// Each mode's air: (added mass, resistance) on its unit modal mass, so that
/// (1 + m)·q̈ + r·q̇ + ω²·q = F. Rayleigh's integral of the mode on itself, on
/// both faces, the back one in antiphase as the microphones hear it:
/// Z = 2·(iωρ₀/2π)·∫∫Φ·(e^{−ikR}/R − β·e^{−ikR'}/R')·Φ' = r + iω·m. The
/// coupling between modes is left out.
pub fn air_on(fem: &BoardFem, p: &SoundboardParams, rho0: f64, c0: f64) -> Arc<Vec<(f64, f64)>> {
    type Air = Arc<Vec<(f64, f64)>>;
    type AirCache = HashMap<(u64, u64, u64), Air>;
    static MEMORY: OnceLock<Mutex<AirCache>> = OnceLock::new();
    let id = (key(p), p.back_depth.to_bits(), p.back_gain.to_bits());
    let memory = MEMORY.get_or_init(Default::default);
    let mut held = memory.lock().unwrap_or_else(|e| e.into_inner());
    held.entry(id)
        .or_insert_with(|| {
            // Beside the modes on disk: some seconds of work for a board built up to 8 kHz.
            const VERSION: u32 = 1;
            let text = format!("{VERSION} {:016x} {:016x} {:016x} {:016x} {:016x}", id.0, id.1, id.2, rho0.to_bits(), c0.to_bits());
            let hash = text.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ b as u64).wrapping_mul(0x0000_0100_0000_01b3));
            let path = cache_dir().map(|d| d.join(format!("{:016x}-air-{hash:016x}.bin", id.0)));
            let read = |path: &std::path::Path| -> Option<Vec<(f64, f64)>> {
                let data = std::fs::read(path).ok()?;
                let values: Vec<f64> = data.as_chunks::<8>().0.iter().map(|c| f64::from_le_bytes(*c)).collect();
                (data.len() == 16 * fem.omega.len()).then(|| values.as_chunks::<2>().0.iter().map(|c| (c[0], c[1])).collect())
            };
            Arc::new(path.as_deref().and_then(read).unwrap_or_else(|| {
                let air = air_of_modes(fem, p, rho0, c0);
                if let Some(path) = &path {
                    let bytes: Vec<u8> = air.iter().flat_map(|&(m, r)| [m, r]).flat_map(f64::to_le_bytes).collect();
                    let tmp = path.with_extension(format!("tmp{}", std::process::id()));
                    let _ = std::fs::write(&tmp, bytes).and_then(|_| std::fs::rename(&tmp, path));
                }
                air
            }))
        })
        .clone()
}

/// From this frequency (Hz) a mode's air is computed on the elements' nodes.
const AIR_FINE: f64 = 3000.0;

fn air_of_modes(fem: &BoardFem, p: &SoundboardParams, rho0: f64, c0: f64) -> Vec<(f64, f64)> {
    const STEP: f64 = 0.02;
    crate::par::map(fem.omega.len(), |mode| {
        let w = fem.omega[mode];
        // A grid that holds the plate's shortest waves, those across the
        // grain, 7 cm long at 3 kHz and 3.4 cm at 8 kHz: cells of 2 cm below
        // AIR_FINE, the elements' own nodes above when they are closer.
        let nodes = w >= TAU * AIR_FINE && fem.hx.max(fem.hy) < STEP;
        let (nx, ny) = if nodes { (fem.nx, fem.ny) } else { ((p.a / STEP).ceil() as usize, (p.b / STEP).ceil() as usize) };
        let (dx, dy, at) = if nodes { (fem.hx, fem.hy, 0.0) } else { (p.a / nx as f64, p.b / ny as f64, 0.5) };
        let mut phi = vec![0.0; nx * ny];
        for i in 0..nx {
            for j in 0..ny {
                phi[i * ny + j] = fem.shape(mode, (i as f64 + at) * dx, (j as f64 + at) * dy);
            }
        }
        let s = self_radiation(&phi, nx, ny, dx, dy, w / c0, p.back_depth, p.back_gain);
        (rho0 * s.re / std::f64::consts::PI, -w * rho0 * s.im / std::f64::consts::PI)
    })
}

/// What the modes depend on, as a hash (the crown only moves their
/// frequencies afterwards, in [`crate::soundboard::Soundboard::new`]).
fn key(p: &SoundboardParams) -> u64 {
    const VERSION: u32 = 5;
    // (The strings' sections move where the strings hold the bridge; none
    // leaves the hash as it was before they existed.)
    let sections = if p.string_sections.iter().any(|s| s.1 > 0.0) { format!(" {:?}", p.string_sections) } else { String::new() };
    // (Nor do the bridges' measured points, which move the bridges.)
    let sections = if p.bridge_keys.iter().any(|k| k.0 >= 21.0) { format!("{sections} {:?}", p.bridge_keys) } else { sections };
    // (Nor does the ledge's spring while it is off.)
    let structure = format!("{:?}", BoardStructure { enabled: true, ..p.structure });
    let structure = if p.structure.edge_spring == 0.0 { structure.replace(" edge_spring: 0.0,", "") } else { structure };
    // (Nor do the pins while they do not give.)
    let structure = if p.structure.grip_pin_stiffness == 0.0 { structure.replace(" grip_pin_stiffness: 0.0,", "") } else { structure };
    let text = format!(
        "{VERSION} {structure} {} {} {:?} {:?} {:?} {} {} {}{sections}",
        p.a,
        p.b,
        p.outline,
        p.treble_bridge,
        p.bass_bridge,
        p.bass_bridge_bow,
        p.main_string_slant,
        p.main_bridge_from
    );
    text.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ b as u64).wrapping_mul(0x0000_0100_0000_01b3))
}

fn cache_dir() -> Option<std::path::PathBuf> {
    let var = |name: &str| std::env::var_os(name).filter(|v| !v.is_empty()).map(std::path::PathBuf::from);
    var("XDG_CACHE_HOME").or_else(|| var("HOME").map(|h| h.join(".cache"))).or_else(|| var("LOCALAPPDATA")).map(|d| d.join("unsampled-piano").join("boards"))
}

/// The structure's frequencies (Hz) with another mass matrix (−1: consistent,
/// 0: lumped, 0.5: the one in use), computed afresh within `memory` bytes: for
/// checking the elements against a finer grid (`examples/board_fem.rs`).
pub fn frequencies_with(p: &SoundboardParams, over: f64, memory: usize) -> Vec<f64> {
    BoardFem::build_with(p, over, memory).omega.iter().map(|w| w / TAU).collect()
}

/// The modes of this structure: from memory, from the disk, or computed.
pub fn board(p: &SoundboardParams) -> Arc<BoardFem> {
    static MEMORY: OnceLock<Mutex<HashMap<u64, Arc<BoardFem>>>> = OnceLock::new();
    let k = key(p);
    let memory = MEMORY.get_or_init(Default::default);
    // Held while computing: two builds of the same board wait for one.
    let mut held = memory.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(b) = held.get(&k) {
        return b.clone();
    }
    let path = cache_dir().map(|d| d.join(format!("{k:016x}.bin")));
    let board = path.as_deref().and_then(BoardFem::read).unwrap_or_else(|| {
        let b = BoardFem::build(p);
        if let Some(path) = &path {
            let _ = b.write(path);
        }
        b
    });
    let board = Arc::new(board);
    held.insert(k, board.clone());
    board
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A square isotropic plate: no ribs, no bridges, no outline.
    fn plain(side: f64, step: f64, below: f64) -> SoundboardParams {
        let mut s = BoardStructure::STEINWAY_D;
        s.enabled = true;
        s.step = step;
        s.below = below;
        (s.spruce_el, s.spruce_er, s.spruce_g, s.spruce_nu) = (1e10, 1e10, 1e10 / 2.6, 0.3);
        (s.spruce_gl, s.spruce_gr) = (1e10 / 2.6, 1e10 / 2.6);
        s.spruce_density = 400.0;
        (s.plate_center, s.plate_edge) = (0.01, 0.01);
        s.ribs = [(0.0, 0.0, 0.0, 0.0, 0.0, 0.0); RIB_POINTS];
        s.bridge_width = 0.0;
        SoundboardParams { a: side, b: side, outline: [(0.0, 0.0); crate::soundboard::OUTLINE_POINTS], structure: s, ..SoundboardParams::GRAND_2M }
    }

    #[test]
    fn a_clamped_square_has_its_known_modes() {
        let p = plain(1.0, 0.0125, 700.0);
        let fem = BoardFem::build(&p);
        let d: f64 = 1e10 * 1e-6 / 12.0 / (1.0 - 0.09);
        let unit = (d / (400.0 * 0.01)).sqrt();
        // Leissa: λ = ωa²√(ρh/D) for the clamped square.
        for (w, known) in fem.omega.iter().zip([35.985, 73.394, 73.394, 108.22, 131.58, 132.20]) {
            assert!((w / unit / known - 1.0).abs() < 0.005, "{} against {known}", w / unit);
        }
    }

    /// The ledge's spring takes the square from simply supported (Leissa's
    /// 2π² for its first mode) to clamped (35.985) as it stiffens, by way of
    /// every board in between.
    #[test]
    fn the_ledges_spring_runs_from_supported_to_clamped() {
        let d: f64 = 1e10 * 1e-6 / 12.0 / (1.0 - 0.09);
        let unit = (d / (400.0 * 0.01)).sqrt();
        let first = |spring: f64| {
            let mut p = plain(1.0, 0.0125, 120.0);
            (p.structure.clamped, p.structure.edge_spring) = (false, spring);
            BoardFem::build(&p).omega[0] / unit
        };
        let (free, mid, held) = (first(0.0), first(10.0 * d), first(1e8));
        assert!((free / (2.0 * std::f64::consts::PI.powi(2)) - 1.0).abs() < 0.005, "{free}");
        assert!((held / 35.985 - 1.0).abs() < 0.01, "{held}");
        assert!(free + 2.0 < mid && mid + 2.0 < held, "{free} {mid} {held}");
    }

    /// Five elements to the wavelength: the mass in use keeps the modes a
    /// finer grid gives, where the consistent one puts them 10 % too high.
    #[test]
    fn a_coarse_grid_keeps_its_high_modes() {
        let fine = BoardFem::build(&plain(1.0, 0.0125, 1500.0));
        let p = plain(1.0, 0.05, 1500.0);
        let rms = |b: &BoardFem| {
            let n = fine.omega.len().min(b.omega.len());
            (fine.omega[..n].iter().zip(&b.omega).map(|(f, c)| (c / f - 1.0).powi(2)).sum::<f64>() / n as f64).sqrt()
        };
        let (coarse, consistent) = (rms(&BoardFem::build(&p)), rms(&BoardFem::build_with(&p, -1.0, MEMORY)));
        assert!(fine.omega.len() > 30 && coarse < 0.03 && consistent > 2.0 * coarse, "{coarse} against {consistent}");
    }

    #[test]
    fn the_slices_miss_no_mode() {
        let p = plain(1.0, 0.025, 1200.0);
        let fem = BoardFem::build(&p);
        // The dense pencil, on the same matrices through a smaller board: the
        // count of modes below the top against a separate inertia is what
        // each slice checks; here their frequencies must also be sorted and
        // each slice full.
        let d: f64 = 1e10 * 1e-6 / 12.0 / (1.0 - 0.09);
        let density = 1.0 / (4.0 * std::f64::consts::PI) * (4.0 / d).sqrt();
        let expected = density * fem.omega.last().unwrap();
        assert!(fem.omega.len() as f64 > 0.6 * expected && (fem.omega.len() as f64) < 1.2 * expected, "{} against {expected}", fem.omega.len());
        assert!(fem.omega.windows(2).all(|w| w[0] <= w[1]));
    }

    #[test]
    fn the_reactions_carry_the_plates_inertia() {
        let p = plain(1.0, 0.025, 400.0);
        let fem = BoardFem::build(&p);
        // Σ F = ω²·∫ρh·Φ, on the plate's own grid.
        for mode in 0..fem.omega.len().min(6) {
            let total: f64 = fem.forces(mode).iter().map(|f| f.2).sum();
            let (mut integral, n) = (0.0, 200);
            for i in 0..n {
                for j in 0..n {
                    integral += fem.shape(mode, (i as f64 + 0.5) / n as f64, (j as f64 + 0.5) / n as f64) / (n * n) as f64;
                }
            }
            let inertia = fem.omega[mode].powi(2) * 4.0 * integral;
            let scale = fem.omega[mode].powi(2) * 4.0f64.sqrt();
            assert!((total - inertia).abs() < 0.02 * scale, "mode {mode}: {total} against {inertia}");
        }
    }

    #[test]
    fn a_rib_stiffens_along_itself() {
        // A strip of 2 cm spruce on 9 mm, along x: stiff along x, as the rib's
        // own bending about the stack's neutral plane says.
        let s = BoardStructure::STEINWAY_D;
        let q = rotated(s.spruce_el, s.spruce_er, s.spruce_g, s.spruce_nu, 1.0, 0.0);
        let plate = rotated(s.spruce_el, s.spruce_er, s.spruce_g, s.spruce_nu, 0.0, 1.0);
        let layer = |q, z0, z1| Layer { density: 390.0, q, shear: [1.0; 3], z0, z1 };
        let sec = reduce(&[layer(plate, 0.0, 0.009), layer(q, -0.02, 0.0)]);
        let alone = s.spruce_el * 0.02f64.powi(3) / 12.0;
        assert!(sec.d[0] > alone && sec.d[0] < 2.0 * alone, "{} against {alone}", sec.d[0]);
        assert!((sec.rho - 390.0 * 0.029).abs() < 1e-9);
        // One layer: the plate's own inertia about its middle.
        let one = reduce(&[layer(q, 0.0, 0.01)]);
        assert!((one.inertia - 390.0 * 0.01f64.powi(3) / 12.0).abs() < 1e-12);
    }

    /// A spring k under the middle of a plate raises its first mode as k·Φ²
    /// says, to first order, and leaves a board without strings as it was.
    #[test]
    fn the_strings_hold_raises_the_first_mode() {
        let mut p = plain(0.6, 0.02, 600.0);
        p.treble_bridge = [(0.5, 0.5); 5];
        p.bass_bridge = [(0.5, 0.5); 2];
        let bare = BoardFem::build(&p);
        let k = 2000.0;
        let mut hold = StringHold::default();
        hold.0[39] = k as f32;
        p.structure.hold = hold;
        assert_eq!(BoardFem::build(&p).omega[0], bare.omega[0], "the hold acts only with the strings on");
        p.structure.strings = true;
        let held = BoardFem::build(&p);
        let (x, y) = p.bridge_point(60);
        let expected = (bare.omega[0].powi(2) + k * bare.shape(0, x, y).powi(2)).sqrt();
        assert!(held.omega[0] > bare.omega[0] * 1.001, "{} against {}", held.omega[0], bare.omega[0]);
        assert!((held.omega[0] / expected - 1.0).abs() < 2e-3, "{} against {expected}", held.omega[0]);
    }

    /// The strings' grip holds the board's slope under the bridge, not its
    /// movement: it raises the first mode as κ·(∂Φ/∂s)² says, to first order,
    /// s along the strings and κ their stiffness times the square of the
    /// height of the stack's top over its neutral plane.
    #[test]
    fn the_strings_grip_raises_a_mode_that_tilts_the_bridge() {
        let mut p = plain(0.6, 0.02, 600.0);
        p.treble_bridge = [(0.3, 0.3); 5];
        p.bass_bridge = [(0.3, 0.3); 2];
        p.structure.strings = true;
        let bare = BoardFem::build(&p);
        let (x, y) = p.bridge_point(60);
        let (sin, cos) = p.string_slant(60.0).sin_cos();
        let slope = (bare.shape(0, x + 0.02 * cos, y + 0.02 * sin) - bare.shape(0, x - 0.02 * cos, y - 0.02 * sin)) / 0.04;
        let arm = Structure::new(&p).top_arm(x, y, cos, sin);
        assert!(arm >= 0.005 - 1e-12, "{arm}");
        let kappa = 0.01 * bare.omega[0].powi(2) / (slope * slope);
        let mut grip = StringHold::default();
        grip.0[39] = (kappa / (arm * arm)) as f32;
        p.structure.grip = grip;
        assert_eq!(BoardFem::build(&p).omega[0], bare.omega[0], "the grip acts only when switched on");
        p.structure.strings_grip = true;
        let held = BoardFem::build(&p);
        // A little under the first order: the plate gives way around a moment at a point.
        let share = (held.omega[0].powi(2) - bare.omega[0].powi(2)) / (kappa * slope * slope);
        assert!(share > 0.6 && share < 1.02, "{share}: {} against {}", held.omega[0], bare.omega[0]);
    }

    /// A feathered rib keeps its height up to the notch and ends at its tip;
    /// without the feather, the parabola as before.
    #[test]
    fn a_feathered_rib_ends_at_its_tip() {
        let mut p = plain(1.0, 0.02, 300.0);
        p.structure.ribs[0] = (0.1, 0.5, 0.9, 0.5, 0.035, 0.02);
        (p.structure.rib_width_treble, p.structure.rib_width_bass) = (0.025, 0.025);
        let height = |p: &SoundboardParams, x: f64| Structure::new(p).section(x, 0.5, &[]).rho / 400.0 - 0.01;
        assert!((height(&p, 0.5) - 0.025).abs() < 1e-9 && (height(&p, 0.1001) - 0.01).abs() < 1e-4, "the parabola");
        (p.structure.rib_feather, p.structure.rib_tip) = (0.15, 0.004);
        assert!((height(&p, 0.5) - 0.025).abs() < 1e-9 && (height(&p, 0.26) - 0.025).abs() < 1e-9, "full height up to the notch");
        // 10 cm into the notch: the tip and a tenth of what is cut.
        let into = 0.004 + 0.021 * (-2.4f64).exp();
        assert!((height(&p, 0.15) - into).abs() < 1e-6 && (height(&p, 0.85) - into).abs() < 1e-6, "{} against {into}", height(&p, 0.15));
        assert!(height(&p, 0.101) < 0.0047);
    }

    /// The ring joins the main bridge's lowest point to the bass bridge's by
    /// an arc that stands as far from their chord as asked, on the tail's side.
    #[test]
    fn the_ring_joins_the_two_bridges() {
        let mut p = SoundboardParams { a: 2.124, b: 1.46, main_bridge_from: 41, treble_bridge: [(0.0443, 0.048), (0.0809, 0.202), (0.1596, 0.38), (0.3441, 0.579), (0.8023, 0.842)], bass_bridge: [(0.5765, 0.562), (0.8707, 0.753)], ..SoundboardParams::GRAND_2M };
        let apart = Structure::new(&p).bridges.len();
        p.structure.bridge_ring = 0.1;
        let st = Structure::new(&p);
        let ring = &st.bridges[apart..];
        let (p0, p1) = (p.bridge_point_at(41.0, true), p.bridge_point_at(21.0, false));
        let end = |b: &BridgePiece| (b.p.0 + b.dir.0 * b.len, b.p.1 + b.dir.1 * b.len);
        let near = |a: (f64, f64), b: (f64, f64)| (a.0 - b.0).hypot(a.1 - b.1) < 1e-9;
        assert!(ring.len() > 5 && near(ring[0].p, p0) && near(end(ring.last().unwrap()), p1));
        assert!(ring.windows(2).all(|w| near(end(&w[0]), w[1].p)), "one line");
        let chord = (p1.0 - p0.0).hypot(p1.1 - p0.1);
        let off = |q: (f64, f64)| ((q.0 - p0.0) * (p1.1 - p0.1) - (q.1 - p0.1) * (p1.0 - p0.0)) / chord;
        let far = ring.iter().map(|b| off(b.p)).fold(0.0f64, |m, v| if v.abs() > m.abs() { v } else { m });
        assert!((far.abs() - 0.1).abs() < 2e-3, "{far}");
        // On the tail's side: further along the board than the chord's middle.
        let most = ring.iter().map(|b| b.p.0).fold(0.0f64, f64::max);
        assert!(most > 0.5 * (p0.0 + p1.0) + 0.05, "{most}");
    }

    #[test]
    fn the_shape_is_mass_normalised() {
        let p = plain(1.0, 0.025, 400.0);
        let fem = BoardFem::build(&p);
        // On the nodes: the mass each of them carries.
        let n = fem.nx;
        for mode in 0..fem.omega.len().min(4) {
            let mut sum = 0.0;
            for i in 0..n {
                for j in 0..n {
                    sum += fem.shape(mode, i as f64 / n as f64, j as f64 / n as f64).powi(2) / (n * n) as f64;
                }
            }
            assert!((sum * 4.0 - 1.0).abs() < 0.001, "{sum}");
        }
    }

    /// A piston in a baffle, one face: mass 8ρa³/3, resistance ρc·A·(ka)²/2.
    #[test]
    fn a_piston_has_its_known_air() {
        let (a, n) = (0.5f64, 200);
        let d = 2.4 * a / n as f64;
        let mut phi = vec![0.0; n * n];
        let mut area = 0.0;
        for i in 0..n {
            for j in 0..n {
                if ((i as f64 + 0.5) * d - 1.2 * a).hypot((j as f64 + 0.5) * d - 1.2 * a) < a {
                    phi[i * n + j] = 1.0;
                    area += d * d;
                }
            }
        }
        let k = 0.2 / a;
        let s = self_radiation(&phi, n, n, d, d, k, 0.0, 0.0);
        // One face: p = iωρ/(2π)·∫v·e^{−ikR}/R, with ρ = c = 1.
        let mass = s.re / TAU;
        let resistance = -k * s.im / TAU;
        assert!((mass / (8.0 * a.powi(3) / 3.0) - 1.0).abs() < 0.03, "{mass}");
        let known = area * (k * a).powi(2) / 2.0;
        assert!((resistance / known - 1.0).abs() < 0.03, "{resistance} against {known}");
    }

    /// Wallace 1972: a baffled simply supported plate's (1, 1) mode at low
    /// frequency radiates with efficiency 32·k²·a·b/π⁵.
    #[test]
    fn a_plate_mode_has_wallaces_efficiency() {
        let (a, b, nx, ny) = (1.0f64, 0.7f64, 100, 70);
        let (dx, dy) = (a / nx as f64, b / ny as f64);
        let mut phi = vec![0.0; nx * ny];
        let mut norm = 0.0;
        for i in 0..nx {
            for j in 0..ny {
                let v = (std::f64::consts::PI * (i as f64 + 0.5) * dx / a).sin() * (std::f64::consts::PI * (j as f64 + 0.5) * dy / b).sin();
                phi[i * ny + j] = v;
                norm += v * v * dx * dy;
            }
        }
        let k = 0.5;
        let s = self_radiation(&phi, nx, ny, dx, dy, k, 0.0, 0.0);
        let sigma = -k * s.im / TAU / norm;
        let known = 32.0 * k * k * a * b / std::f64::consts::PI.powi(5);
        assert!((sigma / known - 1.0).abs() < 0.05, "{sigma} against {known}");
    }

    /// A mode's sign does not depend on how far the spectrum is solved.
    #[test]
    fn a_mode_keeps_its_sign_whatever_the_slices() {
        let mut p = plain(1.0, 0.05, 500.0);
        p.b = 0.8;
        let (short, long) = (BoardFem::build(&p), BoardFem::build(&SoundboardParams { structure: BoardStructure { below: 1300.0, ..p.structure }, ..p }));
        assert!(short.omega.len() > 6 && long.omega.len() > 2 * short.omega.len());
        for mode in 0..short.omega.len() {
            for (x, y) in [(0.31, 0.47), (0.62, 0.21), (0.83, 0.66)] {
                let (a, b) = (short.shape(mode, x, y), long.shape(mode, x, y));
                assert!((a - b).abs() < 1e-3 * (1.0 + a.abs()), "mode {mode}: {a} against {b}");
            }
        }
    }

    #[test]
    fn the_cache_gives_back_what_was_written() {
        let p = plain(1.0, 0.1, 300.0);
        let fem = BoardFem::build(&p);
        let dir = std::env::temp_dir().join(format!("fem-cache-{}", std::process::id()));
        let path = dir.join("b.bin");
        fem.write(&path).unwrap();
        let back = BoardFem::read(&path).unwrap();
        std::fs::remove_dir_all(&dir).ok();
        assert_eq!(fem.omega, back.omega);
        assert_eq!(fem.shape(0, 0.31, 0.47), back.shape(0, 0.31, 0.47));
        assert_eq!(fem.forces(0), back.forces(0));
    }
}
