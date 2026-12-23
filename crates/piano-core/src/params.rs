//! Per-note physical parameters of the model.
//!
//! Default laws are fitted on Salamander Grand V3 (Yamaha C5, see
//! docs/salamander.md); literature laws are kept for comparison. The string
//! scale (lengths, tensions) is a generic grand-piano scale, not measured.

/// Fundamental of a MIDI note in equal temperament, A4 = `a4` Hz.
pub fn note_freq(note: u8, a4: f64) -> f64 {
    a4 * 2f64.powf((note as f64 - 69.0) / 12.0)
}

/// Inharmonicity B across the keyboard as the sum of a bass and a treble
/// exponential (Rigaud, David & Daudet, JASA 2013).
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize), serde(default))]
pub struct InharmonicityLaw {
    pub a_bass: f64,
    pub b_bass: f64,
    pub a_treble: f64,
    pub b_treble: f64,
}

impl InharmonicityLaw {
    /// Average law with the constants quoted by Renault et al. (DAFx 2022).
    pub const RIGAUD_2013: Self = Self { a_bass: -0.0847, b_bass: -5.82, a_treble: 0.0926, b_treble: -13.64 };
    /// Fitted on Salamander (rms 0.07 in log B).
    pub const SALAMANDER_C5: Self =
        Self { a_bass: -0.111_714, b_bass: -6.107_058, a_treble: 0.088_550, b_treble: -13.495_151 };

    pub fn b(&self, note: u8) -> f64 {
        let m = note as f64;
        (self.a_bass * m + self.b_bass).exp() + (self.a_treble * m + self.b_treble).exp()
    }
}

/// Literature average law, kept for comparison.
pub fn inharmonicity_rigaud(note: u8) -> f64 {
    InharmonicityLaw::RIGAUD_2013.b(note)
}

/// Stretch tuning in cents relative to equal temperament:
/// `a_t·e^{k_t(m−69)} − a_b·e^{−k_b(m−69)} + c`.
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize), serde(default))]
pub struct StretchLaw {
    pub a_t: f64,
    pub k_t: f64,
    pub a_b: f64,
    pub k_b: f64,
    pub c: f64,
}

impl StretchLaw {
    pub const NONE: Self = Self { a_t: 0.0, k_t: 0.0, a_b: 0.0, k_b: 0.0, c: 0.0 };
    /// Fitted on Salamander, C8 excluded (rms 2 cents): −16 c at A0, +25 c at C8.
    pub const SALAMANDER_C5: Self = Self { a_t: 4.224_489, k_t: 0.049_132, a_b: 0.019_494, k_b: 0.135_202, c: -3.708_095 };

    pub fn cents(&self, note: u8) -> f64 {
        let x = note as f64 - 69.0;
        self.a_t * (self.k_t * x).exp() - self.a_b * (-self.k_b * x).exp() + self.c
    }
}

/// Temperaments: how far each note class lies from equal temperament,
/// from how the circle's twelve fifths are tempered. A4 keeps its pitch.
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize), serde(default))]
pub struct TemperamentLaw {
    /// One of [`TemperamentLaw::NAMES`]: 0 equal, 1 Werckmeister III,
    /// 2 Kirnberger III, 3 Vallotti, 4 Young II, 5 quarter-comma meantone,
    /// 6 sixth-comma meantone, 7 Pythagorean, 8 custom (`cents`).
    pub kind: i32,
    /// Note class the temperament is laid on (0 = C … 11 = B): its purest
    /// keys move with it.
    pub key: i32,
    /// The custom temperament (kind 8), laid on C: cents from equal
    /// temperament of C, C♯, D … B.
    pub cents: [f64; 12],
}

/// A pure fifth (3:2), the Pythagorean comma (3¹²:2¹⁹) and the syntonic
/// comma (81:80), in cents.
fn cents_of(ratio: f64) -> f64 {
    1200.0 * ratio.log2()
}

impl TemperamentLaw {
    pub const EQUAL: Self = Self { kind: 0, key: 0, cents: [0.0; 12] };
    pub const NAMES: [&'static str; 9] = [
        "Equal",
        "Werckmeister III",
        "Kirnberger III",
        "Vallotti",
        "Young II",
        "Quarter-comma meantone",
        "Sixth-comma meantone",
        "Pythagorean",
        "Custom",
    ];

    /// The circle's fifths from C (C–G, G–D … F–C), in cents above 700,
    /// as each temperament sets them; one of them (`None`) closes the
    /// circle (the meantones' and the Pythagorean's wolf).
    fn fifths(kind: i32) -> Option<[Option<f64>; 12]> {
        let fifth = cents_of(1.5) - 700.0;
        let (pythagorean, syntonic) = (cents_of(3f64.powi(12) / 2f64.powi(19)), cents_of(81.0 / 80.0));
        let pure = Some(fifth);
        let pc = |x: f64| Some(fifth - x * pythagorean);
        let sc = |x: f64| Some(fifth - x * syntonic);
        Some(match kind {
            // C–G, G–D, D–A and B–F♯ narrowed by a quarter of the Pythagorean comma.
            1 => [pc(0.25), pc(0.25), pc(0.25), pure, pure, pc(0.25), pure, pure, pure, pure, pure, pure],
            // C–G … A–E narrowed by a quarter of the syntonic comma, F♯–C♯
            // by the schisma (closing), the others pure.
            2 => [sc(0.25), sc(0.25), sc(0.25), sc(0.25), pure, pure, None, pure, pure, pure, pure, pure],
            // F–C … E–B narrowed by a sixth of the Pythagorean comma.
            3 => [pc(1.0 / 6.0), pc(1.0 / 6.0), pc(1.0 / 6.0), pc(1.0 / 6.0), pc(1.0 / 6.0), pure, pure, pure, pure, pure, pure, pc(1.0 / 6.0)],
            // C–G … B–F♯ narrowed by a sixth of the Pythagorean comma.
            4 => [pc(1.0 / 6.0), pc(1.0 / 6.0), pc(1.0 / 6.0), pc(1.0 / 6.0), pc(1.0 / 6.0), pc(1.0 / 6.0), pure, pure, pure, pure, pure, pure],
            // E♭ … G♯ narrowed alike, the wolf G♯–E♭.
            5 => {
                let m = sc(0.25);
                [m, m, m, m, m, m, m, m, None, m, m, m]
            }
            6 => {
                let m = sc(1.0 / 6.0);
                [m, m, m, m, m, m, m, m, None, m, m, m]
            }
            7 => [pure, pure, pure, pure, pure, pure, pure, pure, None, pure, pure, pure],
            _ => return None,
        })
    }

    /// Cents from equal temperament of each note class (C = 0 … B = 11),
    /// A unchanged.
    pub fn class_cents(&self) -> [f64; 12] {
        // Laid on C.
        let on_c = match (self.kind, Self::fifths(self.kind)) {
            (8, _) => self.cents,
            (_, None) => return [0.0; 12],
            (_, Some(f)) => {
                let known: f64 = f.iter().flatten().sum();
                let mut c = [0.0; 12];
                let mut acc = 0.0;
                for (i, d) in f.iter().enumerate().take(11) {
                    // The fifths add up to seven octaves: the closing one
                    // takes what is left.
                    acc += d.unwrap_or(-known);
                    c[(7 * (i + 1)) % 12] = acc;
                }
                c
            }
        };
        let key = self.key.rem_euclid(12) as usize;
        let at = |pc: usize| on_c[(pc + 12 - key) % 12];
        let a = at(9);
        std::array::from_fn(|pc| at(pc) - a)
    }

    pub fn cents(&self, note: u8) -> f64 {
        self.class_cents()[note as usize % 12]
    }
}

/// Decay rate σ_k = b1(note) + b2·f_k² (1/s) with log b1 linear in the note,
/// plus a constant floor `b1_floor` (internal friction of the wound bass
/// strings, which the log-linear law misses).
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize), serde(default))]
pub struct LossLaw {
    pub b1_slope: f64,
    pub b1_offset: f64,
    pub b2: f64,
    /// Added to b1 below `wound_until` (wound strings: friction of the
    /// copper winding), fading out over the octave above it. 0.2 s⁻¹ puts
    /// the bass decay envelopes within 1 dB of Salamander (docs/sustain.md),
    /// of the order of its ESPRIT aftersound rates there (0.15–0.18). 0
    /// since the bass side of the board is as mobile as the rest: the
    /// board takes that loss, and the bass sounds as loud as on the real
    /// grands against the middle (docs/bass_decay.md).
    pub b1_floor: f64,
    pub wound_until: u8,
    /// Steeper growth of b1 above `top_from`: b1 × e^{top_slope·(key −
    /// top_from)}. The top strings (no dampers) otherwise rang on too long
    /// after release (docs/release_ring.md).
    pub top_slope: f64,
    pub top_from: u8,
    /// Loss factor of the winding: the copper wound on the steel core rubs
    /// as the string bends, ½·η·ω_k on every partial. The lowest strings
    /// carry two layers of it: full at A0, fading out linearly to
    /// `winding_until`. Without it the low bass's partials above 1 kHz rang
    /// 2–8× too long against a Disklavier grand, a metallic sustain
    /// (docs/bass_metal.md).
    pub winding: f64,
    pub winding_until: u8,
    /// Another `b2` for the top strings: `b2_top` from `b2_top_from` up,
    /// coming in linearly over the octave below it. 0: `b2` on every key,
    /// as it was. A real concert grand's partials above 1.2 kHz die two to
    /// three times slower from A0 to B5 than the treble of a recorded
    /// commercial D asks for (docs/bass_gaps.md).
    pub b2_top: f64,
    pub b2_top_from: u8,
    /// A third `b2` for the top octaves: `b2_high` from `b2_high_from` up,
    /// coming in linearly over the octave below it. 0: none. The middle
    /// keeps `b2_top` (heard as strings that buzz with less), while the top
    /// strings of a real grand ring on with less (docs/body.md).
    pub b2_high: f64,
    pub b2_high_from: u8,
    /// The losses a steel string has, in place of the `b2` frequency term
    /// and its zones: Valette & Cuesta's law (Mecanique de la corde
    /// vibrante, 1993), in the form Issanchou et al. give it (JSV 393, 2017,
    /// eq. 12): Q^-1 = Q_air^-1 + Q_ve^-1 + Q_te^-1, sigma = pi f Q^-1, from
    /// each string's diameter, mass, tension and stiffness. `b1` keeps the
    /// fundamental: the law adds what it gives at f over what it gives at
    /// the key's fundamental ([`Self::sigma_on`]). Off: `b2` as it was.
    pub physical: bool,
    /// Scale on the air friction term, 1: the cylinder in a viscous fluid.
    pub air_scale: f64,
    /// Viscoelastic loss angle of the steel's bending, times the share of
    /// the partial's energy held in bending (about B k^2).
    pub delta_ve: f64,
    /// Constant loss factor Q_te^-1 (thermoelastic and dislocations).
    pub q_te: f64,
}

/// What a string's own losses ([`LossLaw::physical`]) need to know of it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StringGeometry {
    /// Fundamental and inharmonicity of the vibrating length.
    pub f0: f64,
    pub b: f64,
    /// Linear mass (kg/m).
    pub mu: f64,
    /// Outer diameter (m): the core's on a plain string, over the winding
    /// on a wound one.
    pub d_outer: f64,
    /// The key's fundamental, where `b1` holds.
    pub f_ref: f64,
}

/// Air: dynamic viscosity (kg/(m s)) and density (kg/m^3), Issanchou et al.'s.
pub const AIR_VISCOSITY: f64 = 1.8e-5;
pub const AIR_DENSITY: f64 = 1.2;
const STEEL_DENSITY: f64 = 7850.0;
const COPPER_DENSITY: f64 = 8900.0;

impl StringGeometry {
    /// A key's speaking length. The core diameter follows from B (B = pi^3
    /// E d^4 / (64 T L^2)); mass beyond the steel core's is taken as one
    /// layer of copper wire wound touching, of diameter w: per metre of
    /// string, rho_cu (pi w^2 / 4) pi (d + w) / w of wire, so d_outer = d + 2w.
    pub fn of(np: &NoteParams, young: f64) -> Self {
        use std::f64::consts::PI;
        let d4 = 64.0 * np.b * np.tension * np.length * np.length / (PI.powi(3) * young);
        let d = d4.max(0.0).sqrt().sqrt();
        let core = STEEL_DENSITY * PI * d * d / 4.0;
        // Only a clear excess is a winding (plain strings' tabulated mass
        // and the B-derived core agree within a few per cent).
        let extra = np.mu - core;
        let d_outer = if extra > 0.1 * core {
            let c = 4.0 * extra / (COPPER_DENSITY * PI * PI);
            let w = 0.5 * (-d + (d * d + 4.0 * c).sqrt());
            d + 2.0 * w
        } else {
            d
        };
        Self { f0: np.f0, b: np.b, mu: np.mu, d_outer, f_ref: np.f0 }
    }

    /// The same wire over another length `l` (the part behind the bridge).
    pub fn with_length(self, from: f64, l: f64) -> Self {
        Self { f0: self.f0 * from / l, b: self.b * (from / l).powi(2), ..self }
    }
}


impl LossLaw {
    /// Early ("prompt") decay of single partials, Salamander survey. A single
    /// string per note cannot reproduce the two-stage decay (Phase 2).
    pub const SALAMANDER_EARLY: Self =
        Self { b1_slope: 0.0493, b1_offset: -1.737, b2: 2.26e-7, b1_floor: 0.0, wound_until: 48, top_slope: 0.0, top_from: 108, winding: 0.0, winding_until: 40, b2_top: 0.0, b2_top_from: 84, b2_high: 0.0, b2_high_from: 96, physical: false, air_scale: 1.0, delta_ve: 4.5e-3, q_te: 2.03e-4 };
    /// Intrinsic string losses: law of the ESPRIT aftersound (no bridge
    /// losses), scaled down by the decay calibration of the full instrument
    /// (tools/decay_grid.py): the raw fit (R² 0.31) overestimated them. b1
    /// was lowered again (×0.65 at C4, ×0.5 at F#6) on the sustain after
    /// 1 s of a commercial modelled piano, Iowa and Salamander (docs/long_sustain.md): the
    /// slow components of the treble fundamentals last 7–9 s there. The
    /// frequency term b2 = 6e-8: 1e-7, set with the bridge spreading
    /// against Salamander (docs/sustain.md), left the upper partials of the
    /// treble and top 15–40 dB short in the sustain against eight real
    /// grands (tools/bench.py: 1.32 → 1.16 without the top's 1 kHz band,
    /// docs/top_treble.md). No faster growth above C6 (top_slope 0): the extra
    /// losses set against a commercial modelled piano's release ring
    /// (docs/release_ring.md) cut short the slow aftersound that real top
    /// strings keep, −11 to −21 dB/s at C7 after the first 0.4 s on four
    /// real grands (docs/top_treble.md). Winding losses 1e-4 (A0 → E2):
    /// the low bass's partials above 1 kHz no longer ring on, a metallic
    /// sustain (docs/bass_metal.md); 2e-4, set against one Disklavier
    /// darker than the others, left the bass's 1–8 kHz sustain bands under
    /// eight real grands (docs/bench.md, 2026-10-30).
    pub const SALAMANDER_STRING: Self =
        Self { b1_slope: 0.055, b1_offset: -5.1, b2: 6.0e-8, b1_floor: 0.0, wound_until: 48, top_slope: 0.0, top_from: 84, winding: 1e-4, winding_until: 40, b2_top: 0.0, b2_top_from: 84, b2_high: 0.0, b2_high_from: 96, physical: false, air_scale: 1.0, delta_ve: 4.5e-3, q_te: 2.03e-4 };

    /// The frequency term's coefficient on a key: `b2`, on its way to
    /// `b2_top` over the octave below `b2_top_from`, then to `b2_high` over
    /// the octave below `b2_high_from`.
    pub fn b2_at(&self, note: u8) -> f64 {
        let ramp = |from: u8| ((note as f64 - (from as f64 - 12.0)) / 12.0).clamp(0.0, 1.0);
        let mut b2 = self.b2;
        if self.b2_top > 0.0 {
            b2 += (self.b2_top - self.b2) * ramp(self.b2_top_from);
        }
        if self.b2_high > 0.0 {
            b2 += (self.b2_high - b2) * ramp(self.b2_high_from);
        }
        b2
    }

    pub fn sigma(&self, note: u8, freq: f64) -> f64 {
        let wound = ((self.wound_until as f64 + 12.0 - note as f64) / 12.0).clamp(0.0, 1.0);
        let top = self.top_slope * (note as f64 - self.top_from as f64).max(0.0);
        let double = ((self.winding_until as f64 - note as f64) / (self.winding_until as f64 - 21.0).max(1.0)).clamp(0.0, 1.0);
        self.b1_floor * wound
            + (self.b1_slope * note as f64 + self.b1_offset + top).exp()
            + self.b2_at(note) * freq * freq
            + 0.5 * self.winding * double * std::f64::consts::TAU * freq
    }

    /// The decay rate of a partial at `freq` on the string `s`: [`Self::sigma`]
    /// when `physical` is off. On, the `b2` term (and its zones) is frozen at
    /// the key's fundamental, where with `b1` it was set (partial 1 keeps
    /// today's rate: `b1` and `b2 f0^2` hold the fundamental, air and all),
    /// and what the string's own losses add between that fundamental and
    /// `freq` takes the place of its growth above it.
    pub fn sigma_on(&self, note: u8, freq: f64, s: &StringGeometry) -> f64 {
        if !self.physical {
            return self.sigma(note, freq);
        }
        let wound = ((self.wound_until as f64 + 12.0 - note as f64) / 12.0).clamp(0.0, 1.0);
        let top = self.top_slope * (note as f64 - self.top_from as f64).max(0.0);
        let double = ((self.winding_until as f64 - note as f64) / (self.winding_until as f64 - 21.0).max(1.0)).clamp(0.0, 1.0);
        let [a1, v1, t1] = self.string_parts(freq, s);
        let [a0, v0, t0] = self.string_parts(s.f_ref, s);
        self.b1_floor * wound
            + (self.b1_slope * note as f64 + self.b1_offset + top).exp()
            + self.b2_at(note) * s.f_ref * s.f_ref
            + ((a1 + v1 + t1) - (a0 + v0 + t0)).max(0.0)
            + 0.5 * self.winding * double * std::f64::consts::TAU * freq
    }

    /// The physical law's three amplitude decay rates (1/s) at `freq`: air
    /// friction, viscoelastic bending, constant loss factor. Air: sigma =
    /// R / (2 mu), R = 2 pi eta + 2 pi d sqrt(pi eta rho f) (Valette &
    /// Cuesta, as Issanchou et al. eq. 12 give it). Viscoelastic: Q^-1 =
    /// delta_ve times the bending share of the energy, x / (1 + x) with
    /// x (1 + x) = B f^2 / f0^2 (x = B n^2 for partial n): to first order
    /// Valette's 4 pi^2 mu E I delta_ve f^2 / T^2.
    pub fn string_parts(&self, freq: f64, s: &StringGeometry) -> [f64; 3] {
        use std::f64::consts::PI;
        let f = freq.max(0.0);
        let r = 2.0 * PI * AIR_VISCOSITY + 2.0 * PI * s.d_outer * (PI * AIR_VISCOSITY * AIR_DENSITY * f).sqrt();
        let air = self.air_scale * r / (2.0 * s.mu.max(1e-9));
        let y = s.b * (f / s.f0.max(1e-9)).powi(2);
        let x = 0.5 * ((1.0 + 4.0 * y).sqrt() - 1.0);
        let ve = PI * f * self.delta_ve * x / (1.0 + x);
        let te = PI * f * self.q_te;
        [air, ve, te]
    }
}

/// Strings per key and their mistuning.
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize), serde(default))]
pub struct UnisonLaw {
    /// First bichord and first trichord key.
    pub bichord_from: u8,
    pub trichord_from: u8,
    /// Spread between the extreme strings (cents) up to C4, and at C8
    /// (quadratic in between).
    pub width_mid: f64,
    pub width_treble: f64,
    /// Exponent of the curve from C4 to C8: width_mid + (width_treble −
    /// width_mid)·t^curve, t = (key − C4)/4 octaves (2: quadratic).
    pub width_curve: f64,
    /// Spread (cents) of the low keys, up to `width_bass_until`, coming back
    /// to `width_mid` at C4 key by key (0: `width_mid` holds down to the
    /// lowest unison). A tuner clears the beats he hears, and a bass
    /// unison's are those of partials ten to forty times its fundamental:
    /// the same care leaves it nearer in cents. A real concert grand's
    /// partials of F1–B2, in two tunings a year apart, show no null in
    /// five seconds: under 0.15 cent, or held by the bridge
    /// (docs/bass_unisons.md).
    pub width_bass: f64,
    pub width_bass_until: u8,
    /// The hammer never strikes the strings of a unison equally (uneven
    /// felt, strings not quite level): relative spread of the force each
    /// string receives (0 = equal). The uneven part directly excites the
    /// slow out-of-phase modes, i.e. the aftersound.
    pub hit_spread: f64,
    /// The spread grows as the hammer slows, hit_spread·(soft_speed/v)^soft_exponent
    /// (capped at 1; exponent 0 keeps it constant): a light blow meets the
    /// strings with the felt's surface only, unevenly. On eight real grands
    /// the upper partials of the middle decay at about −20 dB/s over the
    /// first 0.3 s at pp and −30 at ff; the model's decay did not depend on
    /// the velocity (docs/release.md).
    pub soft_exponent: f64,
    pub soft_speed: f64,
    /// Height spread of a unison's strings under the hammer (m): each string
    /// presses its own part of the felt, the lowest from when the felt has
    /// travelled up to height_spread past the highest, and is compressed
    /// that much less. 0.1 mm: the strings take pulses of a little different
    /// lengths and shapes, whose spectral dips fall apart
    /// (docs/strike_shape.md, docs/release.md).
    pub height_spread: f64,
    /// Semitones over which the strings of a new unison come up to the full
    /// tension (0: full from the first key). A key's strings load the bridge
    /// with Σ √(T·μ); the first bichord and the first trichord start at
    /// (n−1)/n of the tension, so the load does not jump from the key below.
    /// At full tension the first bichords lost their first 15 dB 2–2.5 times
    /// faster than on eight real grands (F#1–C2), the first trichords
    /// 1.4–2 times (A2–A3). 36: bench 1.14 → 1.09; 24 did nearly as well
    /// (1.10) and the user heard both alike (docs/bass_metal.md).
    pub load_ramp: f64,
    /// The strings of a unison are not struck at quite the same point (the
    /// felt's crown grooved by them, strings not quite parallel): each string's
    /// strike point departs from the key's by a fixed amount of its own, of
    /// zero mean within the unison and this rms (share of the length; 0: one
    /// point for all, and any preset saved before). A point strike leaves a
    /// partial whose node falls on it empty, 50 to 80 dB down; a real grand's
    /// stay 25 to 40 dB down from F2 up, where its unisons are not struck at
    /// one point (docs/steinway_d_gaps.md, "The strings of a unison struck
    /// apart").
    pub strike_spread: f64,
    /// Relative spread (rms) of the inharmonicity B between the strings of a
    /// unison (0: one B for all, and any preset saved before). Each string
    /// takes B·(1 + b_spread·u_j), u_j fixed per key and string, of zero mean
    /// and unit rms within the unison, the same at every build; its first
    /// partial stays where the tuning puts it (the tuner clears the low
    /// beats). A real unison's wires differ: B ∝ d²/L⁴ once tuned, so 0.5 %
    /// on the diameter is 1 % on B, and the bridge crossing the strings
    /// obliquely gives the wires of one key lengths a few millimetres apart,
    /// 4·ΔL/L on B (3–4 % at C5, 10 % and more at C7). With one B the
    /// strings' partials split exactly k times the fundamental's split; with
    /// their own B the split of a high partial is its own (docs/sustain.md,
    /// "The treble's two stages").
    pub b_spread: f64,
}

impl UnisonLaw {
    /// Generic grand layout; treble width calibrated on the ESPRIT
    /// statistics of Salamander (tools/unison_grid.py); width up to C4 1
    /// cent: the aftersound of the bass and middle then sits 1–1.5 cent from
    /// the prompt sound and 13–17 dB below it, as in the commercial piano, Iowa and
    /// Salamander (docs/long_sustain.md; 0.35 cent left it 10 dB too weak
    /// and the notes died after 1 s); hit spread ±30 % (±20 % set first on
    /// the aftersound level of the treble, docs/sustain.md; 0.3 on eight
    /// real grands' middle and treble, docs/bench.md, 2026-10-30). The curve from C4
    /// to C8 is t⁴ since the board has its outline: the outlined board takes
    /// 3–8 dB less of the treble's fundamentals (C5–F#6), the strings of a
    /// unison no longer decay together and the quadratic curve's 1.8 cents
    /// at A5 left its tail beating at −21 dB re the attack from 0.6 to 2 s
    /// (real grands −27 to −33); t⁴ gives A5 1.3 cents, keeps C8's 5
    /// (docs/treble_tail.md).
    pub const GRAND: Self = Self { bichord_from: 28, trichord_from: 45, width_mid: 1.0, width_treble: 5.0, width_curve: 4.0, width_bass: 0.0, width_bass_until: 47, hit_spread: 0.3, soft_exponent: 1.0, soft_speed: 2.75, height_spread: 1e-4, load_ramp: 36.0, strike_spread: 0.0, b_spread: 0.0 };
    /// Never let strings coincide exactly (degenerate coupled subspace).
    const MIN_SPREAD: f64 = 0.02;

    pub fn strings(&self, note: u8) -> usize {
        if note >= self.trichord_from {
            3
        } else if note >= self.bichord_from {
            2
        } else {
            1
        }
    }

    /// Share of the scale's tension each string of the key carries.
    pub fn tension_share(&self, note: u8) -> f64 {
        let n = self.strings(note);
        if n == 1 || self.load_ramp <= 0.0 {
            return 1.0;
        }
        let from = if n == 3 { self.trichord_from } else { self.bichord_from };
        let t = ((note as f64 - from as f64) / self.load_ramp).clamp(0.0, 1.0);
        (n as f64 - 1.0 + t) / n as f64
    }

    pub fn width(&self, note: u8) -> f64 {
        if self.width_bass > 0.0 && note < 60 {
            let until = self.width_bass_until.min(59) as f64;
            let t = ((note as f64 - until) / (60.0 - until)).clamp(0.0, 1.0);
            return (self.width_bass + (self.width_mid - self.width_bass) * t).max(Self::MIN_SPREAD);
        }
        let t = ((note as f64 - 60.0) / 48.0).max(0.0);
        (self.width_mid + (self.width_treble - self.width_mid) * t.powf(self.width_curve.max(0.5))).max(Self::MIN_SPREAD)
    }

    /// Detuning of each string (cents), deterministic but irregular per key.
    pub fn detune(&self, note: u8) -> [f64; 3] {
        self.detune_scaled(note, 1.0)
    }

    /// [`Self::detune`] with the law's width × `scale` at that key (the
    /// technician's unison), never under the least spread: strings tuned to
    /// the same frequency would leave the coupled modes without distinct
    /// eigenvalues.
    pub fn detune_scaled(&self, note: u8, scale: f64) -> [f64; 3] {
        let w = (self.width(note) * scale).max(Self::MIN_SPREAD);
        let h = ((note as f64 * 12.9898).sin() * 43_758.545_3).rem_euclid(1.0);
        match self.strings(note) {
            1 => [0.0; 3],
            2 => [-0.5 * w * (0.7 + 0.6 * h), 0.5 * w, 0.0],
            _ => [-0.5 * w, (h - 0.5) * 0.6 * w, 0.5 * w],
        }
    }

    /// Share of the hammer force each string receives (mean 1),
    /// deterministic but irregular per key and independent of the detuning.
    pub fn hits(&self, note: u8) -> [f64; 3] {
        self.pattern(note).map(|d| 1.0 + self.hit_spread * d)
    }

    /// Uneven part of [`Self::hits`] per unit spread: zero mean, extreme ±1.
    pub fn pattern(&self, note: u8) -> [f64; 3] {
        let g = ((note as f64 * 78.233).sin() * 12_345.678_9).rem_euclid(1.0);
        match self.strings(note) {
            1 => [0.0; 3],
            2 => {
                let d = if g < 0.5 { -1.0 } else { 1.0 } * (0.5 + g.min(1.0 - g));
                [d, -d, 0.0]
            }
            _ => {
                // Rotated by key.
                let base = [1.0, -0.5 + (g - 0.5), -0.5 - (g - 0.5)];
                let r = (g * 3.0) as usize % 3;
                [base[r], base[(r + 1) % 3], base[(r + 2) % 3]]
            }
        }
    }

    /// Height of each string under the hammer, in units of `height_spread`
    /// below the highest (0 … 1), irregular per key and independent of the
    /// detuning and the force pattern.
    pub fn heights(&self, note: u8) -> [f64; 3] {
        let g = ((note as f64 * 51.719).sin() * 31_415.926_5).rem_euclid(1.0);
        match self.strings(note) {
            1 => [0.0; 3],
            2 => if g < 0.5 { [0.0, 0.5 + g, 0.0] } else { [g, 0.0, 0.0] },
            _ => {
                let base = [0.0, 1.0, g];
                let r = (g * 7.0) as usize % 3;
                [base[r], base[(r + 1) % 3], base[(r + 2) % 3]]
            }
        }
    }

    /// Each string's departure from the key's strike point (share of the
    /// length): zero mean within the unison, `strike_spread` rms, fixed per
    /// key and string, the same at every build. A single string has none.
    pub fn strike_offsets(&self, note: u8) -> [f64; 3] {
        let n = self.strings(note);
        if n < 2 || self.strike_spread == 0.0 {
            return [0.0; 3];
        }
        let mut u = [0.0; 3];
        for (s, x) in u.iter_mut().enumerate().take(n) {
            *x = splitmix_unit(0x5741_4B45_0000_0000 ^ ((note as u64) << 8 | s as u64));
        }
        let mean = u[..n].iter().sum::<f64>() / n as f64;
        let rms = (u[..n].iter().map(|x| (x - mean).powi(2)).sum::<f64>() / n as f64).sqrt();
        if rms < 1e-6 {
            return [0.0; 3];
        }
        let mut out = [0.0; 3];
        for s in 0..n {
            out[s] = self.strike_spread * (u[s] - mean) / rms;
        }
        out
    }

    /// Each string's inharmonicity relative to the key's, 1 + b_spread·u_j:
    /// u_j of zero mean and unit rms within the unison, fixed per key and
    /// string. All 1 for a single string or with no spread.
    pub fn b_factors(&self, note: u8) -> [f64; 3] {
        let n = self.strings(note);
        if n < 2 || self.b_spread == 0.0 {
            return [1.0; 3];
        }
        let mut u = [0.0; 3];
        for (s, x) in u.iter_mut().enumerate().take(n) {
            *x = splitmix_unit(0x4249_4E48_0000_0000 ^ ((note as u64) << 8 | s as u64));
        }
        let mean = u[..n].iter().sum::<f64>() / n as f64;
        let rms = (u[..n].iter().map(|x| (x - mean).powi(2)).sum::<f64>() / n as f64).sqrt();
        let mut out = [1.0; 3];
        if rms < 1e-6 {
            return out;
        }
        for s in 0..n {
            out[s] = (1.0 + self.b_spread * (u[s] - mean) / rms).max(0.1);
        }
        out
    }

    /// Spread of the hammer force at hammer speed `v` (m/s).
    pub fn spread_at(&self, v: f64) -> f64 {
        if self.soft_exponent == 0.0 {
            return self.hit_spread;
        }
        (self.hit_spread * (self.soft_speed / v.max(1e-3)).powf(self.soft_exponent)).min(1.0)
    }
}

/// Bridge admittance seen by the strings: G(f) = g_1k·(f/1 kHz)^slope (s/kg),
/// Im Y = b_over_g·G. Measured on Salamander from the ESPRIT prompt/aftersound
/// decay difference (tools/bridge_conductance.py): G ≈ 4–6e-4 s/kg, nearly
/// flat, with ±2.5× modal scatter left to the soundboard model (Phase 4).
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize), serde(default))]
pub struct BridgeLaw {
    pub g_1k: f64,
    pub slope: f64,
    pub b_over_g: f64,
}

impl BridgeLaw {
    /// b_over_g calibrated on the ESPRIT statistics (tools/unison_grid.py).
    pub const SALAMANDER_C5: Self = Self { g_1k: 4.6e-4, slope: 0.109, b_over_g: 1.5 };

    pub fn admittance(&self, f: f64) -> crate::complex::C64 {
        let g = self.g_1k * (f / 1000.0).powf(self.slope);
        crate::complex::C64::new(g, self.b_over_g * g)
    }
}

/// Horizontal polarisation of the strings, relative to the vertical one.
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize), serde(default))]
pub struct PolarizationLaw {
    pub enabled: bool,
    /// ε_H / ε_V: the bridge is much stiffer sideways.
    pub h_coupling: f64,
    /// ε_X / ε_V: transfer between polarisations (bridge rocking). The
    /// bridge stays passive only if ε_X² ≤ ε_V·ε_H, i.e. cross ≤ √h_coupling;
    /// larger values are clamped.
    pub cross: f64,
    /// Horizontal minus vertical frequency (cents), from the terminations.
    pub detune_cents: f64,
    /// Share of the horizontal bridge force reaching the output.
    pub radiation: f64,
    /// Share of the hammer force acting horizontally.
    pub hammer_tilt: f64,
    /// What the sideways admittance follows, 0 to 1: 0, the vertical
    /// admittance at the key (ε_H = h·ε_V, its board peaks included); 1,
    /// the board's smooth point mobility (the infinite plate's). Sideways
    /// the bridge rocks on its foot and slides on the board's plane: neither
    /// sees the bending modes that make the vertical admittance peak, and a
    /// key whose fundamental sits on such a peak lost its aftersound with
    /// its prompt sound (docs/fundamental_sustain.md).
    pub smooth: f64,
    /// ε_H grows as (f/C4)^slope: a rocking bridge gives the string the
    /// plate's moment mobility, ∝ f, where its point mobility is flat.
    pub slope: f64,
    /// Below this frequency (Hz) ε_H keeps the slope's value there (0: the
    /// slope applies down to the lowest partial).
    pub slope_from: f64,
    /// Above this frequency (Hz) ε_H keeps the slope's value there (0: the
    /// slope applies up to the highest partial).
    pub slope_to: f64,
    /// The bass's own sideways share: up to `bass_until` the hammer's tilt,
    /// the horizontal motion's radiation and the cross term take the `_bass`
    /// values, and blend into the others over the next `bass_fade` keys. On
    /// real grands the bass's first partial falls fast for about a second,
    /// then slowly (a double decay, single strings included): the vertical
    /// motion gives its energy to the board, the horizontal keeps it. With
    /// the cross term at its passive limit the slow motion pushes nothing
    /// and is not heard (docs/body.md).
    pub bass: bool,
    pub bass_until: u8,
    pub bass_fade: u8,
    pub hammer_tilt_bass: f64,
    pub radiation_bass: f64,
    pub cross_bass: f64,
}

/// Reference of `PolarizationLaw::slope` (Hz, C4).
const POLARIZATION_SLOPE_REF: f64 = 261.63;

impl PolarizationLaw {
    pub const OFF: Self = Self {
        enabled: false,
        h_coupling: 0.0,
        cross: 0.0,
        detune_cents: 0.0,
        radiation: 0.0,
        hammer_tilt: 0.0,
        smooth: 0.0,
        slope: 0.0,
        slope_from: 0.0,
        slope_to: 0.0,
        bass: false,
        bass_until: 40,
        bass_fade: 8,
        hammer_tilt_bass: 0.0,
        radiation_bass: 0.0,
        cross_bass: 0.0,
    };
    /// The sideways coupling at C4, h = 0.3, falls as C4/f above C3 and is
    /// held below (slope −1 from 130.81 Hz); the cross term is 0.8·√h. The
    /// middle's fundamentals then keep their level at 1 s as the real
    /// grands do (−6 to −8 dB short before, within 1 dB now), and the
    /// user preferred it by ear (docs/fundamental_sustain.md). It was
    /// h = 0.03, cross at √h, from the ESPRIT statistics of Salamander.
    pub const DEFAULT: Self =
        Self {
            enabled: true,
            h_coupling: 0.3,
            cross: 0.438,
            detune_cents: 0.3,
            radiation: 0.1,
            hammer_tilt: 0.05,
            smooth: 0.0,
            slope: -1.0,
            slope_from: 130.81,
            slope_to: 0.0,
            bass: false,
            bass_until: 40,
            bass_fade: 8,
            hammer_tilt_bass: 0.05,
            radiation_bass: 0.1,
            cross_bass: 0.438,
        };

    /// The law at a key: the `_bass` values up to `bass_until`, blended
    /// linearly into the others over `bass_fade` keys.
    pub fn at(&self, note: u8) -> Self {
        if !self.bass {
            return *self;
        }
        let t = if note <= self.bass_until {
            1.0
        } else {
            (1.0 - (note - self.bass_until) as f64 / (self.bass_fade.max(1) as f64)).max(0.0)
        };
        let mix = |b: f64, a: f64| b * t + a * (1.0 - t);
        Self {
            hammer_tilt: mix(self.hammer_tilt_bass, self.hammer_tilt),
            radiation: mix(self.radiation_bass, self.radiation),
            cross: mix(self.cross_bass, self.cross),
            ..*self
        }
    }

    /// Cross coupling actually used: clamped to keep the bridge passive.
    pub fn passive_cross(&self) -> f64 {
        self.cross.min(self.h_coupling.sqrt())
    }

    /// Sideways and cross couplings (ε_H, ε_X) of a partial at `f` Hz,
    /// from its vertical coupling ε_V and the smooth one ε_ref (same units).
    /// ε_X is the geometric mean √(ε_V·ε_H) times the cross share
    /// cross/√h_coupling, and stays passive: (Re ε_X)² ≤ Re ε_V·Re ε_H.
    pub fn sideways(&self, eps_v: crate::complex::C64, eps_ref: crate::complex::C64, f: f64) -> (crate::complex::C64, crate::complex::C64) {
        if self.smooth == 0.0 && self.slope == 0.0 {
            return (eps_v.scale(self.h_coupling), eps_v.scale(self.passive_cross()));
        }
        let s = self.smooth.clamp(0.0, 1.0);
        let top = if self.slope_to > 0.0 { self.slope_to } else { f64::INFINITY };
        let h = self.h_coupling * (f.min(top).max(self.slope_from).max(1.0) / POLARIZATION_SLOPE_REF).powf(self.slope);
        let eps_h = (eps_v.scale(1.0 - s) + eps_ref.scale(s)).scale(h);
        let share = if self.h_coupling > 0.0 { (self.cross / self.h_coupling.sqrt()).min(1.0) } else { 0.0 };
        let mut eps_x = (eps_v * eps_h).sqrt().scale(share);
        let limit = (eps_v.re.max(0.0) * eps_h.re.max(0.0)).sqrt();
        if eps_x.re.abs() > limit {
            eps_x = eps_x.scale(limit / eps_x.re.abs());
        }
        (eps_h, eps_x)
    }
}

/// Felt dampers: a dashpot of coefficient c = e·strength·2Z0 at
/// `position`·L adds to partial k the decay rate
/// σ_k = c·⟨sin²(kπx/L)⟩/(μL)·(2Z0/(c + 2Z0))², averaged over the pad width
/// (impedance mismatch makes a too hard felt reflect instead of absorb).
/// e ∈ [0, 1] is the contact.
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize), serde(default))]
pub struct DamperLaw {
    /// Contact point relative to the string length, from the agraffe end,
    /// where `behind_strike` is 0.
    pub position: f64,
    /// Distance (m) along the strings from the strike point to the pad's
    /// middle. A grand's damper wires stand in a straight line behind the
    /// hammers', so the felt rests a fixed distance behind the strike, not
    /// at a fixed share of the length: further along the short treble
    /// strings. 0: `position` on every string; a preset or saved state from
    /// before it reads 0, so that it keeps its sound.
    #[cfg_attr(feature = "serde", serde(default))]
    pub behind_strike: f64,
    /// Width of the felt pad (m): partials with a node under the damper
    /// are still damped by the rest of the pad.
    pub width: f64,
    /// Length of the pad at A0 (m): a grand's dampers are longer in the
    /// bass, their front edges in one line behind the hammers. The pad's
    /// length then goes evenly, key by key, from this at A0 to `width` at
    /// the highest damper, and `behind_strike` is the middle of the
    /// shortest: a longer pad's middle lies further behind the strike by
    /// half of what it has more ([`Self::pad`], [`Self::place_of`]). 0, the
    /// default and what a preset saved before it reads: `width` on every
    /// key.
    #[cfg_attr(feature = "serde", serde(default))]
    pub width_bass: f64,
    /// Share of the full rate every partial gets at least: the felt is
    /// crushed over a length of string, presses on 2–3 strings whose
    /// contact points differ, and brakes the sideways motion too, so no
    /// partial escapes it. Without it the partials with a node under the
    /// pad (7, 14, 21 at 0.14·L) rang on for seconds after the release in
    /// the bass (docs/release_ring.md).
    pub node_floor: f64,
    /// c_max / (2·Z0): 1 is the impedance-matched, most absorbing felt.
    /// 0.1 was set against a Disklavier grand's releases read down into
    /// the recordings' noise; above it, with `behind_strike`, 0.2 (the
    /// bass and middle released too slowly). At 1 the dampers stopped
    /// notes 2–4 times too fast and left holes in pedalled passages
    /// (docs/release.md).
    pub strength: f64,
    /// How fast the felt weakens up the keyboard: `strength` is that of A1
    /// (55 Hz) and falls as (55 Hz / f0)^slope. With 0 every key has the
    /// same c/(2·Z0), so that the rate grows as f0: the bass lingered and
    /// the middle stopped dead. A real grand and a commercial modelled one
    /// stop every key at nearly the same rate (docs/release.md): 1.
    #[cfg_attr(feature = "serde", serde(default))]
    pub strength_slope: f64,
    /// Felt nonlinearity: the dashpot grows as contact^exponent (felt
    /// compression, as Stulov's p for hammers). With 1, a damper barely
    /// touching already absorbed 89 % of the full rate at half contact:
    /// no real half pedal, and an abrupt stop as the damper lands. 1.5
    /// with the softer felt: a released note starts losing within 30 ms, as
    /// on a Disklavier grand (docs/release.md).
    pub contact_exponent: f64,
    /// Share of the rate the horizontal polarisation gets: the felt rests
    /// on the strings and brakes their sideways motion by friction only.
    /// A released note keeps a slow tail 25–40 dB down, as on a Disklavier
    /// grand (docs/release.md).
    pub horizontal: f64,
    /// The felt grips the fast motions harder than the slow ones. On a
    /// Disklavier grand the partials above 600 Hz of C3–G4 lose 30–35 dB
    /// 100–250 ms after the key-up, whatever their polarisation and
    /// wherever their nodes lie, while the fundamentals of C3–F#4 lose
    /// 16–22 dB. Here the residue above 600 Hz is the sideways modes
    /// (`horizontal`) and the partials with a node near the pad
    /// (`node_floor`); one share for every partial left 15 dB too much
    /// above 600 Hz, or took 10 dB too much below it. On: a partial at f
    /// gets the sideways share and the floor
    /// `horizontal` + (`horizontal_high` − `horizontal`)·r and
    /// `node_floor` + (`node_floor_high` − `node_floor`)·r,
    /// r = x⁴/(1 + x⁴), x = f / `grip_corner`: the response of a damper
    /// head riding on its felt, which follows the string below the
    /// resonance of the two and stands still above it, the felt then
    /// working whole (Re Z ∝ (f/f₀)⁴ below it). The corner and the shares
    /// are fitted to the recorded releases, not derived. The rise fades out
    /// under the bass wedges (`wedges`), which stop every partial at one
    /// rate. Off by default,
    /// and in a preset saved before it existed: `horizontal` and
    /// `node_floor` on every partial.
    #[cfg_attr(feature = "serde", serde(default))]
    pub grip_rise: bool,
    /// Sideways share and floor tended to well above the corner.
    pub horizontal_high: f64,
    pub node_floor_high: f64,
    /// Frequency (Hz) at which the shares have risen half way.
    pub grip_corner: f64,
    /// Wedge felts in the bass: its dampers sit astride a single string or
    /// between the two of a bichord, where the flat pads above rest on top
    /// of theirs. Under a wedge every partial stops at one rate: on a
    /// Disklavier grand, partials 1 to 8 of A0–B1 all take about 0.2 s to
    /// lose 20 dB, where the flat felt's law (a rate following the
    /// partial's motion under the pad) stopped partials 2 to 4 twice as
    /// fast and the fundamental more slowly (docs/release.md). A felt that
    /// limits the string's displacement over its span works on the wave,
    /// not on each mode (Stulov, Välimäki and Lehtonen 2012). Off by
    /// default, and in a preset saved before it existed: flat felts on
    /// every key.
    #[cfg_attr(feature = "serde", serde(default))]
    pub wedges: bool,
    /// Highest key under a wedge; it fades into the flat felt over the
    /// octave above.
    pub wedge_until: u8,
    /// `strength` of the wedge felts (c / (2·Z0) at A1, with the same
    /// `strength_slope`). Every partial taking the full rate, it is lower
    /// than the flat felt's. As a viscous felt it must stay weak: at 5 the
    /// felt passed through the matched impedance as it landed and took
    /// 10 dB within 40 ms, where a real bass string has lost 0.6 dB after
    /// 30 ms.
    pub wedge_strength: f64,
    /// Highest key with a damper: D6 (86), the top 22 keys ring freely. In
    /// the sustain of the top notes, real grands have lines at 0.7–1.4 kHz,
    /// the undamped strings answering sympathetically; with F#6 (90), set
    /// on a commercial modelled piano (docs/release_ring.md), the model had
    /// nothing there (bench: top 1 kHz sustain band z −8.3 → −0.2, score
    /// 1.31 → 1.09, docs/top_treble.md).
    pub highest_note: u8,
    /// A few dampers set forward: on a grand the dampers stand in a straight
    /// line behind the hammers, but those either side of the break between
    /// the bass and the tenor rest nearer the hammers, clear of the iron
    /// frame's struts that leave the front bar there. On: the keys
    /// `dodge_from` to `dodge_until` rest `dodge_by` (m) nearer the strike
    /// point than `behind_strike`. Off by default, and in a preset saved
    /// before it existed: every damper on the line.
    #[cfg_attr(feature = "serde", serde(default))]
    pub dodge: bool,
    #[cfg_attr(feature = "serde", serde(default = "dodge_from"))]
    pub dodge_from: u8,
    #[cfg_attr(feature = "serde", serde(default = "dodge_until"))]
    pub dodge_until: u8,
    #[cfg_attr(feature = "serde", serde(default = "dodge_by"))]
    pub dodge_by: f64,
    /// Sustain-pedal travel (0–1): lost motion before the dampers start to
    /// lift (`pedal_free`), and travel at which they have left the strings
    /// (`pedal_contact`). Pianists rest the foot on the pedal: recorded
    /// performances (Disklavier, MAESTRO) seldom drop below CC64 ≈ 40.
    pub pedal_free: f64,
    pub pedal_contact: f64,
    /// Shape of the contact versus pedal travel below that point.
    pub pedal_curve: f64,
    /// Time constants (s) of the damper falling on / lifting off the strings.
    pub fall_time: f64,
    pub lift_time: f64,
}

#[cfg(feature = "serde")]
fn dodge_from() -> u8 {
    DamperLaw::GRAND.dodge_from
}

#[cfg(feature = "serde")]
fn dodge_until() -> u8 {
    DamperLaw::GRAND.dodge_until
}

#[cfg(feature = "serde")]
fn dodge_by() -> f64 {
    DamperLaw::GRAND.dodge_by
}

impl DamperLaw {
    pub const GRAND: Self = Self {
        position: 0.14,
        // 6 cm, the wires behind the backchecks: A0 0.16·L, C4 0.22, C5
        // 0.3, D6 against `place`'s 0.45 (docs/release.md).
        behind_strike: 0.06,
        width: 0.02,
        width_bass: 0.0,
        // 15 % of a fully exposed partial's rate: the node partials of the
        // bass (7 at A0–C3) die 23–45 dB down within 1.3 s of the release,
        // as on a commercial modelled piano (−25 to −39 dB).
        node_floor: 0.15,
        strength: 0.2,
        strength_slope: 0.0,
        contact_exponent: 1.5,
        horizontal: 0.03,
        grip_rise: false,
        horizontal_high: 1.0,
        node_floor_high: 0.5,
        grip_corner: 500.0,
        wedges: false,
        wedge_until: 35,
        wedge_strength: 0.06,
        highest_note: 86,
        // The two last keys of a 20-key bass and the two first of the
        // tenor, 1.5 cm (read off a photograph of a D, within 5 mm).
        dodge: false,
        dodge_from: 39,
        dodge_until: 42,
        dodge_by: 0.015,
        // Dampers resting up to CC64 ≈ 38, off the strings from ≈ 76: on a
        // Disklavier grand (Liang's pedalling dataset, tools/pedal_bench.py)
        // CC64 = 64 is still a half pedal, a released note losing 7–28 dB
        // more in its first second than with the pedal down (bass to
        // treble; the model 10–25 dB), and 96 is a full pedal. Curve 1.2
        // with the softer felt (docs/release.md).
        pedal_free: 0.3,
        pedal_contact: 0.6,
        pedal_curve: 1.2,
        fall_time: 0.015,
        lift_time: 0.005,
    };

    /// Frequency (Hz) of the key whose felt has `strength` when
    /// `strength_slope` is not 0: A1.
    pub const STRENGTH_AT: f64 = 55.0;

    /// How much of a wedge felt key `note` has: 1 up to `wedge_until`,
    /// falling to 0 over the octave above it; 0 without `wedges`.
    pub fn wedge(&self, note: u8) -> f64 {
        if !self.wedges {
            0.0
        } else if note <= self.wedge_until {
            1.0
        } else {
            (1.0 - (note - self.wedge_until) as f64 / 12.0).max(0.0)
        }
    }

    /// How far a partial at `freq` (Hz) has risen from the low shares to
    /// the high ones ([`Self::grip_rise`]) under a felt that is a wedge by
    /// the share `wedge` ([`Self::wedge`]): 0 without it. A wedge stops
    /// every partial at one rate (partials 1–8 of A0–B1 on the Disklavier
    /// grand), so the rise fades out under it.
    fn grip(&self, freq: f64, wedge: f64) -> f64 {
        if !self.grip_rise {
            return 0.0;
        }
        let x4 = (freq / self.grip_corner.max(1e-6)).powi(4);
        x4 / (1.0 + x4) * (1.0 - wedge.clamp(0.0, 1.0))
    }

    /// Share of the rate the sideways motion of a partial at `freq` (Hz)
    /// gets: `horizontal`, rising towards `horizontal_high` with
    /// `grip_rise`, under a felt that is a wedge by the share `wedge`.
    pub fn horizontal_at(&self, freq: f64, wedge: f64) -> f64 {
        if !self.grip_rise {
            return self.horizontal;
        }
        self.horizontal + (self.horizontal_high - self.horizontal) * self.grip(freq, wedge)
    }

    /// `node_floor` for a partial at `freq` (Hz), rising towards
    /// `node_floor_high` with `grip_rise`, under a felt that is a wedge by
    /// the share `wedge`.
    pub fn node_floor_at(&self, freq: f64, wedge: f64) -> f64 {
        if !self.grip_rise {
            return self.node_floor;
        }
        self.node_floor + (self.node_floor_high - self.node_floor) * self.grip(freq, wedge)
    }

    /// Contact (0 lifted … 1 resting) imposed by the sustain pedal alone.
    pub fn pedal_engagement(&self, travel: f64) -> f64 {
        let span = (self.pedal_contact - self.pedal_free).max(1e-6);
        ((self.pedal_contact - travel) / span).clamp(0.0, 1.0).powf(self.pedal_curve)
    }

    /// Contact point (share of the length from the agraffe) on a string
    /// `length` long struck at `strike` (share of the length).
    pub fn place(&self, strike: f64, length: f64) -> f64 {
        if self.behind_strike > 0.0 {
            (strike + self.behind_strike / length.max(1e-6)).min(0.45)
        } else {
            self.position
        }
    }

    /// Key `note`'s contact point ([`Self::place`]), nearer the strike point
    /// by `dodge_by` on the keys set forward (`dodge`), but never nearer
    /// than the pad's half-width behind it.
    pub fn place_of(&self, note: u8, strike: f64, length: f64) -> f64 {
        let set = self.dodge && (self.dodge_from..=self.dodge_until).contains(&note);
        let pad = self.pad(note);
        if self.behind_strike <= 0.0 || (!set && pad == self.width) {
            return self.place(strike, length);
        }
        // The pads' front edges in one line: a longer pad's middle further
        // behind the strike.
        let line = self.behind_strike + (pad - self.width) / 2.0;
        let behind = if set { (line - self.dodge_by).max(pad / 2.0).min(line) } else { line };
        (strike + behind / length.max(1e-6)).min(0.45)
    }

    /// Key `note`'s pad's length (m): `width`, or with `width_bass` from
    /// that at A0 evenly down to `width` at the highest damper.
    pub fn pad(&self, note: u8) -> f64 {
        if self.width_bass <= 0.0 || self.highest_note <= 21 {
            return self.width;
        }
        let t = ((note as f64 - 21.0) / (self.highest_note as f64 - 21.0)).clamp(0.0, 1.0);
        // (Exactly `width` at the highest damper.)
        self.width_bass * (1.0 - t) + self.width * t
    }

    /// Mean of sin²(kπx/L) over the pad at `place` (x/L):
    /// 1/2 − cos(2kπ·place)·sinc(kπ·w/L)/2.
    pub fn shape(&self, k: u32, place: f64, length: f64) -> f64 {
        self.shape_under(k, place, length, 0.0)
    }

    /// [`Self::shape`] under a felt that is a wedge by the share `wedge`
    /// ([`Self::wedge`]): a wedge leaves no partial behind.
    pub fn shape_under(&self, k: u32, place: f64, length: f64, wedge: f64) -> f64 {
        self.shape_of(self.width, k, place, length, wedge)
    }

    /// [`Self::shape_under`] for a pad `width` long ([`Self::pad`]).
    pub fn shape_of(&self, width: f64, k: u32, place: f64, length: f64, wedge: f64) -> f64 {
        self.shape_with(self.node_floor, width, k, place, length, wedge)
    }

    /// [`Self::shape_of`] for partial k at `freq` (Hz), its floor rising
    /// with `grip_rise` ([`Self::node_floor_at`]).
    pub fn shape_at(&self, width: f64, k: u32, place: f64, length: f64, wedge: f64, freq: f64) -> f64 {
        self.shape_with(self.node_floor_at(freq, wedge), width, k, place, length, wedge)
    }

    fn shape_with(&self, node_floor: f64, width: f64, k: u32, place: f64, length: f64, wedge: f64) -> f64 {
        let a = k as f64 * std::f64::consts::PI * width / length;
        let sinc = if a > 1e-9 { a.sin() / a } else { 1.0 };
        let pad = 0.5 - 0.5 * (2.0 * k as f64 * std::f64::consts::PI * place).cos() * sinc;
        // ⟨sin²⟩ peaks at 1: the floor is a share of a fully exposed partial.
        let floor = if wedge > 0.0 { node_floor + (1.0 - node_floor) * wedge } else { node_floor };
        floor + (1.0 - floor) * pad
    }

    /// Decay-rate factor g(c) such that σ_k = g·shape(k).
    pub fn rate(&self, engagement: f64, tension: f64, mu: f64, length: f64) -> f64 {
        self.rate_under(engagement, tension, mu, length, 0.0)
    }

    /// [`Self::rate`] under a felt that is a wedge by the share `wedge`: its
    /// strength goes from `strength` to `wedge_strength`.
    pub fn rate_under(&self, engagement: f64, tension: f64, mu: f64, length: f64, wedge: f64) -> f64 {
        let z0 = (tension * mu).sqrt();
        let mut strength = if wedge > 0.0 { self.strength.powf(1.0 - wedge) * self.wedge_strength.powf(wedge) } else { self.strength };
        if self.strength_slope != 0.0 {
            let f0 = (tension / mu).sqrt() / (2.0 * length);
            strength *= (Self::STRENGTH_AT / f0).powf(self.strength_slope);
        }
        let c = engagement.max(0.0).powf(self.contact_exponent) * strength * 2.0 * z0;
        let m = 2.0 * z0 / (c + 2.0 * z0);
        c / (mu * length) * m * m
    }
}

/// Mechanical noises, as impulses into the modelled structures: the key
/// bottoming on the keybed and the damper rail (pedal) knock the frame, whose
/// force reaches the soundboard; a damper falling on a ringing string kicks
/// its modes at the damper point.
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize), serde(default))]
pub struct NoiseLaw {
    /// Peak force (N) into the board per m/s of hammer speed when the key
    /// bottoms (through keybed, rim and frame).
    pub keybed: f64,
    /// Effective felt mass (kg) and fall speed (m/s) at mid release
    /// velocity: most of the head's momentum is absorbed by the soft felt,
    /// only a small effective mass kicks the string.
    pub damper_mass: f64,
    pub damper_speed: f64,
    /// Duration (s) of the felt landing: the impulse is a half-sine of this
    /// length, whose spectrum falls quickly above 1/duration (soft thud).
    pub damper_landing: f64,
    /// Peak force (N) into the board for a full-speed pedal move.
    pub pedal: f64,
    /// Duration (s) of the keybed / pedal knocks.
    pub knock_time: f64,
    /// The action's knock heard directly (keybed, shanks, keyframe; not
    /// through the board): peak pressure (Pa) at the microphones per m/s of
    /// hammer speed, its decay time T60 (s) at 500 Hz and its delay after
    /// the hammer reaches the string (s). 0: none (crate::action). 0.05 Pa
    /// per m/s puts the knock below the top keys' fundamentals at the level
    /// of eight real grands' (docs/action_noise.md); the default is 7.5 dB
    /// below it.
    pub action: f64,
    pub action_time: f64,
    pub action_delay: f64,
    /// The key's return: released, the key falls back on its rail and the
    /// hammer on its rest. The hammer speed (m/s) whose knock it equals, in
    /// the action's bank (duller) and in the case's, at release velocity 64,
    /// whatever the note's own velocity. 0: none. And its delay after the
    /// key-up (s) at release velocity 64; a faster release lands sooner and
    /// harder (docs/action_noise.md, "The key's return").
    pub key_return: f64,
    pub key_return_delay: f64,
    /// The case's knock heard directly (the keybed's and the case's own
    /// resonances under every key's blow, crate::case): peak pressure (Pa)
    /// at the microphones per m/s of hammer speed. 0: none. 0.05 puts the
    /// knock below the fundamentals of the keys from C4 up at the Splendid
    /// Grand's level from 80 to 630 Hz (docs/case_knock.md).
    pub case: f64,
    /// Its lowest resonance (Hz): 77–93 Hz on six real grands.
    pub case_low: f64,
    /// Its decay time T60 (s) at 200 Hz, longer below and shorter above as
    /// (200/f)^0.5.
    pub case_time: f64,
}

impl NoiseLaw {
    /// Levels set 20–30 dB below a mezzo-forte note (examples/noise_levels.rs),
    /// then lowered 7.5 dB: heard while playing, they stood out too much
    /// (2026-10-27). The musician's control `mechanism` (× 8^v) reaches that
    /// level, the real grands' for the action's knock, at +0.42.
    pub const DEFAULT: Self = Self {
        keybed: 0.1051,
        damper_mass: 0.002943,
        damper_speed: 0.1,
        damper_landing: 0.004,
        pedal: 0.1472,
        knock_time: 0.003,
        action: 0.02102,
        action_time: 0.2,
        action_delay: 0.008,
        key_return: 0.0,
        key_return_delay: 0.08,
        case: 0.0,
        case_low: 80.0,
        case_time: 0.55,
    };
    pub const OFF: Self =
        Self { keybed: 0.0, damper_mass: 0.0, damper_speed: 0.0, damper_landing: 0.004, pedal: 0.0, knock_time: 0.003, action: 0.0, action_time: 0.2, action_delay: 0.008, key_return: 0.0, key_return_delay: 0.08, case: 0.0, case_low: 80.0, case_time: 0.55 };

    /// |spectrum| of a unit-area half-sine pulse of duration τ at ω.
    pub fn half_sine_spectrum(omega: f64, tau: f64) -> f64 {
        let x = omega * tau / std::f64::consts::PI;
        if (x - 1.0).abs() < 1e-6 {
            std::f64::consts::FRAC_PI_4
        } else {
            ((omega * tau / 2.0).cos() / (1.0 - x * x)).abs()
        }
    }
}

/// The body ringing after each strike: the keybed, keyframe, case, rim and
/// the board's low modes, shaken through the action as the hammer meets the
/// string, radiated as a dense, continuous halo between the partials. On real
/// grands, once the partials are taken out, this halo is 30 dB louder than
/// the model's own at 125 Hz–1 kHz from 60 ms on and dies within 0.6–1 s
/// (docs/body.md); its level and decay set much of each piano's character.
/// A shared bank of [`crate::body::MODES`] resonances, struck by each key with
/// its own pattern, heard directly (crate::body).
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize), serde(default))]
pub struct BodyLaw {
    pub enabled: bool,
    /// Peak pressure (Pa) at the microphones per m/s of hammer speed, before
    /// the octave levels.
    pub gain: f64,
    /// Level change (dB) per octave of the key above middle C.
    pub slope: f64,
    /// Level (dB) of each octave band, centred at 63, 125, 250, 500 Hz, 1, 2,
    /// 4 and 8 kHz; interpolated between them.
    pub levels: [f64; 8],
    /// Decay time T60 (s) in the same octave bands.
    pub t60: [f64; 8],
    /// Delay (s) after the hammer meets the string.
    pub delay: f64,
    /// Time (s) over which the halo settles in, along a raised-cosine ramp,
    /// instead of starting at once; its spectrum and its tail stay the same.
    /// On real grands the first 20–40 ms between the partials are the
    /// strings' own attack: a halo struck at full level adds a "chtac" of
    /// its own there (docs/body.md). 0: struck at once.
    pub rise: f64,
    /// Share of each key's pattern of amplitudes common to every key (the
    /// same body answers them all); the rest is the key's own.
    pub shared: f64,
    /// Hammer speed (m/s) at which `levels` hold; 0: the strike only follows
    /// the speed. Away from it, each resonance at f takes a further
    /// (speed/speed_ref)^γ, γ = speed_low + speed_high·x/(1 + x),
    /// x = (f/speed_corner)²: on real grands the halo grows faster than the
    /// note with the hammer speed, and its top fastest in the bass (a soft
    /// blow jolts the action and the case more gently and more slowly).
    pub speed_ref: f64,
    /// Corner (Hz) above which `speed_high` takes over.
    pub speed_corner: f64,
    /// γ below the corner and its rise above, at A0, C3, C5 and C7 (linear
    /// in between, constant beyond).
    pub speed_low: [f64; 4],
    pub speed_high: [f64; 4],
    /// Share (0–1) of the speed law the halo takes, at A0, C3, C5 and C7;
    /// the action's knock ([`crate::action`]) takes it whole. On real grands
    /// the attack's knock darkens at pp, while from the middle up the halo
    /// that rings on keeps, re the partials, the level it has at ff or more.
    pub speed_halo: [f64; 4],
}

impl BodyLaw {
    pub const DEFAULT: Self = Self {
        enabled: false,
        gain: 0.0,
        slope: 0.0,
        levels: [0.0; 8],
        t60: [0.6, 0.6, 0.6, 0.5, 0.4, 0.3, 0.2, 0.1],
        delay: 0.002,
        rise: 0.0,
        shared: 0.5,
        speed_ref: 0.0,
        speed_corner: 1300.0,
        speed_low: [0.0; 4],
        speed_high: [0.0; 4],
        speed_halo: [1.0; 4],
    };
}

impl Default for BodyLaw {
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// Geometric nonlinearity of the strings (Bank & Sujbert 2005): a string
/// vibrating with a large amplitude stretches, which drives its
/// longitudinal modes with the products of the transverse partials (sum and
/// difference frequencies: the "phantom partials"); their force on the
/// bridge reaches the board. It grows as the amplitude squared: the bass
/// brightens and growls at ff. One-way (the transverse motion is linear).
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize), serde(default))]
pub struct StringNonlinearity {
    pub enabled: bool,
    /// Young's modulus of the steel core (Pa); the core diameter follows
    /// from the inharmonicity, EA = E·π·d²/4 with B = π³E·d⁴/(64·T·L²).
    pub young: f64,
    /// Highest key computed, partials and longitudinal modes kept (Hz).
    pub max_note: u8,
    pub max_partial_hz: f64,
    pub max_long_hz: f64,
    /// Loss factor of the longitudinal modes.
    pub long_loss: f64,
    /// Share of the longitudinal force at the bridge that drives the board
    /// (string angle over the bridge, bridge rocking).
    pub coupling: f64,
    /// Another `coupling` for the plain strings, from the scale's
    /// `break_note` up. 0: `coupling` on every key, as it was. A share fitted
    /// on the wound strings' phantom partials (A1) is too much above them:
    /// where a sum of two partials falls on a longitudinal mode of a plain
    /// string, it rings as a lone line (G2 5.2 kHz, A2 5.6 kHz, F2 3.2 kHz),
    /// 42 dB louder for a note 12 dB louder (docs/nonlinearity.md).
    pub coupling_plain: f64,
    /// The longitudinal force pulls the bridge in the board's plane, where
    /// the board is stiff; it bends the board through its moment about the
    /// bridge foot, which grows with the board's wavenumber: low-frequency
    /// (quasi-static) tension changes hardly reach it. First-order high-pass
    /// at this corner (Hz).
    pub coupling_corner: f64,
    /// The strike's own stretching: while the hammer pushes, the string is
    /// stretched where the two pulses leave the strike point, and that
    /// strain sets the longitudinal modes ringing at once (the precursor a
    /// real bass's bridge carries 5–10 ms ahead of the transverse wave,
    /// docs/attack_rise.md). Off, the longitudinal modes start with the
    /// partials, after the contact.
    pub strike_stretch: bool,
    /// Scale on the strike's stretching force (1: as computed).
    pub strike_scale: f64,
}

impl Default for StringNonlinearity {
    fn default() -> Self {
        Self::DEFAULT
    }
}

impl StringNonlinearity {
    /// The share of the longitudinal force driving the board at a key:
    /// `coupling`, or `coupling_plain` on the plain strings (from
    /// `break_note`, the scale's first plain string) when it is set.
    pub fn coupling_at(&self, note: u8, break_note: u8) -> f64 {
        if self.coupling_plain > 0.0 && note >= break_note { self.coupling_plain } else { self.coupling }
    }

    pub const DEFAULT: Self = Self {
        enabled: true,
        young: 2.0e11,
        // Above E4 the first longitudinal mode passes 4 kHz and little is
        // left; above 8 kHz the longitudinal modes add nothing audible.
        max_note: 64,
        max_partial_hz: 5000.0,
        max_long_hz: 8000.0,
        long_loss: 0.005,
        // Phantom partials at the level of the references (≈ −28 dB below
        // the transverse partials in the bass at ff, tools/phantom_levels.py).
        coupling: 0.3,
        coupling_plain: 0.0,
        coupling_corner: 1000.0,
        strike_stretch: false,
        strike_scale: 1.0,
    };
}

/// Sympathetic resonance through the bridge.
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize), serde(default))]
pub struct SympatheticLaw {
    pub enabled: bool,
    /// Strings that only listen run their partials below this frequency.
    pub max_freq: f64,
    /// Scale on the bridge-to-string gain (1 = the one-way physical
    /// coupling). Measured against a Disklavier grand played with and
    /// without the pedal (Liang's pedalling dataset, tools/pedal_bench.py,
    /// close microphones): with 1, the energy the other strings add between
    /// the partials of a pedalled chord matches within 0.5–2.5 dB (middle
    /// −19.3 dB re the partials against −19.7, treble −24.1 against −21.8),
    /// and the chord's own partials sustain as on the Disklavier (no
    /// growth at the octaves); 0.25 left the halo 7–13 dB short.
    /// The coupling is one-way: a string ringing at its own frequency does
    /// not brake the bridge there, as real strings do, the more so where
    /// several share it (octaves). Once the free strings kept their load on
    /// the board (docs/pedal_drone.md), 1 left the middle's pedal halo
    /// 3.9 dB over the Disklavier's and B5 ringing 7 dB louder with the
    /// pedal in Chopin op. 10 no. 3; 0.6 matched the middle (+16.2 dB
    /// against +15.5) but cost the undamped top's sound below its
    /// fundamentals (bench 1.07 → 1.13). Back to 1 with [`Self::brake`]
    /// (docs/treble_halo.md): the middle's pedalled halo +14.7 dB against
    /// the Disklavier's +14.5, the top's halo as Plath's at its start
    /// (bench 1.143 → 1.066); preferred by ear, note by note.
    pub gain: f64,
    /// Cancel each key's own contribution to its bridge input.
    pub self_cancel: bool,
    /// The free strings brake the bridge where they ring (the two-way
    /// coupling to first order): each listening mode's drive is divided by
    /// 1 + Σ_k Y·Z_k over the other free strings' modes near its frequency,
    /// Y the board's transfer between their regions, Z_k a string's
    /// impedance at the bridge (from its own sympathetic response). Two sets:
    /// the undamped keys alone (pedal up) and every key (pedal down). Where
    /// no other free string shares a frequency (the undamped top under a
    /// struck note) it changes nothing; where several do (the octaves of a
    /// pedalled chord) it holds the bridge back as the real strings do.
    /// A `[sympathetic]` section saved before it existed reads `false`, so
    /// that the sound it kept does not change (a preset without the section
    /// takes the default instrument's, on).
    #[cfg_attr(feature = "serde", serde(default))]
    pub brake: bool,
    /// The rear duplex: behind the bridge each string runs on to its hitch
    /// pin or to a bar before it, and from the key `rear_from` up no felt
    /// lies on that length. It is a short string shaken by the bridge like
    /// any free string, whatever the dampers do: its modes (the rear
    /// length's, `soundboard.structure.back_length`, at the key's tension)
    /// listen to the bridge and push back on the board, one way
    /// (docs/capo_duplex.md). Off by default, and in a preset saved before
    /// it existed.
    #[cfg_attr(feature = "serde", serde(default))]
    pub rear: bool,
    #[cfg_attr(feature = "serde", serde(default = "rear_from"))]
    pub rear_from: u8,
    /// Decay rate (1/s) of the rear lengths beyond the string's own: their
    /// ends on the bridge's pins and on the plate.
    #[cfg_attr(feature = "serde", serde(default = "rear_loss"))]
    pub rear_loss: f64,
    /// A CPU economy: the board's modes at and above `bridge_below` only
    /// radiate. The strings hear the bridge through the modes below it (the
    /// listening strings run their partials below `max_freq`, the rear
    /// lengths higher), and the engine drives the modes above with the
    /// struck and the sympathetic forces together, in one bank instead of
    /// two, computing no bridge motion from them. Lost: what those modes add
    /// to the bridge's motion below their own frequencies, and the rear
    /// lengths' ring above `bridge_below`. Changed: what those modes
    /// radiate, from the struck strings as from the sympathetic ones,
    /// reaches the room through the microphones' estimate (after their
    /// delay zones and the case's fill) and no longer through the probes,
    /// which above [`crate::board::PROBES_BELOW`] carry that same estimate
    /// taken before them: the tail keeps its level, not its waveform
    /// (docs/performance.md, third round). Never below
    /// `soundboard.exact_below`: the modes driven at each key keep the
    /// bridge. Off by default.
    #[cfg_attr(feature = "serde", serde(default))]
    pub bridge_cut: bool,
    /// Where `bridge_cut` cuts (Hz).
    #[cfg_attr(feature = "serde", serde(default = "bridge_below"))]
    pub bridge_below: f64,
}

#[cfg(feature = "serde")]
fn rear_from() -> u8 {
    SympatheticLaw::DEFAULT.rear_from
}

#[cfg(feature = "serde")]
fn rear_loss() -> f64 {
    SympatheticLaw::DEFAULT.rear_loss
}

#[cfg(feature = "serde")]
fn bridge_below() -> f64 {
    SympatheticLaw::DEFAULT.bridge_below
}

impl SympatheticLaw {
    /// `rear_from` B3: on a concert grand the rear lengths of the top fifty
    /// keys or so are bare, the others lie under felt.
    pub const DEFAULT: Self = Self { enabled: true, max_freq: 5000.0, gain: 1.0, self_cancel: true, brake: true, rear: false, rear_from: 59, rear_loss: 0.0, bridge_cut: false, bridge_below: 10_000.0 };
}

/// Partial frequency of a stiff string: f_k = k·f0·sqrt(1 + B·k²).
pub fn partial_freq(f0: f64, b: f64, k: u32) -> f64 {
    let k = k as f64;
    k * f0 * (1.0 + b * k * k).sqrt()
}

/// Generic grand-piano string scale. Speaking lengths shrink by `ratio`
/// per octave from C8 down to `break_note`, then grow slowly to `len_a0`
/// (foreshortened, wound bass strings). Linear mass follows from the tension
/// and the fundamental. Placeholder until measured scales are digitised.
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize), serde(default))]
pub struct StringScale {
    pub len_c8: f64,
    pub ratio_per_octave: f64,
    pub break_note: u8,
    pub len_a0: f64,
    pub tension: f64,
    /// Takes each string's tension from `tension_curve` instead of `tension`
    /// and the unison's ramp.
    pub tension_by_key: bool,
    /// Tension of each string (N) by key (MIDI note, ascending), interpolated
    /// linearly and held beyond its ends. The default is the Steinway D of
    /// Chabassier & Duruflé's RT-425 (docs/steinway_d.md), fitted there on six
    /// measured strings: from C1, where the report starts, A0 to B0 holding C1's.
    pub tension_curve: [(f64, f64); TENSION_POINTS],
    /// Below `break_note`, takes each string's length from `wound_length_curve`
    /// instead of the straight line to `len_a0`.
    pub wound_lengths_by_key: bool,
    /// Speaking length (m) of the wound strings by key (MIDI note, ascending),
    /// interpolated linearly and held beyond its ends. The default is the same
    /// Steinway D's: its longest string is C1's, 2.007 m, and they shorten to
    /// 1.378 m at E2, where the plain wire starts again at 1.837 m.
    pub wound_length_curve: [(f64, f64); WOUND_LENGTH_POINTS],
}

/// Points of [`StringScale::tension_curve`].
pub const TENSION_POINTS: usize = 12;
/// Points of [`StringScale::wound_length_curve`].
pub const WOUND_LENGTH_POINTS: usize = 6;

/// A curve of (MIDI note, value), ascending, at `note`: linear between its
/// points, held beyond its ends.
fn interpolate(curve: &[(f64, f64)], note: u8) -> f64 {
    let m = note as f64;
    if m <= curve[0].0 {
        return curve[0].1;
    }
    for w in curve.windows(2) {
        if m <= w[1].0 {
            let t = (m - w[0].0) / (w[1].0 - w[0].0).max(1e-9);
            return w[0].1 + t * (w[1].1 - w[0].1);
        }
    }
    curve[curve.len() - 1].1
}

impl StringScale {
    pub const GRAND_2M: Self = Self {
        len_c8: 0.052,
        ratio_per_octave: 1.85,
        break_note: 48,
        len_a0: 1.45,
        tension: 750.0,
        tension_by_key: false,
        tension_curve: [
            (24.0, 1722.0),
            (26.0, 1798.0),
            (29.0, 1618.0),
            (33.0, 1190.0),
            (36.0, 915.0),
            (40.0, 741.0),
            (41.0, 799.0),
            (48.0, 759.0),
            (60.0, 741.0),
            (72.0, 696.0),
            (96.0, 670.0),
            (107.0, 588.0),
        ],
        wound_lengths_by_key: false,
        wound_length_curve: [(24.0, 2.007), (26.0, 1.975), (29.0, 1.91), (33.0, 1.76), (36.0, 1.6), (40.0, 1.378)],
    };

    /// The wound strings' speaking length (m) of `note`, from the curve.
    fn wound_length_at(&self, note: u8) -> f64 {
        interpolate(&self.wound_length_curve, note)
    }

    /// The tension each string of `note` carries, from the curve.
    pub fn tension_at(&self, note: u8) -> f64 {
        interpolate(&self.tension_curve, note)
    }


    pub fn length(&self, note: u8) -> f64 {
        let free = |m: f64| self.len_c8 * self.ratio_per_octave.powf((108.0 - m) / 12.0);
        let m = note as f64;
        let brk = self.break_note as f64;
        if m >= brk {
            free(m)
        } else if self.wound_lengths_by_key {
            self.wound_length_at(note)
        } else {
            let t = (brk - m) / (brk - 21.0);
            free(brk) + t * (self.len_a0 - free(brk))
        }
    }
}

/// Everything the voice needs for one key.
#[derive(Clone, Copy, Debug)]
pub struct NoteParams {
    pub f0: f64,
    pub b: f64,
    pub length: f64,
    pub tension: f64,
    /// Linear mass (kg/m).
    pub mu: f64,
    /// Striking point relative to the string length, from the agraffe end
    /// (the bridge is at the other end).
    pub strike_pos: f64,
    /// The strike point as the hammers hang (the law and its spread),
    /// before the technician moves this key's hammer on its shank: where
    /// the fixed hardware stands (the damper, the strings' ends as drawn),
    /// which a hammer moved alone does not take along.
    pub strike_hung: f64,
    /// Each string's departure from `strike_pos` (share of the length; first
    /// `strings` entries, zero mean).
    pub strike_offset: [f64; 3],
    /// Width of the felt contact patch (m).
    pub contact_width: f64,
    pub hammer: HammerParams,
    pub strings: usize,
    /// Detuning of each string in cents (first `strings` entries).
    pub detune: [f64; 3],
}

impl NoteParams {
    /// Rate (1/s) coupling the strings through the bridge at frequency f:
    /// ε = (T/L)·Y(f). Re ε is one string's bridge loss.
    pub fn coupling(&self, bridge: &BridgeLaw, f: f64) -> crate::complex::C64 {
        bridge.admittance(f).scale(self.tension / self.length)
    }
}

/// One value per key, A0 to C8, 0 where nothing is set. In a preset: the
/// keys that are set, as pairs of MIDI note and value.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct KeyTable(pub [f32; 88]);

impl KeyTable {
    pub const FLAT: Self = Self([0.0; 88]);

    /// The value at `note` (MIDI), 0 outside the keyboard.
    pub fn at(&self, note: u8) -> f64 {
        if (21..=108).contains(&note) { self.0[(note - 21) as usize] as f64 } else { 0.0 }
    }

    pub fn set(&mut self, note: u8, value: f64) {
        if (21..=108).contains(&note) {
            self.0[(note - 21) as usize] = value as f32;
        }
    }

    /// Whether `value` stays finite once stored (as f32).
    pub fn holds(value: f64) -> bool {
        (value as f32).is_finite()
    }

    pub fn is_flat(&self) -> bool {
        self.0.iter().all(|&v| v == 0.0)
    }

    /// 1 + the value at `note`, never under `floor`: what multiplies the
    /// law's own value there.
    pub fn factor(&self, note: u8, floor: f64) -> f64 {
        (1.0 + self.at(note)).max(floor)
    }
}

impl Default for KeyTable {
    fn default() -> Self {
        Self::FLAT
    }
}

#[cfg(feature = "serde")]
impl serde::Serialize for KeyTable {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeSeq;
        let set: Vec<(f64, f64)> = self.0.iter().enumerate().filter(|(_, v)| **v != 0.0).map(|(i, &v)| (21.0 + i as f64, v as f64)).collect();
        let mut seq = serializer.serialize_seq(Some(set.len()))?;
        for pair in &set {
            seq.serialize_element(pair)?;
        }
        seq.end()
    }
}

#[cfg(feature = "serde")]
impl<'de> serde::Deserialize<'de> for KeyTable {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let pairs = Vec::<(f64, f64)>::deserialize(deserializer)?;
        let mut table = Self::FLAT;
        for (note, value) in pairs {
            if note.fract() != 0.0 || !(21.0..=108.0).contains(&note) {
                return Err(serde::de::Error::custom(format!("key table: {note} is not a key (whole MIDI notes, 21 to 108)")));
            }
            if !KeyTable::holds(value) {
                return Err(serde::de::Error::custom(format!("key table: {value} at key {note} is not a value it can hold")));
            }
            table.0[note as usize - 21] = value as f32;
        }
        Ok(table)
    }
}

/// What a piano technician sets key by key so that the instrument is even:
/// each table is a deviation from the law of the whole keyboard, 0 being the
/// law itself. Voicing, unison and blow are relative, +0.1 ten per cent more;
/// the strike point is in millimetres, as a hammer is moved on its shank.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize), serde(default))]
pub struct Technician {
    /// Voicing: the hardness of the hammer's felt (needled softer, filed or
    /// hardened), Q0 × (1 + v).
    pub voicing: KeyTable,
    /// How far apart the key's strings are tuned, the unison's width
    /// × (1 + v), never under the law's least spread: −1 is the closest
    /// unison.
    pub unison: KeyTable,
    /// Where the hammer meets the strings: v millimetres added to the law's
    /// strike point, further from the agraffe when v > 0 (the hammer's place
    /// on its shank), never nearer the agraffe than half the felt's contact.
    pub strike: KeyTable,
    /// The hammer's speed for a given blow on the key × (1 + v): let-off,
    /// blow distance and the key's friction, the action's regulation.
    pub blow: KeyTable,
}

impl Technician {
    pub const NONE: Self = Self { voicing: KeyTable::FLAT, unison: KeyTable::FLAT, strike: KeyTable::FLAT, blow: KeyTable::FLAT };

    /// The felt's hardness at `note`, relative to the law's.
    pub fn hardness(&self, note: u8) -> f64 {
        self.voicing.factor(note, 0.05)
    }

    /// The unison's width at `note`, relative to the law's.
    pub fn width(&self, note: u8) -> f64 {
        self.unison.factor(note, 0.0)
    }

    /// How far this key's hammer is moved from the law's strike point (m),
    /// further from the agraffe when positive.
    pub fn strike_shift(&self, note: u8) -> f64 {
        1e-3 * self.strike.at(note)
    }

    /// The hammer's speed at `note`, relative to the law's.
    pub fn speed(&self, note: u8) -> f64 {
        self.blow.factor(note, 0.05)
    }
}

/// MIDI velocity → hammer speed (m/s): vmin·(vmax/vmin)^(t^curve), t =
/// (velocity − 1)/126. With curve 1 the map is exponential, the
/// logarithmic map of the recording pianos (Goebl & Bresin 2003); below 1
/// it opens the soft end. Fitted on two Disklavier grands (tools/
/// velocity_fit.py): BiVib's, recorded at ten velocities per key, and
/// Liang's, at 49, 80 and 96. At velocity 12, BiVib's level re velocity
/// 100 falls 18 (bass) to 31 dB (treble), where the earlier exponential
/// 0.6–4.2 m/s fell 11–20 dB; 0.26–4.4 m/s with curve 0.75 follows both
/// within 1–2.5 dB from the bass to the treble (2.4 dB rms over every
/// third key, against 3.5). The two pianos differ by 20–25 % in their
/// mid-range slope, the fit sits between them. The speed at velocity 100
/// (2.8 m/s), where the felt and the brightness were set (docs/
/// brightness.md), is kept: [`VelocityLaw::PLAYBACK`], the default.
///
/// A Disklavier records and plays back on one scale: the velocity is its
/// hammer-speed sensor's reading, and playback drives the hammer to that
/// speed. From 2026-10-24 to 2026-12-10 the default was a law fitted on
/// recorded performances (0.205–5.6 m/s, curve 0.78, tools/
/// velocity_fit_pieces.py), on the reading that fingers record on a
/// steeper scale. Liang's pieces are played back, not played (their two
/// takes have the same MIDI to the millisecond), and are as steep as
/// MAESTRO's live ones: the steeper slope belongs to notes measured within
/// a piece, mostly loud chord notes of the middle, which the faster law
/// did not fix (docs/bench.md). That law stays an overlay:
/// archive/presets/touch/recorded_performances.toml.
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize), serde(default))]
pub struct VelocityLaw {
    pub vmin: f64,
    pub vmax: f64,
    pub curve: f64,
}

impl VelocityLaw {
    pub const DEFAULT: Self = Self::PLAYBACK;
    /// The scale a Disklavier plays back (BiVib's and Liang's isolated notes).
    pub const PLAYBACK: Self = Self { vmin: 0.26, vmax: 4.4, curve: 0.75 };
    /// Fit of the Salamander layers (sampler velocity ranges), 1.4 dB rms.
    pub const SALAMANDER_LAYERS: Self = Self { vmin: 0.4, vmax: 4.0, curve: 1.0 };

    pub fn hammer_speed(&self, velocity: u8) -> f64 {
        let t = (velocity.clamp(1, 127) as f64 - 1.0) / 126.0;
        self.vmin * (self.vmax / self.vmin).powf(t.powf(self.curve))
    }
}

/// `limiter_lookahead_ms` as saved: a value that is not finite is an error
/// naming it (as the equaliser's and the compressor's are).
#[cfg(feature = "serde")]
fn finite_lookahead<'de, D: serde::Deserializer<'de>>(d: D) -> Result<f64, D::Error> {
    let v = <f64 as serde::Deserialize>::deserialize(d)?;
    if v.is_finite() {
        Ok(v)
    } else {
        Err(serde::de::Error::custom(format!("limiter_lookahead_ms is not a finite number ({v})")))
    }
}

/// The whole instrument description: laws evaluated per key.
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize), serde(default))]
pub struct PianoModel {
    pub a4: f64,
    pub velocity: VelocityLaw,
    pub inharmonicity: InharmonicityLaw,
    pub stretch: StretchLaw,
    pub temperament: TemperamentLaw,
    /// Intrinsic string losses (the bridge adds its own through coupling).
    pub losses: LossLaw,
    pub scale: StringScale,
    pub unison: UnisonLaw,
    /// Smooth bridge law, used when `soundboard` is None.
    pub bridge: BridgeLaw,
    pub polarization: PolarizationLaw,
    /// Modal soundboard: bridge admittance at each key and radiation.
    #[cfg_attr(feature = "serde", serde(deserialize_with = "crate::soundboard::deserialize_saved"))]
    pub soundboard: Option<crate::soundboard::SoundboardParams>,
    pub damper: DamperLaw,
    pub sympathetic: SympatheticLaw,
    /// Longitudinal modes driven by the transverse motion (phantom partials).
    pub nonlinear: StringNonlinearity,
    pub noise: NoiseLaw,
    /// The body's halo after each strike (crate::body).
    pub body: BodyLaw,
    /// The room around the piano (early reflections and reverberation).
    pub room: crate::room::RoomParams,
    /// The cast-iron frame (driven by the agraffes) and the rim (driven by
    /// the board's edges); both need the soundboard.
    pub frame: crate::structure::FrameParams,
    pub rim: crate::structure::RimParams,
    /// Musician's controls, offsets on top of every value here
    /// ([`crate::macros`]).
    pub macros: crate::macros::Macros,
    /// What a technician sets key by key, each as a deviation from the laws
    /// here ([`Technician`]).
    pub technician: Technician,
    /// Felt softening when the una corda pedal shifts the action fully.
    pub una_corda_softening: f64,
    /// Share of the sideways shift at full soft pedal: 1 on a grand (una
    /// corda); 0 on an upright, whose soft pedal moves the hammers closer
    /// to the strings instead (`half_blow`).
    pub una_corda_shift: f64,
    /// Hammer speed lost at full soft pedal: the half-blow rail of an
    /// upright shortens the hammers' throw (0 on a grand).
    pub half_blow: f64,
    /// Thickness (mm) of the felt strip that an upright's middle pedal
    /// lowers between hammers and strings (practice mute); 0: the middle
    /// pedal is a sostenuto.
    pub mute_felt: f64,
    /// Time (s) an upright's action needs after a key's release before it
    /// can throw the hammer at full speed again: without the grand's double
    /// escapement, the key must rise nearly all the way for the jack to
    /// reset under the hammer. 0: a grand (repetition at any time).
    pub repetition_time: f64,
    /// Share of the hammer speed left for a re-strike right at the release
    /// (smoothstep up to 1 over `repetition_time`): the hammer is thrown from
    /// closer and slower, never not at all.
    pub repetition_floor: f64,
    /// Output level (dB): close microphones hear the piano louder than
    /// distant ones; presets set it to keep a comparable loudness.
    pub output_gain_db: f64,
    /// Output limiter (crate::limiter): 0 off, 1 on. Nothing leaves above
    /// `limiter_ceiling_db` (dBFS); without it a loud treble attack can
    /// pass full scale and clip further down the chain.
    pub limiter: f64,
    pub limiter_ceiling_db: f64,
    /// Look-ahead (ms) of the limiter: the output is delayed by this much
    /// and the gain falls along a ramp before a peak instead of in one step
    /// (0: no delay, the default). Must be finite.
    #[cfg_attr(feature = "serde", serde(deserialize_with = "finite_lookahead"))]
    pub limiter_lookahead_ms: f64,
    /// The recording chain's compressor (crate::dynamics), before the
    /// limiter: a mastering stage, not a part of the piano, off by default
    /// (docs/limiter.md).
    pub compressor: crate::dynamics::Compressor,
    /// The recording chain's equaliser (crate::eq), the engine's last stage:
    /// not a part of the piano, flat by default (docs/eq.md). A preset or
    /// saved state from before it reads flat.
    pub eq: crate::eq::Eq,
    /// Multiplies Stulov's Q0 (felt hardness / voicing).
    pub hardness: f64,
    /// Extra hardness growth per key around C4: Q0 ×= e^{slope·(n − 40)}
    /// (voicing; Stulov's fit grows as e^{0.045·n}).
    pub hardness_slope: f64,
    /// The same slope below key 40 (C4): bass hammers are large and soft.
    pub hardness_slope_bass: f64,
    /// Further growth above C6 (key 64): Q0 ×= e^{slope·(n − 64)}. With the
    /// flexible shank the top's fundamentals gain more than its partials
    /// 2–4; the top hammers are voiced harder (docs/top_level.md). 0.15:
    /// at 0.2 the top's mf attack had partials 2–3 10 dB over eight real
    /// grands (docs/bench.md, 2026-10-30).
    pub hardness_slope_top: f64,
    /// Inner felt: Q_core·(u − depth)^core_p added to the top felt's
    /// Q0·u^p, Q_core relative to Stulov's Q0 of the key (0: single layer),
    /// with the depth (mm) of the top felt in the bass (A0), the middle
    /// (C4) and the treble (C8), linear in between. With depth 0 and
    /// core_p above p, the felt is graded: it stiffens continuously as it
    /// is compressed, as a felt whose density grows towards the core.
    pub core_hardness: f64,
    pub core_p: f64,
    pub core_depth_bass: f64,
    pub core_depth_mid: f64,
    pub core_depth_treble: f64,
    /// Extra felt exponent in the bass, growing linearly from C4 to A0:
    /// bass hammers have a soft surface over a very hard core, round at pp,
    /// biting at ff.
    pub p_bass: f64,
    /// Added to Stulov's exponent p (Russell: 2–4, Stulov: 3.7–5) of the
    /// top felt; the layered hammer is modelled by the core below.
    pub p_offset: f64,
    /// Multiplies Stulov's hysteresis time α.
    pub hysteresis: f64,
    /// Multiplies the felt contact width (spatial low-pass of the strike).
    pub contact_width_scale: f64,
    /// Multiplies Stulov's hammer masses (light leather-covered fortepiano
    /// hammers, small upright hammers).
    pub hammer_mass_scale: f64,
    /// Added to `hammer_mass_scale` per key above C4, taken off below.
    pub hammer_mass_slope: f64,
    /// The shank bends: of the hammer's effective mass, `shank_share` is
    /// the shank's, linked to the head by a spring whose mode (head against
    /// shank) is at `shank_freq` (Hz), with loss factor `shank_loss`. A
    /// contact much shorter than that mode's half period (the treble) meets
    /// the head alone; a long one (the bass) the whole hammer. 0: rigid.
    /// 0.3 and 300 Hz: the top's attack comes within 1 dB of eight real
    /// grands' against the middle (−10.6 dB before, docs/top_level.md).
    pub shank_share: f64,
    pub shank_freq: f64,
    pub shank_loss: f64,
    /// The head-against-shank mode up to C5 (Hz), going to `shank_freq` at
    /// C6 (geometric in between; 0: `shank_freq` everywhere). At 300 Hz,
    /// whose period is the middle's contact time (3.3 ms), D#4–F#4's attack
    /// had 10–15 dB more 8–11 kHz than their neighbours, at velocities
    /// 40–75; at 700 Hz they sit on the real grands' (docs/felt.md). A
    /// preset or saved state from before it reads 0, so that it keeps its
    /// sound.
    #[cfg_attr(feature = "serde", serde(default))]
    pub shank_freq_mid: f64,
    /// Strike point (fraction of the speaking length from the agraffe) up
    /// to C6, 0.05 closer to the agraffe at C8.
    pub strike_ratio: f64,
    /// How much nearer the agraffe the strike point is at C8 than at C6, falling
    /// linearly between them (share of the length).
    pub strike_ratio_top: f64,
    /// Each hammer's own departure from the strike law, as a real action is
    /// regulated by hand (share of the length, rms over the keyboard): a fixed
    /// offset per key, the same at every build. With one value at every key a
    /// partial whose node falls on it is lost on a whole block of keys (25 ×
    /// 0.12 = 3: the 25th partial of A#3–D#4, 40 to 60 dB under a real grand's).
    /// A real concert grand's strike points, read at its bridge from A0 to C#3,
    /// scatter by 0.0005–0.001 about their mean, and by 0.001 between two
    /// states a year apart. 0: every key on the law, and any preset saved before.
    #[cfg_attr(feature = "serde", serde(default))]
    pub strike_ratio_spread: f64,
}

/// A fixed number for each key, of zero mean and unit rms over A0–C8, the same
/// on every build and platform (splitmix64 of the key, uniform, normalised).
fn key_offset(note: u8) -> f64 {
    let raw = |note: u8| splitmix_unit(note as u64);
    let n = 88.0;
    let mean = (21..=108).map(raw).sum::<f64>() / n;
    let rms = ((21..=108).map(|k| (raw(k) - mean).powi(2)).sum::<f64>() / n).sqrt();
    (raw(note) - mean) / rms
}

/// Uniform in [−1, 1), a fixed function of `x` (splitmix64).
fn splitmix_unit(x: u64) -> f64 {
    let mut z = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^= z >> 31;
    2.0 * ((z >> 11) as f64 / (1u64 << 53) as f64) - 1.0
}

impl Default for PianoModel {
    fn default() -> Self {
        Self {
            a4: 440.0,
            velocity: VelocityLaw::DEFAULT,
            inharmonicity: InharmonicityLaw::SALAMANDER_C5,
            stretch: StretchLaw::SALAMANDER_C5,
            temperament: TemperamentLaw::EQUAL,
            losses: LossLaw::SALAMANDER_STRING,
            scale: StringScale::GRAND_2M,
            unison: UnisonLaw::GRAND,
            bridge: BridgeLaw::SALAMANDER_C5,
            polarization: PolarizationLaw::DEFAULT,
            soundboard: Some(crate::soundboard::SoundboardParams::DEFAULT),
            damper: DamperLaw::GRAND,
            sympathetic: SympatheticLaw::DEFAULT,
            nonlinear: StringNonlinearity::DEFAULT,
            noise: NoiseLaw::DEFAULT,
            body: BodyLaw::DEFAULT,
            room: crate::room::RoomParams::CONCERT_HALL,
            frame: crate::structure::FrameParams::GRAND_2M,
            rim: crate::structure::RimParams::GRAND_2M,
            macros: crate::macros::Macros::NONE,
            technician: Technician::NONE,
            una_corda_softening: 0.6,
            una_corda_shift: 1.0,
            half_blow: 0.0,
            mute_felt: 0.0,
            repetition_time: 0.0,
            repetition_floor: 0.5,
            output_gain_db: 0.0,
            limiter: 1.0,
            limiter_ceiling_db: -1.0,
            limiter_lookahead_ms: 0.0,
            compressor: crate::dynamics::Compressor::OFF,
            eq: crate::eq::Eq::FLAT,
            // Top felt 0.3 × Stulov, with the core shallower at C4 and less
            // hysteresis: the middle's ff goes further into the core with a
            // steeper pulse (C4 ff: 44 N, 1.9 ms). 0.2 left the middle dull
            // at 2–8 kHz (docs/middle_highs.md). Above C4 the felt follows
            // Stulov's growth alone: 0.02 more made the treble's partials
            // 3–6 too strong in the attack once the main bridge was smooth.
            hardness: 0.3,
            hardness_slope: 0.0,
            hardness_slope_bass: 0.02,
            hardness_slope_top: 0.15,
            p_bass: 0.0,
            // Graded felt (docs/felt.md): Q0·u^p + 2·Q0_Stulov·u^7, no
            // threshold. The former two-layer hammer (a core 30 × Stulov,
            // 0.8/0.45/0.4 mm under the top felt, docs/presence.md) switched
            // the mf attack between too dark and too bright within 0.03 mm
            // of depth; scored against eight real grands (tools/bench.py)
            // the graded felt gives 1.58 against 1.66, the mf attack of the
            // bass within the real pianos (4–8 kHz share: z −4.5 → −0.5).
            core_hardness: 2.0,
            core_p: 7.0,
            core_depth_bass: 0.0,
            core_depth_mid: 0.0,
            core_depth_treble: 0.0,
            p_offset: 0.0,
            // 0.3 with the single felt (docs/middle_highs.md); with a contact
            // per string, 0.6 scores better against the real grands (bench
            // 1.03 against 1.07) and fills the treble's spectral dips
            // (docs/strike_shape.md).
            hysteresis: 0.6,
            contact_width_scale: 1.0,
            hammer_mass_scale: 1.0,
            hammer_mass_slope: 0.0,
            shank_share: 0.3,
            shank_freq: 300.0,
            shank_loss: 0.1,
            shank_freq_mid: 700.0,
            strike_ratio: 0.12,
            strike_ratio_top: 0.05,
            strike_ratio_spread: 0.0,
        }
    }
}

impl PianoModel {
    /// (key, Σ √(T·μ) over its strings, kg/s) of the keys whose dampers
    /// rest on their strings: their load on the bridge.
    pub fn damped_strings(&self) -> Vec<(u8, f64)> {
        (21..=self.damper.highest_note.min(108))
            .map(|n| {
                let p = self.note(n);
                (n, p.strings as f64 * (p.tension * p.mu).sqrt())
            })
            .collect()
    }

    /// What each key's strings hold the bridge with (N/m): T·(1/L + 1/l)
    /// per string, L its speaking length and l its rear length
    /// ([`crate::fem::BoardStructure::strings`]).
    pub fn string_hold(&self, structure: &crate::fem::BoardStructure) -> crate::fem::StringHold {
        let mut hold = crate::fem::StringHold::default();
        for (i, h) in hold.0.iter_mut().enumerate() {
            let note = 21 + i as u8;
            let p = self.note(note);
            *h = (p.strings as f64 * p.tension * (1.0 / p.length + 1.0 / structure.back_length_at(note).max(1e-3))) as f32;
        }
        hold
    }

    /// What each key's strings hold the bridge's top with along their own
    /// length (N/m): E·A·(1/L + 1/l) per string, the steel's section from
    /// the string's inharmonicity, B = π²·E·I/(T·L²), in series with what
    /// the bridge pins give (`grip_pin_stiffness`)
    /// ([`crate::fem::BoardStructure::strings_grip`]).
    pub fn string_grip(&self, structure: &crate::fem::BoardStructure) -> crate::fem::StringHold {
        const STEEL: f64 = 2.0e11;
        let mut grip = crate::fem::StringHold::default();
        for (i, g) in grip.0.iter_mut().enumerate() {
            let note = 21 + i as u8;
            let p = self.note(note);
            let ei = p.b * p.tension * p.length * p.length / (std::f64::consts::PI * std::f64::consts::PI);
            let d2 = (64.0 * ei / (std::f64::consts::PI * STEEL)).sqrt();
            let ea = STEEL * std::f64::consts::PI * d2 / 4.0;
            let steel = ea * (1.0 / p.length + 1.0 / structure.back_length_at(note).max(1e-3));
            // The pins in series with the steel, string by string.
            let pins = structure.grip_pin_stiffness;
            let held = if pins > 0.0 { steel * pins / (steel + pins) } else { steel };
            *g = (p.strings as f64 * held) as f32;
        }
        grip
    }

    /// The soundboard's parameters as it is built: with the strings in its
    /// structure, their hold from this scale.
    pub fn board_params(&self) -> Option<crate::soundboard::SoundboardParams> {
        self.soundboard.map(|mut p| {
            if p.structure.enabled && p.structure.strings {
                p.structure.hold = self.string_hold(&p.structure);
                if p.structure.strings_grip {
                    p.structure.grip = self.string_grip(&p.structure);
                }
            }
            p
        })
    }

    /// Every key's first partials ([`crate::board::IN_POWER_PARTIALS`] at
    /// most, within [`crate::board::IN_POWER_RANGE`]): (key, ω in rad/s), the
    /// fundamentals last, which each pass of the setting then favours.
    fn key_partials(&self) -> Vec<(u8, f64)> {
        let notes: Vec<_> = (21..=108u8).map(|n| (n, self.note(n))).collect();
        (1..=crate::board::IN_POWER_PARTIALS)
            .rev()
            .flat_map(|k| {
                let k = k as f64;
                notes.iter().map(move |(n, np)| (*n, std::f64::consts::TAU * k * np.f0 * (1.0 + np.b * k * k).sqrt()))
            })
            .filter(|&(_, w)| {
                let (from, to) = crate::board::IN_POWER_RANGE;
                (from..to).contains(&(w / std::f64::consts::TAU))
            })
            .collect()
    }

    /// The soundboard, held and loaded by the strings.
    pub fn board(&self) -> Option<crate::soundboard::Soundboard> {
        self.board_params().map(|p| {
            let mut sb = crate::soundboard::Soundboard::new(p);
            sb.load_strings(&self.damped_strings());
            if sb.params.case_field_in_power {
                sb.partials = self.key_partials();
            }
            sb
        })
    }

    /// The head-against-shank mode of key `m` (MIDI), Hz.
    pub fn shank_freq_at(&self, m: f64) -> f64 {
        if self.shank_freq_mid <= 0.0 {
            return self.shank_freq;
        }
        let t = ((84.0 - m) / 12.0).clamp(0.0, 1.0);
        self.shank_freq * (self.shank_freq_mid / self.shank_freq).powf(t)
    }

    /// The hammer's speed (m/s) for `velocity` on `note`: the velocity law
    /// and the key's own regulation (`technician.blow`).
    pub fn hammer_speed(&self, note: u8, velocity: u8) -> f64 {
        self.velocity.hammer_speed(velocity) * self.technician.speed(note)
    }

    pub fn note(&self, note: u8) -> NoteParams {
        let f0 = note_freq(note, self.a4) * 2f64.powf((self.stretch.cents(note) + self.temperament.cents(note)) / 1200.0);
        let length = self.scale.length(note);
        let tension = if self.scale.tension_by_key {
            self.scale.tension_at(note)
        } else {
            self.scale.tension * self.unison.tension_share(note)
        };
        let mu = tension / (2.0 * length * f0).powi(2);
        // ≈1/8 of the length up to C6, closer to the agraffe in the high treble.
        let m = note as f64;
        let strike_law = if m <= 84.0 { self.strike_ratio } else { self.strike_ratio - self.strike_ratio_top * (m - 84.0) / 24.0 };
        let strike_pos = if self.strike_ratio_spread != 0.0 { strike_law + self.strike_ratio_spread * key_offset(note) } else { strike_law };
        // The technician's hand on this key: 0 leaves every law as it is.
        let tech = &self.technician;
        let contact_width = (0.008 - 0.004 * (m - 21.0) / 87.0) * self.contact_width_scale;
        // A hammer moved on its shank, by millimetres: never so near the
        // agraffe that its felt would reach past the speaking length on any
        // of its strings (the unison's own strike offsets counted). A key
        // the technician has touched gets that clearance even where the law
        // alone would not leave it (a felt widened past the law's room); an
        // untouched key stays on the law, bit for bit.
        let strike_hung = strike_pos;
        let strike_offset = self.unison.strike_offsets(note);
        let strike_pos = if tech.strike.at(note) != 0.0 {
            let nearest = strike_offset[..self.unison.strings(note)].iter().copied().fold(0.0, f64::min);
            let floor = 0.5 * contact_width / length - nearest;
            (strike_pos + tech.strike_shift(note) / length).max(floor)
        } else {
            strike_pos
        };
        let mut hammer = hammer_stulov(note);
        hammer.mass_kg *= self.hammer_mass_scale + self.hammer_mass_slope * (m - 60.0);
        if self.shank_share > 0.0 && self.shank_freq > 0.0 {
            let total = hammer.mass_kg;
            let share = self.shank_share.clamp(0.0, 0.9);
            hammer.mass_kg = total * (1.0 - share);
            hammer.shank_mass = total * share;
            let reduced = hammer.mass_kg * hammer.shank_mass / total;
            let w = std::f64::consts::TAU * self.shank_freq_at(m);
            hammer.shank_k = reduced * w * w;
            hammer.shank_c = self.shank_loss * reduced * w;
        }
        let key = note as f64 - 20.0;
        let slope = if key < 40.0 { self.hardness_slope_bass } else { self.hardness_slope };
        // The core keeps Stulov's stiffness of the key, whatever the voicing
        // of the top felt.
        let base_q0 = hammer.q0;
        hammer.q0 *= self.hardness * (slope * (key - 40.0) + self.hardness_slope_top * (key - 64.0).max(0.0)).exp();
        if tech.voicing.at(note) != 0.0 {
            hammer.q0 *= tech.hardness(note);
        }
        hammer.p += self.p_offset + self.p_bass * ((40.0 - key) / 39.0).max(0.0);
        hammer.core_q = self.core_hardness * base_q0;
        hammer.core_p = self.core_p;
        let depth = if m <= 60.0 {
            let t = ((m - 21.0) / 39.0).clamp(0.0, 1.0);
            self.core_depth_bass + (self.core_depth_mid - self.core_depth_bass) * t
        } else {
            let t = ((m - 60.0) / 48.0).clamp(0.0, 1.0);
            self.core_depth_mid + (self.core_depth_treble - self.core_depth_mid) * t
        };
        hammer.core_depth = depth * 1e-3;
        hammer.alpha *= self.hysteresis;
        NoteParams {
            f0,
            b: self.inharmonicity.b(note),
            length,
            tension,
            mu,
            strike_pos,
            strike_hung,
            strike_offset,
            contact_width,
            hammer,
            strings: self.unison.strings(note),
            detune: if tech.unison.at(note) != 0.0 { self.unison.detune_scaled(note, tech.width(note)) } else { self.unison.detune(note) },
        }
    }
}

/// Hammer felt parameters for a key, from Stulov's fits over keys 1..88
/// (Stulov, ICA 2009). Static law F = Q0·u^p with u in mm.
#[derive(Clone, Copy, Debug)]
pub struct HammerParams {
    pub mass_kg: f64,
    pub p: f64,
    /// Stiffness Q0 in N/mm^p.
    pub q0: f64,
    /// Hysteresis time α (s) of F = Q0·[u^p + α·d(u^p)/dt].
    pub alpha: f64,
    /// Hard core under the top felt: once the felt is compressed by
    /// `core_depth` (m), it adds Q_core·(u − depth)^p_core (Q_core in
    /// N/mm^p_core). Q_core = 0: single-layer felt.
    pub core_q: f64,
    pub core_p: f64,
    pub core_depth: f64,
    /// Flexible shank: its effective mass (kg, 0: rigid hammer of
    /// `mass_kg`), and the stiffness (N/m) and damping (N·s/m) linking it to
    /// the head (`mass_kg`).
    pub shank_mass: f64,
    pub shank_k: f64,
    pub shank_c: f64,
}

pub fn hammer_stulov(note: u8) -> HammerParams {
    let n = (note as f64 - 20.0).clamp(1.0, 88.0);
    HammerParams {
        shank_mass: 0.0,
        shank_k: 0.0,
        shank_c: 0.0,
        core_q: 0.0,
        core_p: 2.5,
        core_depth: 1e-3,
        mass_kg: (11.074 - 0.074 * n + 1e-4 * n * n) * 1e-3,
        p: 3.7 + 0.015 * n,
        q0: 183.0 * (0.045 * n).exp(),
        // The published quadratic fit (JOS PASP, "Including Hysteresis")
        // turns negative above key ~85; floor it at 30 µs.
        alpha: (248.0 + 1.83 * n - 0.055 * n * n).max(30.0) * 1e-6,
    }
}

impl HammerParams {
    /// Stiffness in SI units (N/m^p), for u in metres.
    pub fn q_si(&self) -> f64 {
        self.q0 * 1000f64.powf(self.p)
    }

    /// Maximum felt compression (m) against a rigid surface at speed `v` (m/s).
    pub fn max_compression_rigid(&self, v: f64) -> f64 {
        // Energy balance m·V²/2 = Q0·u^(p+1)/(p+1), with Q0 in N/mm^p:
        // N·m / (N/mm^p) = 1000·mm^(p+1).
        let u_mm = (1000.0 * (self.p + 1.0) * self.mass_kg * v * v / (2.0 * self.q0)).powf(1.0 / (self.p + 1.0));
        u_mm * 1e-3
    }

    /// Contact duration (s) against a rigid surface, closed form for the
    /// power law: t0 = 2√π·u_max/V · Γ(1+a)/Γ(a+½), a = 1/(p+1).
    pub fn contact_time_rigid(&self, v: f64) -> f64 {
        let a = 1.0 / (self.p + 1.0);
        let ratio = (ln_gamma(1.0 + a) - ln_gamma(a + 0.5)).exp();
        2.0 * std::f64::consts::PI.sqrt() * self.max_compression_rigid(v) / v * ratio
    }
}

/// Lanczos approximation (g = 7, n = 9), |error| < 1e-13 for x > 0.
pub fn ln_gamma(x: f64) -> f64 {
    const C: [f64; 9] = [
        0.999_999_999_999_809_9,
        676.520_368_121_885_1,
        -1_259.139_216_722_402_8,
        771.323_428_777_653_1,
        -176.615_029_162_140_6,
        12.507_343_278_686_905,
        -0.138_571_095_265_720_12,
        9.984_369_578_019_572e-6,
        1.505_632_735_149_311_6e-7,
    ];
    if x < 0.5 {
        let pi = std::f64::consts::PI;
        return (pi / (pi * x).sin()).ln() - ln_gamma(1.0 - x);
    }
    let x = x - 1.0;
    let mut s = C[0];
    for (i, c) in C.iter().enumerate().skip(1) {
        s += c / (x + i as f64);
    }
    let t = x + 7.5;
    0.5 * (2.0 * std::f64::consts::PI).ln() + (x + 0.5) * t.ln() - t + s.ln()
}

impl Default for InharmonicityLaw {
    fn default() -> Self {
        Self::SALAMANDER_C5
    }
}

impl Default for StretchLaw {
    fn default() -> Self {
        Self::SALAMANDER_C5
    }
}

impl Default for TemperamentLaw {
    fn default() -> Self {
        Self::EQUAL
    }
}

impl Default for LossLaw {
    fn default() -> Self {
        Self::SALAMANDER_STRING
    }
}

impl Default for StringScale {
    fn default() -> Self {
        Self::GRAND_2M
    }
}

impl Default for UnisonLaw {
    fn default() -> Self {
        Self::GRAND
    }
}

impl Default for BridgeLaw {
    fn default() -> Self {
        Self::SALAMANDER_C5
    }
}

impl Default for PolarizationLaw {
    fn default() -> Self {
        Self::DEFAULT
    }
}

impl Default for DamperLaw {
    fn default() -> Self {
        Self::GRAND
    }
}

impl Default for NoiseLaw {
    fn default() -> Self {
        Self::DEFAULT
    }
}

impl Default for SympatheticLaw {
    fn default() -> Self {
        Self::DEFAULT
    }
}

impl Default for VelocityLaw {
    fn default() -> Self {
        Self::DEFAULT
    }
}

#[cfg(test)]
mod tests {
    /// Without a spread every key strikes on the law, to the bit; with one,
    /// each key moves by its own fixed offset, of the spread's rms over the
    /// keyboard and zero mean, and the same at every call.
    #[test]
    fn each_hammer_keeps_its_own_strike_point() {
        let law = super::PianoModel::default();
        assert_eq!(law.strike_ratio_spread, 0.0);
        let spread = super::PianoModel { strike_ratio_spread: 0.001, ..law.clone() };
        let d: Vec<f64> = (21..=108u8).map(|n| spread.note(n).strike_pos - law.note(n).strike_pos).collect();
        let mean = d.iter().sum::<f64>() / 88.0;
        let rms = (d.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / 88.0).sqrt();
        assert!(mean.abs() < 1e-12 && (rms - 0.001).abs() < 1e-12, "mean {mean}, rms {rms}");
        assert!(d.iter().all(|x| x.abs() <= 0.001 * 3f64.sqrt() * 1.2));
        assert!(d.windows(2).filter(|w| (w[0] - w[1]).abs() < 1e-5).count() < 3);
        assert_eq!(spread.note(60).strike_pos, spread.note(60).strike_pos);
        assert_eq!(law.note(60).strike_pos, 0.12);
    }

    /// The strings of a unison: none apart by default; with a spread, each
    /// string of a bichord or trichord off the key's point by a fixed amount,
    /// of zero mean and the spread's rms within the unison; a single string
    /// on the key's point.
    #[test]
    fn the_strings_of_a_unison_are_struck_apart() {
        let off = UnisonLaw::GRAND;
        assert!((21..=108u8).all(|n| off.strike_offsets(n) == [0.0; 3]));
        let on = UnisonLaw { strike_spread: 4e-4, ..off };
        for n in 21..=108u8 {
            let o = on.strike_offsets(n);
            let k = on.strings(n);
            assert!(o[k..].iter().all(|&x| x == 0.0));
            if k == 1 {
                assert_eq!(o, [0.0; 3]);
                continue;
            }
            let mean = o[..k].iter().sum::<f64>() / k as f64;
            let rms = (o[..k].iter().map(|x| x * x).sum::<f64>() / k as f64).sqrt();
            assert!(mean.abs() < 1e-15 && (rms - 4e-4).abs() < 1e-12, "{n}: {o:?}");
            assert_eq!(o, on.strike_offsets(n));
        }
        assert_ne!(on.strike_offsets(60), on.strike_offsets(61));
    }

    #[test]
    fn the_strings_of_a_unison_have_their_own_inharmonicity() {
        let off = UnisonLaw::GRAND;
        assert!((21..=108u8).all(|n| off.b_factors(n) == [1.0; 3]));
        let on = UnisonLaw { b_spread: 0.02, ..off };
        for n in 21..=108u8 {
            let b = on.b_factors(n);
            let k = on.strings(n);
            if k == 1 {
                assert_eq!(b, [1.0; 3]);
                continue;
            }
            let mean = b[..k].iter().sum::<f64>() / k as f64;
            let rms = (b[..k].iter().map(|x| (x - 1.0).powi(2)).sum::<f64>() / k as f64).sqrt();
            assert!((mean - 1.0).abs() < 1e-12 && (rms - 0.02).abs() < 1e-12, "{n}: {b:?}");
            assert_eq!(b, on.b_factors(n));
        }
        assert_ne!(on.b_factors(72), on.b_factors(73));
    }

    #[test]
    fn the_sideways_slope_stays_between_its_limits() {
        let law = PolarizationLaw { h_coupling: 0.03, cross: 0.0, slope: 1.0, slope_from: 261.63, slope_to: 523.26, ..PolarizationLaw::OFF };
        let v = crate::complex::C64::new(1.0, 0.0);
        let h = |f| law.sideways(v, v, f).0.re;
        assert!((h(100.0) - 0.03).abs() < 1e-12);
        assert!((h(392.445) - 0.045).abs() < 1e-12);
        assert!((h(2000.0) - 0.06).abs() < 1e-12);
    }

    /// The low keys' spread: off, every key keeps its width to the bit;
    /// on, it holds up to its last key, meets `width_mid` at C4 and leaves
    /// the keys from C4 up alone.
    #[test]
    fn the_bass_unisons_have_their_own_width() {
        let off = UnisonLaw::GRAND;
        let on = UnisonLaw { width_bass: 0.3, width_bass_until: 47, ..off };
        assert_eq!(off.width_bass, 0.0);
        for note in 21..=108u8 {
            assert_eq!(off.width(note), if note <= 60 { off.width_mid } else { off.width(note) });
            if note >= 60 {
                assert_eq!(on.width(note).to_bits(), off.width(note).to_bits(), "key {note}");
            }
        }
        for note in 21..=47u8 {
            assert_eq!(on.width(note), 0.3);
        }
        assert!((on.width(53) - 0.3 - 0.7 * 6.0 / 13.0).abs() < 1e-12);
        assert!(on.width(59) < off.width_mid && on.width(59) > on.width(58));
    }

    use super::*;

    /// A key the technician has not touched is on the laws, bit for bit;
    /// each table moves its own quantity on its own key only.
    #[test]
    fn the_technician_moves_one_key_from_its_law() {
        let law = PianoModel::default();
        let mut m = law;
        assert_eq!(m.technician, Technician::NONE);
        m.technician.voicing.set(69, 0.2);
        m.technician.unison.set(69, -0.5);
        m.technician.strike.set(69, 1.5);
        m.technician.blow.set(69, 0.1);
        for note in [21u8, 68, 70, 108] {
            assert_eq!(format!("{:?}", m.note(note)), format!("{:?}", law.note(note)), "key {note} keeps the law");
        }
        let (a, b) = (m.note(69), law.note(69));
        assert!((a.hammer.q0 / b.hammer.q0 - 1.2).abs() < 1e-6);
        assert!(((a.strike_pos - b.strike_pos) * a.length - 1.5e-3).abs() < 1e-9);
        for (x, y) in a.detune.iter().zip(&b.detune) {
            assert!((x - 0.5 * y).abs() < 1e-9);
        }
        assert_eq!((a.hammer.core_q, a.f0, a.length), (b.hammer.core_q, b.f0, b.length));
        assert!((m.technician.speed(69) - 1.1).abs() < 1e-6 && m.technician.speed(70) == 1.0);
        // Never a felt, a strike point or a speed below what can be played.
        m.technician.voicing.set(69, -3.0);
        m.technician.unison.set(69, -3.0);
        let closest = m.note(69).detune;
        assert!(m.note(69).hammer.q0 > 0.0 && closest[2] - closest[0] > 0.0 && closest[2] - closest[0] < b.detune[2] - b.detune[0]);
        // A hammer moved past the agraffe stops where its felt meets the
        // string's end, on the string nearest it.
        m.technician.strike.set(69, -1000.0);
        let near = m.note(69);
        assert!((near.strike_pos * near.length - 0.5 * near.contact_width).abs() < 1e-12);
        assert_eq!(near.strike_hung, b.strike_pos, "the fixed hardware stays where the hammers hang");
        let mut apart = m;
        apart.unison.strike_spread = 4e-4;
        let n = apart.note(69);
        let nearest = (0..n.strings).map(|s| n.strike_pos + n.strike_offset[s]).fold(f64::INFINITY, f64::min);
        assert!(n.strike_offset[..n.strings].iter().any(|&o| o < 0.0));
        assert!((nearest * n.length - 0.5 * n.contact_width).abs() < 1e-12, "the felt clears the capo on every string");
        // Even where a widened felt leaves the law itself no room.
        let mut wide = PianoModel { contact_width_scale: 2.0, ..law };
        wide.technician.strike.set(108, -1.0);
        let top = wide.note(108);
        assert!(top.strike_pos * top.length >= 0.5 * top.contact_width - 1e-12);
        // One speed for the render and for the diagnostics.
        m.technician.blow.set(69, 0.15);
        assert!((m.hammer_speed(69, 80) / law.hammer_speed(69, 80) - 1.15).abs() < 1e-6);
        assert_eq!(m.hammer_speed(70, 80), law.velocity.hammer_speed(80));
    }

    /// Pins that give hold the bridge's top less than the steel alone, most
    /// where the strings are short and stiff; rigid pins change nothing.
    #[test]
    fn the_bridge_pins_give_before_the_steel() {
        let m = PianoModel::default();
        let rigid = crate::fem::BoardStructure::STEINWAY_D;
        let pins = crate::fem::BoardStructure { grip_pin_stiffness: 1.0e6, ..rigid };
        let (a, b) = (m.string_grip(&rigid), m.string_grip(&pins));
        for (i, (&steel, &held)) in a.0.iter().zip(&b.0).enumerate() {
            let strings = m.note(21 + i as u8).strings as f32;
            assert!(held < steel && held < strings * 1.0e6, "key {i}: {held} against {steel}");
        }
        let share = |i: usize| b.0[i] / a.0[i];
        assert!(share(87) < share(0), "the top loses more of its grip than the bass");
    }

    #[test]
    fn the_dampers_rest_a_fixed_distance_behind_the_strike() {
        let m = PianoModel::default();
        let place = |n: u8| {
            let p = m.note(n);
            m.damper.place(p.strike_pos, p.length)
        };
        // Further along the shorter strings, never past the middle.
        assert!((21..86).all(|n| place(n + 1) >= place(n) - 1e-9 || m.note(n + 1).length > m.note(n).length));
        assert!(place(86) <= 0.45 && place(21) > m.note(21).strike_pos);
        // 0: the share of the length everywhere.
        let old = DamperLaw { behind_strike: 0.0, ..m.damper };
        assert_eq!(old.place(0.12, 0.2), old.position);
        // Off, every key on the line; on, the keys set forward rest that
        // much nearer the strike and the others where they were.
        assert!((21..=108).all(|n| m.damper.place_of(n, 0.12, 1.0) == m.damper.place(0.12, 1.0)));
        let set = DamperLaw { dodge: true, ..m.damper };
        assert!((set.place(0.12, 1.0) - set.place_of(40, 0.12, 1.0) - set.dodge_by).abs() < 1e-12);
        assert_eq!(set.place_of(38, 0.12, 1.0), set.place(0.12, 1.0));
        assert_eq!(set.place_of(43, 0.12, 1.0), set.place(0.12, 1.0));
        // Longer pads in the bass: their front edges in one line, the
        // highest damper's as it was.
        let long = DamperLaw { width_bass: 0.1, ..m.damper };
        assert_eq!(long.pad(long.highest_note), long.width);
        assert!((long.pad(21) - 0.1).abs() < 1e-12 && long.pad(60) < long.pad(40));
        let front = |n: u8| (long.place_of(n, 0.12, 2.0) - 0.12) * 2.0 - long.pad(n) / 2.0;
        assert!((front(21) - front(60)).abs() < 1e-12 && (front(21) - (long.behind_strike - long.width / 2.0)).abs() < 1e-12);
        assert!((21..=108).all(|n| m.damper.pad(n) == m.damper.width));
    }

    /// With the slope at 1 the felt stops every key at nearly the same
    /// rate; without it the rate grows as the key's frequency.
    #[test]
    fn a_sloped_felt_stops_every_key_at_the_same_rate() {
        let m = PianoModel::default();
        let rate = |law: &DamperLaw, n: u8| {
            let p = m.note(n);
            law.rate(1.0, p.tension, p.mu, p.length)
        };
        let flat = m.damper;
        assert_eq!(flat.strength_slope, 0.0);
        assert!(rate(&flat, 72) > 6.0 * rate(&flat, 36));
        let sloped = DamperLaw { strength_slope: 1.0, ..flat };
        let ratio = rate(&sloped, 72) / rate(&sloped, 36);
        assert!((0.5..2.0).contains(&ratio), "{ratio}");
        // A1 keeps its strength.
        let a1 = rate(&sloped, 33) / rate(&flat, 33);
        assert!((a1 - 1.0).abs() < 0.05, "{a1}");
    }

    #[test]
    fn a_wedge_stops_every_partial_at_one_rate() {
        let m = PianoModel::default();
        assert!(!m.damper.wedges);
        assert_eq!(m.damper.wedge(21), 0.0);
        let law = DamperLaw { wedges: true, wedge_until: 33, ..m.damper };
        assert_eq!((law.wedge(21), law.wedge(33), law.wedge(39), law.wedge(45), law.wedge(60)), (1.0, 1.0, 0.5, 0.0, 0.0));
        let p = m.note(21);
        let at = law.place(p.strike_pos, p.length);
        let spread = |w: f64| {
            let s: Vec<f64> = (1..=8).map(|k| law.shape_under(k, at, p.length, w)).collect();
            s.iter().cloned().fold(0.0, f64::max) / s.iter().cloned().fold(f64::MAX, f64::min)
        };
        assert!(spread(0.0) > 4.0);
        assert!((spread(1.0) - 1.0).abs() < 1e-12);
        // Without a wedge, the flat felt's law to the bit.
        assert_eq!(law.shape_under(3, at, p.length, 0.0), m.damper.shape(3, at, p.length));
        assert_eq!(law.rate_under(0.7, p.tension, p.mu, p.length, 0.0), m.damper.rate(0.7, p.tension, p.mu, p.length));
        // The wedge's own strength, with the flat felt's slope.
        let ratio = law.rate_under(1.0, p.tension, p.mu, p.length, 1.0) / law.rate_under(1.0, p.tension, p.mu, p.length, 0.0);
        assert!(ratio < 0.5 && ratio > 0.2, "{ratio}");
    }

    fn temperament(kind: i32, key: i32) -> [f64; 12] {
        TemperamentLaw { kind, key, ..TemperamentLaw::EQUAL }.class_cents()
    }

    /// The published tables (cents from equal temperament, C = 0, C … B).
    #[test]
    fn temperaments_match_their_tables() {
        let tables: [(i32, [f64; 12]); 4] = [
            (1, [0.0, -9.8, -7.8, -5.9, -9.8, -2.0, -11.7, -3.9, -7.8, -11.7, -3.9, -7.8]),
            (2, [0.0, -9.8, -6.8, -5.9, -13.7, -2.0, -9.8, -3.4, -7.8, -10.3, -3.9, -11.7]),
            (3, [0.0, -5.9, -3.9, -2.0, -7.8, 2.0, -7.8, -2.0, -3.9, -5.9, 0.0, -9.8]),
            (5, [0.0, -24.0, -6.8, 10.3, -13.7, 3.4, -20.5, -3.4, -27.4, -10.3, 6.8, -17.1]),
        ];
        for (kind, want) in tables {
            let c = temperament(kind, 0);
            for (pc, w) in want.iter().enumerate() {
                assert!((c[pc] - c[0] - w).abs() < 0.06, "{}: class {pc}: {:.2} vs {w}", TemperamentLaw::NAMES[kind as usize], c[pc] - c[0]);
            }
        }
    }

    /// A keeps its pitch; equal temperament and unknown kinds change nothing;
    /// a temperament laid on G is the one on C moved up a fifth.
    #[test]
    fn temperaments_keep_a_and_move_with_their_key() {
        for kind in -1..TemperamentLaw::NAMES.len() as i32 + 1 {
            for key in -3..15 {
                assert!(temperament(kind, key)[9].abs() < 1e-9);
            }
        }
        assert_eq!(temperament(0, 3), [0.0; 12]);
        assert_eq!(temperament(42, 0), [0.0; 12]);
        let (c, g) = (temperament(1, 0), temperament(1, 7));
        for pc in 0..12 {
            assert!(((g[(pc + 7) % 12] - g[7]) - (c[pc] - c[0])).abs() < 1e-9);
        }
        // The meantone's wolf G♯–E♭: 35.7 cents wider than a pure fifth.
        let m = temperament(5, 0);
        let wolf = 700.0 + m[3] - m[8];
        assert!((wolf - 1200.0 * 1.5f64.log2() - 35.7).abs() < 0.1, "{wolf}");
    }

    #[test]
    fn rigaud_b_values() {
        let a0 = inharmonicity_rigaud(21);
        assert!((a0 - 5.1e-4).abs() < 0.2e-4, "{a0}");
        let c8 = inharmonicity_rigaud(108);
        assert!((c8 - 2.6e-2).abs() < 0.2e-2, "{c8}");
    }

    #[test]
    fn salamander_laws_match_survey() {
        let b = InharmonicityLaw::SALAMANDER_C5;
        assert!((b.b(60) - 2.9e-4).abs() < 0.3e-4, "{}", b.b(60));
        assert!((StretchLaw::SALAMANDER_C5.cents(21) + 16.1).abs() < 0.2);
        let m = PianoModel::default().note(60);
        assert!(m.mu > 3e-3 && m.mu < 1e-2, "C4 linear mass {}", m.mu);
        let a0 = PianoModel::default().note(21);
        assert!(a0.mu > 0.05 && a0.mu < 0.3, "A0 linear mass {}", a0.mu);
    }

    #[test]
    fn gamma_known_values() {
        assert!((ln_gamma(0.5).exp() - std::f64::consts::PI.sqrt()).abs() < 1e-12);
        assert!((ln_gamma(5.0).exp() - 24.0).abs() < 1e-10);
    }

    #[test]
    fn stulov_contact_time_matches_paper() {
        // Stulov reports ≈1.7 ms for key 1 at 1 m/s.
        let t = hammer_stulov(21).contact_time_rigid(1.0);
        assert!((t - 1.7e-3).abs() < 0.1e-3, "{t}");
        // Contact shortens with speed and up the keyboard.
        assert!(hammer_stulov(60).contact_time_rigid(3.0) < t);
        assert!(hammer_stulov(60).contact_time_rigid(5.0) < hammer_stulov(60).contact_time_rigid(1.0));
    }
}
#[cfg(test)]
mod b2_top_tests {
    use super::LossLaw;

    #[test]
    fn b2_top_off_leaves_every_key_as_it_was() {
        let l = LossLaw::SALAMANDER_STRING;
        for note in 21..=108u8 {
            assert_eq!(l.b2_at(note), l.b2);
        }
    }

    #[test]
    fn b2_top_comes_in_over_the_octave_below() {
        let l = LossLaw { b2: 6.0e-8, b2_top: 2.0e-7, b2_top_from: 84, ..LossLaw::SALAMANDER_STRING };
        assert_eq!(l.b2_at(21), 6.0e-8);
        assert_eq!(l.b2_at(72), 6.0e-8);
        assert!((l.b2_at(78) - 1.3e-7).abs() < 1e-12);
        assert_eq!(l.b2_at(84), 2.0e-7);
        assert_eq!(l.b2_at(108), 2.0e-7);
        // the frequency term follows it
        let f = 2000.0;
        assert!((l.sigma(96, f) - l.sigma(60, f) - ((2.0e-7 - 6.0e-8) * f * f + (l.sigma(96, 0.0) - l.sigma(60, 0.0)))).abs() < 1e-9);
    }
}

#[cfg(test)]
mod coupling_plain_tests {
    use super::*;

    #[test]
    fn unset_keeps_the_coupling_on_every_key() {
        let nl = StringNonlinearity { coupling: 1.0, ..StringNonlinearity::DEFAULT };
        assert_eq!(nl.coupling_plain, 0.0);
        for note in 21..=108 {
            assert_eq!(nl.coupling_at(note, 41), 1.0);
        }
    }

    #[test]
    fn set_takes_the_plain_strings_only() {
        let nl = StringNonlinearity { coupling: 1.0, coupling_plain: 0.3, ..StringNonlinearity::DEFAULT };
        assert_eq!(nl.coupling_at(40, 41), 1.0);
        assert_eq!(nl.coupling_at(41, 41), 0.3);
        assert_eq!(nl.coupling_at(64, 41), 0.3);
    }
}

#[cfg(test)]
mod physical_loss_tests {
    use super::*;

    /// A plain steel string of diameter `d` (m) at C4's pitch and stiffness.
    fn steel(d: f64) -> StringGeometry {
        let mu = 7850.0 * std::f64::consts::PI * d * d / 4.0;
        StringGeometry { f0: 261.6, b: 3.4e-4, mu, d_outer: d, f_ref: 261.6 }
    }

    #[test]
    fn switch_off_leaves_sigma_as_it_was() {
        let model = PianoModel::default();
        let mut l = LossLaw { b2: 1.0e-7, b2_top: 3.9e-7, b2_top_from: 60, b2_high: 1.0e-7, b2_high_from: 96, b1_floor: 0.1, wound_until: 41, ..LossLaw::SALAMANDER_STRING };
        // The physical constants do nothing while it is off.
        l.delta_ve = 0.1;
        l.q_te = 1e-2;
        l.air_scale = 7.0;
        for note in (21..=108).step_by(5) {
            let g = StringGeometry::of(&model.note(note), model.nonlinear.young);
            for f in [30.0, 261.6, 1000.0, 3000.0, 6000.0, 12000.0] {
                assert_eq!(l.sigma_on(note, f, &g).to_bits(), l.sigma(note, f).to_bits());
            }
        }
    }

    #[test]
    fn air_term_is_a_few_db_per_second_and_grows_like_sqrt_f() {
        let l = LossLaw { physical: true, ..LossLaw::SALAMANDER_STRING };
        let s = steel(1.0e-3);
        let db = |sigma: f64| 20.0 * std::f64::consts::LOG10_E * sigma;
        let [air, _, _] = l.string_parts(4000.0, &s);
        assert!(db(air) > 1.0 && db(air) < 6.0, "air {} dB/s at 4 kHz", db(air));
        let [air16, _, _] = l.string_parts(16000.0, &s);
        let r = air16 / air;
        assert!(r > 1.7 && r < 2.0, "x4 in f: x{r} (sqrt f, minus the constant part)");
        // Thinner strings (same steel) lose more to the air.
        let [thin, _, _] = l.string_parts(4000.0, &steel(0.8e-3));
        assert!(thin > air);
    }

    #[test]
    fn viscoelastic_term_follows_valette_and_its_bending_share() {
        let l = LossLaw { physical: true, ..LossLaw::SALAMANDER_STRING };
        let s = steel(1.0e-3);
        let pi = std::f64::consts::PI;
        // Low partials: Q^-1 = delta_ve B n^2, Valette's 4 pi^2 mu E I delta f^2 / T^2.
        let f = 1000.0;
        let [_, ve, _] = l.string_parts(f, &s);
        let first_order = pi * f * l.delta_ve * s.b * (f / s.f0).powi(2);
        assert!((ve / first_order - 1.0).abs() < 0.02, "{ve} against {first_order}");
        // Roughly f^3 while the bending share is small, bounded by pi f delta.
        let [_, ve2, _] = l.string_parts(2.0 * f, &s);
        assert!(ve2 / ve > 7.0 && ve2 / ve < 8.0, "{}", ve2 / ve);
        let [_, far, _] = l.string_parts(1e6, &s);
        assert!(far < pi * 1e6 * l.delta_ve);
        // A 1 mm string at 4 kHz: tens of dB/s with the guitar string's angle.
        let [_, ve4, te4] = l.string_parts(4000.0, &s);
        let db = |sigma: f64| 20.0 * std::f64::consts::LOG10_E * sigma;
        assert!(db(ve4) > 10.0 && db(ve4) < 60.0, "{}", db(ve4));
        // The constant loss factor: pi f Q^-1, 22 dB/s at 4 kHz for 2.03e-4.
        assert!((db(te4) - 22.2).abs() < 0.5, "{}", db(te4));
        let [_, _, te8] = l.string_parts(8000.0, &s);
        assert!((te8 / te4 - 2.0).abs() < 1e-12);
    }

    #[test]
    fn switch_on_keeps_the_fundamental_and_drops_the_growth_of_b2() {
        let model = PianoModel::default();
        let l = LossLaw { physical: true, b2: 1.0e-7, b2_top: 3.9e-7, b2_top_from: 60, delta_ve: 0.0, q_te: 1.0e-4, ..LossLaw::SALAMANDER_STRING };
        for note in [30u8, 60, 84, 100] {
            let np = model.note(note);
            let g = StringGeometry::of(&np, model.nonlinear.young);
            // Partial 1 keeps today's rate.
            let today = l.sigma(note, np.f0);
            assert!((l.sigma_on(note, np.f0, &g) - today).abs() < 1e-12 * today.max(1.0));
            let mut last = today;
            for f in [500.0, 1000.0, 2000.0, 4000.0, 8000.0].into_iter().filter(|&f| f > np.f0) {
                let s = l.sigma_on(note, f, &g);
                assert!(s > last, "{note} at {f} Hz: {s}");
                last = s;
            }
        }
        // At C4, 6 kHz: some 20 dB/s with q_te 1e-4, where b2_top 3.9e-7 gave 120.
        let np = model.note(60);
        let g = StringGeometry::of(&np, model.nonlinear.young);
        let db = 20.0 * std::f64::consts::LOG10_E * l.sigma_on(60, 6000.0, &g);
        assert!(db > 12.0 && db < 30.0, "{db}");
    }

    #[test]
    fn geometry_finds_the_core_and_the_winding() {
        let model = PianoModel::default();
        let c4 = StringGeometry::of(&model.note(60), model.nonlinear.young);
        assert!(c4.d_outer > 0.7e-3 && c4.d_outer < 1.3e-3, "C4 {} mm", c4.d_outer * 1e3);
        let a0 = model.note(21);
        let g = StringGeometry::of(&a0, model.nonlinear.young);
        let d4 = 64.0 * a0.b * a0.tension * a0.length * a0.length / (std::f64::consts::PI.powi(3) * model.nonlinear.young);
        let core = d4.sqrt().sqrt();
        assert!(g.d_outer > 2.0 * core && g.d_outer < 9e-3, "A0 core {} mm, outer {} mm", core * 1e3, g.d_outer * 1e3);
        // The rear length: same wire, its own fundamental.
        let r = c4.with_length(model.note(60).length, 0.1);
        assert_eq!(r.d_outer, c4.d_outer);
        assert!(r.f0 > c4.f0 && r.f_ref == c4.f_ref);
    }
}

#[cfg(test)]
mod grip_rise_tests {
    use super::DamperLaw;

    #[test]
    fn off_gives_the_plain_values() {
        let d = DamperLaw { grip_rise: false, horizontal_high: 1.0, node_floor_high: 0.5, grip_corner: 650.0, ..DamperLaw::GRAND };
        for f in [100.0, 650.0, 5000.0] {
            for w in [0.0, 0.5, 1.0] {
                assert_eq!(d.horizontal_at(f, w), d.horizontal);
                assert_eq!(d.node_floor_at(f, w), d.node_floor);
            }
        }
    }

    #[test]
    fn on_rises_with_frequency_and_not_under_a_full_wedge() {
        let d = DamperLaw { grip_rise: true, horizontal_high: 1.0, node_floor_high: 0.5, grip_corner: 650.0, ..DamperLaw::GRAND };
        assert!(d.horizontal < d.horizontal_high && d.node_floor < d.node_floor_high, "test needs rising targets");
        let (mut h, mut n) = (d.horizontal, d.node_floor);
        for f in [200.0, 650.0, 1500.0, 5000.0] {
            let (h1, n1) = (d.horizontal_at(f, 0.0), d.node_floor_at(f, 0.0));
            assert!(h1 > h && n1 > n, "{f} Hz");
            (h, n) = (h1, n1);
        }
        // Half way at the corner, near the high values well above it.
        let half = d.horizontal + 0.5 * (d.horizontal_high - d.horizontal);
        assert!((d.horizontal_at(650.0, 0.0) - half).abs() < 1e-12);
        assert!((d.node_floor_at(20000.0, 0.0) - d.node_floor_high).abs() < 1e-3);
        // Under a full wedge every partial keeps the plain values.
        assert_eq!(d.horizontal_at(5000.0, 1.0), d.horizontal);
        assert_eq!(d.node_floor_at(5000.0, 1.0), d.node_floor);
        // Half a wedge, half the rise.
        let full = d.horizontal_at(5000.0, 0.0) - d.horizontal;
        assert!((d.horizontal_at(5000.0, 0.5) - d.horizontal - 0.5 * full).abs() < 1e-12);
    }
}
