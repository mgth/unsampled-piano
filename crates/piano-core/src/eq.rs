//! The recording chain's equaliser: six bands in series (a low shelf, four
//! peaking bells, a high shelf) on every output channel, the last thing the
//! engine does to its output (docs/eq.md).
//!
//! It is not a part of the piano: it stands for the desk after the
//! microphones. Its values are a matter of taste or fitted to a recording,
//! never measured on an instrument, and it is flat by default. A band at
//! exactly 0 dB is not computed at all once its ramp has run out, nor is the
//! stage when `enabled` is below 0.5: flat, the output is the same, bit for
//! bit, as without it.
//!
//! The responses are those of R. Bristow-Johnson's Audio EQ Cookbook
//! (peaking, low and high shelf with a Q), computed with the trapezoidal
//! state-variable filter (Zavalishin's topology-preserving transform, in
//! A. Simper's "Linear Trapezoidal Integrated SVF" form), f64 state and
//! coefficients. Static, it has the Cookbook's transfer functions exactly
//! ([`Eq::response_db`] computes them from the Cookbook's biquads, and the
//! tests check the filters against it).
//!
//! Why this structure: the equaliser is automated while it plays, and a
//! biquad whose coefficients are swapped under its state can blow up (a
//! +12 dB, Q 10 bell moved between 20 and 150 Hz every 1024 samples went
//! non-finite in 6.3 s). Here, with no input, the state (ic1eq, ic2eq) is
//! mapped at each sample by the Cayley transform (I − A)⁻¹(I + A) of
//! A = g·[[−k, −1], [1, 0]], whose symmetric part −g·k·diag(1, 0) is ≤ 0
//! for any g > 0, k ≥ 0: its Euclidean norm never grows, whatever g and k
//! do from one sample to the next. The tests check it with coefficients
//! drawn at random at every sample.
//!
//! A change does not jump: each band's coefficients (g, k, m0, m1, m2) move
//! linearly to their new values over [`RAMP_S`] (a new change mid-ramp
//! starts again from where the coefficients are). g and k stay positive
//! along the ramp, so the argument above holds during it. A band whose gain
//! goes to 0 dB (or the whole stage switched off) ramps to its flat
//! coefficients (m0 = 1, m1 = m2 = 0, the output exactly the input) and only
//! then is skipped; a band switched on starts from rest at its flat
//! coefficients and ramps to its gain. A band with a value that is not
//! finite counts as 0 dB, the gain is kept within ±60 dB, and a state that
//! ever becomes non-finite goes back to rest.

use crate::mics::MAX_MICS;

/// Bands of the equaliser, in the order the signal goes through them.
pub const BANDS: usize = 6;

/// The bands' names in the presets, in [`Eq::bands`] order.
pub const BAND_NAMES: [&str; BANDS] = ["low", "b1", "b2", "b3", "b4", "high"];

/// Time (s) a band's coefficients take to move to new values.
pub const RAMP_S: f64 = 0.020;

/// The highest centre or corner frequency, as a share of the sample rate.
const MAX_FREQ: f64 = 0.45;
/// The lowest frequency (Hz) and the range of Q the filters are computed
/// with.
const MIN_FREQ: f64 = 1.0;
const MIN_Q: f64 = 0.01;
const MAX_Q: f64 = 1000.0;
/// The gain (dB) the filters are computed with is kept within ±this: far
/// beyond any sensible setting, only so that a wild value cannot give
/// coefficients that are not finite.
const MAX_GAIN_DB: f64 = 60.0;

/// One band: its centre (bells) or corner (shelves) frequency, its gain at
/// the centre or on the shelf, and its Q (bandwidth of a bell, slope of a
/// shelf at its corner: 0.707 is the steepest without an overshoot).
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct Band {
    /// Hz.
    pub freq: f64,
    /// dB; exactly 0: the band is skipped.
    pub gain_db: f64,
    pub q: f64,
}

impl Band {
    /// The values the filters are computed with: None when one is not
    /// finite (the band then counts as 0 dB); else the frequency within
    /// 1 Hz–0.45 × the sample rate, the Q within 0.01–1000, the gain within
    /// ±60 dB.
    fn sanitized(&self, sample_rate: f64) -> Option<Band> {
        if !(self.freq.is_finite() && self.gain_db.is_finite() && self.q.is_finite()) {
            return None;
        }
        Some(Band {
            freq: self.freq.clamp(MIN_FREQ, (MAX_FREQ * sample_rate).max(MIN_FREQ)),
            gain_db: self.gain_db.clamp(-MAX_GAIN_DB, MAX_GAIN_DB),
            q: self.q.clamp(MIN_Q, MAX_Q),
        })
    }
}

/// The equaliser's settings: `enabled` (0 off, 1 on) and its six bands.
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize), serde(try_from = "EqSaved"))]
pub struct Eq {
    /// 0 off, 1 on (a number, like `limiter`, so that it is live).
    pub enabled: f64,
    /// Low shelf.
    pub low: Band,
    /// Peaking bells.
    pub b1: Band,
    pub b2: Band,
    pub b3: Band,
    pub b4: Band,
    /// High shelf.
    pub high: Band,
}

/// The shape of a band.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
    LowShelf,
    Peak,
    HighShelf,
}

/// The shape of each band, in [`Eq::bands`] order.
pub const SHAPES: [Shape; BANDS] = [Shape::LowShelf, Shape::Peak, Shape::Peak, Shape::Peak, Shape::Peak, Shape::HighShelf];

impl Eq {
    /// Flat: every gain 0 dB, the bands spread over the range.
    pub const FLAT: Self = Self {
        enabled: 1.0,
        low: Band { freq: 100.0, gain_db: 0.0, q: 0.707 },
        b1: Band { freq: 250.0, gain_db: 0.0, q: 1.0 },
        b2: Band { freq: 800.0, gain_db: 0.0, q: 1.0 },
        b3: Band { freq: 2500.0, gain_db: 0.0, q: 1.0 },
        b4: Band { freq: 6000.0, gain_db: 0.0, q: 1.0 },
        high: Band { freq: 10_000.0, gain_db: 0.0, q: 0.707 },
    };

    /// The bands in the order the signal goes through them ([`SHAPES`]).
    pub fn bands(&self) -> [Band; BANDS] {
        [self.low, self.b1, self.b2, self.b3, self.b4, self.high]
    }

    pub fn is_on(&self) -> bool {
        self.enabled >= 0.5
    }

    /// An error naming the first value that is not finite (`eq.b2.gain_db`).
    pub fn check_finite(&self) -> Result<(), String> {
        if !self.enabled.is_finite() {
            return Err(format!("eq.enabled is not a finite number ({})", self.enabled));
        }
        for (name, b) in BAND_NAMES.iter().zip(self.bands()) {
            for (field, v) in [("freq", b.freq), ("gain_db", b.gain_db), ("q", b.q)] {
                if !v.is_finite() {
                    return Err(format!("eq.{name}.{field} is not a finite number ({v})"));
                }
            }
        }
        Ok(())
    }

    /// Gain (dB) of the whole chain at `freq` (Hz), at `sample_rate`, once
    /// the ramps have run out: 0 when it is off; the bands at 0 dB, or with
    /// a value that is not finite, count for nothing, as in the engine.
    pub fn response_db(&self, freq: f64, sample_rate: f64) -> f64 {
        if !self.is_on() {
            return 0.0;
        }
        self.bands()
            .iter()
            .zip(SHAPES)
            .filter_map(|(b, s)| b.sanitized(sample_rate).filter(|b| b.gain_db != 0.0).map(|b| (b, s)))
            .map(|(b, s)| Coefs::new(s, &b, sample_rate).response_db(freq, sample_rate))
            .sum()
    }
}

impl Default for Eq {
    fn default() -> Self {
        Self::FLAT
    }
}

/// A saved equaliser, where a band or one of its values may be missing:
/// each takes its own band's default (a band's defaults differ by band).
#[cfg(feature = "serde")]
#[derive(serde::Deserialize, Default)]
#[serde(default)]
struct EqSaved {
    enabled: Option<f64>,
    low: BandSaved,
    b1: BandSaved,
    b2: BandSaved,
    b3: BandSaved,
    b4: BandSaved,
    high: BandSaved,
}

#[cfg(feature = "serde")]
#[derive(serde::Deserialize, Default)]
#[serde(default)]
struct BandSaved {
    freq: Option<f64>,
    gain_db: Option<f64>,
    q: Option<f64>,
}

#[cfg(feature = "serde")]
impl BandSaved {
    fn or(self, d: Band) -> Band {
        Band { freq: self.freq.unwrap_or(d.freq), gain_db: self.gain_db.unwrap_or(d.gain_db), q: self.q.unwrap_or(d.q) }
    }
}

/// A saved value that is not finite is an error naming it.
#[cfg(feature = "serde")]
impl TryFrom<EqSaved> for Eq {
    type Error = String;

    fn try_from(s: EqSaved) -> Result<Self, String> {
        let d = Eq::FLAT;
        let eq = Eq {
            enabled: s.enabled.unwrap_or(d.enabled),
            low: s.low.or(d.low),
            b1: s.b1.or(d.b1),
            b2: s.b2.or(d.b2),
            b3: s.b3.or(d.b3),
            b4: s.b4.or(d.b4),
            high: s.high.or(d.high),
        };
        eq.check_finite()?;
        Ok(eq)
    }
}

/// A Cookbook biquad's coefficients, normalised by a0: the reference for
/// [`Eq::response_db`] (the filters themselves are [`Svf`]s).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Coefs {
    b0: f64,
    b1: f64,
    b2: f64,
    a1: f64,
    a2: f64,
}

impl Coefs {
    /// The Cookbook's peaking EQ, low shelf and high shelf, the frequency
    /// kept under 0.45 × the sample rate.
    fn new(shape: Shape, band: &Band, sample_rate: f64) -> Self {
        let f = band.freq.clamp(MIN_FREQ, MAX_FREQ * sample_rate);
        let a = 10f64.powf(band.gain_db / 40.0);
        let w0 = std::f64::consts::TAU * f / sample_rate;
        let (sin, cos) = w0.sin_cos();
        let alpha = sin / (2.0 * band.q.max(MIN_Q));
        let (b0, b1, b2, a0, a1, a2) = match shape {
            Shape::Peak => (1.0 + alpha * a, -2.0 * cos, 1.0 - alpha * a, 1.0 + alpha / a, -2.0 * cos, 1.0 - alpha / a),
            Shape::LowShelf => {
                let s = 2.0 * a.sqrt() * alpha;
                (
                    a * ((a + 1.0) - (a - 1.0) * cos + s),
                    2.0 * a * ((a - 1.0) - (a + 1.0) * cos),
                    a * ((a + 1.0) - (a - 1.0) * cos - s),
                    (a + 1.0) + (a - 1.0) * cos + s,
                    -2.0 * ((a - 1.0) + (a + 1.0) * cos),
                    (a + 1.0) + (a - 1.0) * cos - s,
                )
            }
            Shape::HighShelf => {
                let s = 2.0 * a.sqrt() * alpha;
                (
                    a * ((a + 1.0) + (a - 1.0) * cos + s),
                    -2.0 * a * ((a - 1.0) + (a + 1.0) * cos),
                    a * ((a + 1.0) + (a - 1.0) * cos - s),
                    (a + 1.0) - (a - 1.0) * cos + s,
                    2.0 * ((a - 1.0) - (a + 1.0) * cos),
                    (a + 1.0) - (a - 1.0) * cos - s,
                )
            }
        };
        Self { b0: b0 / a0, b1: b1 / a0, b2: b2 / a0, a1: a1 / a0, a2: a2 / a0 }
    }

    /// |H(e^{jω})| in dB at `freq`.
    fn response_db(&self, freq: f64, sample_rate: f64) -> f64 {
        let w = std::f64::consts::TAU * freq / sample_rate;
        let (s1, c1) = w.sin_cos();
        let (s2, c2) = (2.0 * w).sin_cos();
        // e^{-jω}: (cos ω, −sin ω).
        let (nr, ni) = (self.b0 + self.b1 * c1 + self.b2 * c2, -(self.b1 * s1 + self.b2 * s2));
        let (dr, di) = (1.0 + self.a1 * c1 + self.a2 * c2, -(self.a1 * s1 + self.a2 * s2));
        10.0 * ((nr * nr + ni * ni) / (dr * dr + di * di)).log10()
    }
}

/// A trapezoidal SVF's coefficients (Simper): the integrators' gain g, the
/// damping k, and the mix of the input (m0), band-pass (m1) and low-pass
/// (m2) outputs. The ones that move along a ramp.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Svf {
    g: f64,
    k: f64,
    m0: f64,
    m1: f64,
    m2: f64,
}

impl Svf {
    /// The Cookbook's peaking EQ, low shelf and high shelf as SVFs, for a
    /// band already [`Band::sanitized`]: A = 10^(gain/40), g = tan(π f/fs)
    /// (÷ √A for the low shelf, × √A for the high one). At 0 dB (A = 1),
    /// m0 = 1 and m1 = m2 = 0 exactly: the output is the input.
    fn new(shape: Shape, band: &Band, sample_rate: f64) -> Self {
        let a = 10f64.powf(band.gain_db / 40.0);
        let t = (std::f64::consts::PI * band.freq / sample_rate).tan();
        match shape {
            Shape::Peak => {
                let k = 1.0 / (band.q * a);
                Self { g: t, k, m0: 1.0, m1: k * (a * a - 1.0), m2: 0.0 }
            }
            Shape::LowShelf => {
                let k = 1.0 / band.q;
                Self { g: t / a.sqrt(), k, m0: 1.0, m1: k * (a - 1.0), m2: a * a - 1.0 }
            }
            Shape::HighShelf => {
                let k = 1.0 / band.q;
                Self { g: t * a.sqrt(), k, m0: a * a, m1: k * (1.0 - a) * a, m2: 1.0 - a * a }
            }
        }
    }

    /// The same g and k with the output the input.
    fn flat(self) -> Self {
        Self { m0: 1.0, m1: 0.0, m2: 0.0, ..self }
    }

    /// `self` moved a share `t` of the way to `to`.
    fn lerp(&self, to: &Self, t: f64) -> Self {
        let l = |a: f64, b: f64| a + (b - a) * t;
        Self { g: l(self.g, to.g), k: l(self.k, to.k), m0: l(self.m0, to.m0), m1: l(self.m1, to.m1), m2: l(self.m2, to.m2) }
    }

    fn tick(&self) -> Tick {
        let a1 = 1.0 / (1.0 + self.g * (self.g + self.k));
        let a2 = self.g * a1;
        Tick { a1, a2, a3: self.g * a2, m0: self.m0, m1: self.m1, m2: self.m2 }
    }
}

/// What one sample of an SVF needs.
#[derive(Clone, Copy, Debug, Default)]
struct Tick {
    a1: f64,
    a2: f64,
    a3: f64,
    m0: f64,
    m1: f64,
    m2: f64,
}

impl Tick {
    /// One sample: `s` is (ic1eq, ic2eq).
    #[inline]
    fn run(&self, s: &mut [f64; 2], v0: f64) -> f64 {
        let [ic1, ic2] = *s;
        let v3 = v0 - ic2;
        let v1 = self.a1 * ic1 + self.a2 * v3;
        let v2 = ic2 + self.a2 * ic1 + self.a3 * v3;
        *s = [2.0 * v1 - ic1, 2.0 * v2 - ic2];
        self.m0 * v0 + self.m1 * v1 + self.m2 * v2
    }
}

/// One band as it runs: what its target was computed for, whether it is
/// computed at all, and its coefficients and their ramp.
#[derive(Clone, Copy, Debug, Default)]
struct Run {
    /// The (sanitized) band the target was computed for; None: flat.
    want: Option<Band>,
    /// Computed (false: skipped, the samples untouched).
    active: bool,
    /// The coefficients now, where the ramp started, where it goes.
    cur: Svf,
    from: Svf,
    target: Svf,
    /// Samples left in the ramp (0: none).
    left: usize,
    /// `cur`'s, when no ramp runs.
    tick: Tick,
}

/// The equaliser running on the engine's output channels: each band's
/// coefficients and their ramps, and a state per channel and band. No
/// allocation.
pub struct EqStage {
    sample_rate: f64,
    /// A ramp's length in samples.
    ramp: usize,
    runs: [Run; BANDS],
    /// (ic1eq, ic2eq) per channel and band.
    state: [[[f64; 2]; BANDS]; MAX_MICS],
}

impl EqStage {
    pub fn new(sample_rate: f64) -> Self {
        Self {
            sample_rate,
            ramp: ((RAMP_S * sample_rate).round() as usize).max(1),
            runs: [Run::default(); BANDS],
            state: [[[0.0; 2]; BANDS]; MAX_MICS],
        }
    }

    /// A stage already at `eq`, with no ramp (an engine built with an
    /// equaliser in its preset has it from its first sample), at rest.
    pub fn settled(sample_rate: f64, eq: &Eq) -> Self {
        let mut stage = Self::new(sample_rate);
        stage.update(eq);
        for run in &mut stage.runs {
            if run.left > 0 {
                run.left = 0;
                run.cur = run.target;
                run.tick = run.cur.tick();
                run.active = run.want.is_some();
            }
        }
        stage
    }

    /// Follows `eq`: a band whose values changed gets new targets (the
    /// only place tan and pow are computed) and a ramp from where its
    /// coefficients are; a band switched on starts from rest at its flat
    /// coefficients.
    fn update(&mut self, eq: &Eq) {
        let on = eq.is_on();
        let sr = self.sample_rate;
        for (k, (band, shape)) in eq.bands().iter().zip(SHAPES).enumerate() {
            let want = band.sanitized(sr).filter(|b| on && b.gain_db != 0.0);
            let run = &mut self.runs[k];
            if want == run.want {
                continue;
            }
            run.want = want;
            let target = match want {
                Some(b) => {
                    if !run.active {
                        run.active = true;
                        run.cur = Svf::new(shape, &Band { gain_db: 0.0, ..b }, sr);
                        for ch in &mut self.state {
                            ch[k] = [0.0; 2];
                        }
                    }
                    Svf::new(shape, &b, sr)
                }
                None if !run.active => continue,
                // To its flat coefficients at its frequency and Q, or where
                // it is when one of them is not finite.
                None => match (Band { gain_db: 0.0, ..*band }).sanitized(sr) {
                    Some(b) => Svf::new(shape, &b, sr),
                    None => run.cur.flat(),
                },
            };
            run.from = run.cur;
            run.target = target;
            run.left = self.ramp;
        }
    }

    /// Filters samples `from..to` of each channel of `out` (at most
    /// [`MAX_MICS`]) in place, with `eq` in force from `from` on (a ramp to
    /// its values starts there). Off or flat, once the ramps have run out,
    /// the samples are left untouched.
    pub fn process(&mut self, eq: &Eq, out: &mut [&mut [f32]], from: usize, to: usize) {
        self.update(eq);
        if from >= to || self.runs.iter().all(|r| !r.active) {
            return;
        }
        let n = out.len().min(MAX_MICS);
        let out = &mut out[..n];
        let ramp = self.ramp;
        for (k, run) in self.runs.iter_mut().enumerate() {
            if !run.active {
                continue;
            }
            let mut i = from;
            if run.left > 0 {
                // Along the ramp: the coefficients of each sample, shared
                // by the channels.
                let end = (from + run.left).min(to);
                for j in from..end {
                    run.left -= 1;
                    run.cur = if run.left == 0 { run.target } else { run.from.lerp(&run.target, (ramp - run.left) as f64 / ramp as f64) };
                    let t = run.cur.tick();
                    for (ch, st) in out.iter_mut().zip(self.state.iter_mut()) {
                        let s = &mut ch[j];
                        *s = t.run(&mut st[k], *s as f64) as f32;
                    }
                }
                i = end;
                if run.left == 0 {
                    run.tick = run.cur.tick();
                    if run.want.is_none() {
                        // Flat: skipped from here on.
                        run.active = false;
                    }
                }
            }
            if run.active && i < to {
                let t = run.tick;
                for (ch, st) in out.iter_mut().zip(self.state.iter_mut()) {
                    let mut z = st[k];
                    for s in &mut ch[i..to] {
                        *s = t.run(&mut z, *s as f64) as f32;
                    }
                    st[k] = z;
                }
            }
            // A state gone non-finite (a non-finite input): back to rest.
            for st in self.state.iter_mut().take(n) {
                if !(st[k][0].is_finite() && st[k][1].is_finite()) {
                    st[k] = [0.0; 2];
                }
            }
        }
    }

    /// Back to rest.
    pub fn reset(&mut self) {
        self.state = [[[0.0; 2]; BANDS]; MAX_MICS];
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SR: f64 = 48_000.0;

    /// A small deterministic generator (xorshift64*), uniform in [0, 1).
    struct Rng(u64);

    impl Rng {
        fn next(&mut self) -> f64 {
            self.0 ^= self.0 >> 12;
            self.0 ^= self.0 << 25;
            self.0 ^= self.0 >> 27;
            (self.0.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 11) as f64 / (1u64 << 53) as f64
        }

        fn range(&mut self, lo: f64, hi: f64) -> f64 {
            lo + (hi - lo) * self.next()
        }

        /// A band within the interface's ranges (20 Hz–20 kHz and Q
        /// 0.2–10, both log-uniform; ±18 dB).
        fn band(&mut self) -> Band {
            Band { freq: 20.0 * 1000f64.powf(self.next()), gain_db: self.range(-18.0, 18.0), q: 0.2 * 50f64.powf(self.next()) }
        }
    }

    fn sine(freq: f64, n: usize) -> Vec<f32> {
        (0..n).map(|i| (std::f64::consts::TAU * freq * i as f64 / SR).sin() as f32 * 0.5).collect()
    }

    fn rms(x: &[f32]) -> f64 {
        (x.iter().map(|&v| (v as f64).powi(2)).sum::<f64>() / x.len() as f64).sqrt()
    }

    /// Runs `x` through `stage` with `eq`, in blocks of 64 as the engine does.
    fn run(stage: &mut EqStage, eq: &Eq, x: &mut [f32]) {
        let n = x.len();
        for k in (0..n).step_by(64) {
            stage.process(eq, &mut [&mut x[..]], k, (k + 64).min(n));
        }
    }

    /// Gain (dB) the stage gives a sine at `freq`, measured after it
    /// settles, run in blocks of 64 as the engine does.
    fn measured_db(eq: &Eq, freq: f64) -> f64 {
        let n = 48_000;
        let input = sine(freq, n);
        let mut out = input.clone();
        run(&mut EqStage::new(SR), eq, &mut out);
        // Whole periods of the second half.
        let tail = n / 2;
        let period = SR / freq;
        let len = ((tail as f64 / period).floor() * period).round() as usize;
        20.0 * (rms(&out[n - len..]) / rms(&input[n - len..])).log10()
    }

    fn bits(a: &[f32], b: &[f32]) -> bool {
        a.len() == b.len() && a.iter().zip(b).all(|(x, y)| x.to_bits() == y.to_bits())
    }

    #[test]
    fn flat_or_off_leaves_the_samples_bit_identical() {
        let input = sine(440.0, 4096);
        for eq in [Eq::FLAT, Eq { enabled: 0.0, b2: Band { gain_db: 6.0, ..Eq::FLAT.b2 }, ..Eq::FLAT }] {
            let mut stage = EqStage::new(SR);
            let mut out = input.clone();
            let mut chans: [&mut [f32]; 1] = [&mut out[..]];
            stage.process(&eq, &mut chans, 0, 4096);
            assert!(bits(&out, &input), "{eq:?}");
            assert_eq!(eq.response_db(1000.0, SR), 0.0);
        }
    }

    /// A band brought back to 0 dB, or the stage switched off, ramps to
    /// flat and is then skipped: from the ramp's end the samples are the
    /// input's, bit for bit.
    #[test]
    fn back_to_flat_or_off_is_bit_identical_once_the_ramp_has_run_out() {
        let ramp = (RAMP_S * SR) as usize;
        let boosted = Eq { b2: Band { freq: 1000.0, gain_db: 9.0, q: 2.0 }, high: Band { gain_db: -4.0, ..Eq::FLAT.high }, ..Eq::FLAT };
        for back in [Eq::FLAT, Eq { enabled: 0.0, ..boosted }] {
            let n = 8192;
            let input = sine(997.0, n);
            let mut out = input.clone();
            let mut stage = EqStage::new(SR);
            stage.process(&boosted, &mut [&mut out[..]], 0, 2048);
            // Changed in the middle of a block of 64.
            stage.process(&back, &mut [&mut out[..]], 2048, 2100);
            for k in (2100..n).step_by(64) {
                stage.process(&back, &mut [&mut out[..]], k, (k + 64).min(n));
            }
            assert!(!bits(&out[2048..2048 + ramp], &input[2048..2048 + ramp]), "the ramp changed nothing");
            assert!(bits(&out[2048 + ramp..], &input[2048 + ramp..]), "{back:?}");
            assert!(stage.runs.iter().all(|r| !r.active));
        }
    }

    /// At 0 dB every shape gives m0 = 1 and m1 = m2 = 0 exactly: the
    /// output is the input, whatever the state.
    #[test]
    fn the_flat_coefficients_give_the_input_exactly() {
        let mut rng = Rng(7);
        for _ in 0..1000 {
            let b = Band { gain_db: 0.0, ..rng.band() }.sanitized(SR).unwrap();
            for shape in SHAPES {
                let c = Svf::new(shape, &b, SR);
                assert_eq!((c.m0, c.m1, c.m2), (1.0, 0.0, 0.0), "{shape:?} {b:?}");
                assert!(c.g > 0.0 && c.k > 0.0);
            }
        }
    }

    #[test]
    fn a_bell_raises_its_centre_only() {
        let eq = Eq { b2: Band { freq: 1000.0, gain_db: 6.0, q: 1.0 }, ..Eq::FLAT };
        let at = measured_db(&eq, 1000.0);
        assert!((at - 6.0).abs() < 0.1, "1 kHz: {at:.3} dB");
        for f in [100.0, 10_000.0] {
            let g = measured_db(&eq, f);
            assert!(g.abs() < 0.3, "{f} Hz: {g:.3} dB");
        }
    }

    #[test]
    fn shelves_reach_their_gain_beyond_their_corner() {
        let low = Eq { low: Band { freq: 200.0, gain_db: 6.0, q: 0.707 }, ..Eq::FLAT };
        let g = measured_db(&low, 30.0);
        assert!((g - 6.0).abs() < 0.2, "low shelf at 30 Hz: {g:.3}");
        assert!(measured_db(&low, 5000.0).abs() < 0.1);
        let high = Eq { high: Band { freq: 4000.0, gain_db: -6.0, q: 0.707 }, ..Eq::FLAT };
        let g = measured_db(&high, 16_000.0);
        assert!((g + 6.0).abs() < 0.3, "high shelf at 16 kHz: {g:.3}");
        assert!(measured_db(&high, 200.0).abs() < 0.1);
    }

    #[test]
    fn the_response_agrees_with_the_measured_gain() {
        let eq = Eq {
            low: Band { freq: 120.0, gain_db: 3.0, q: 0.707 },
            b1: Band { freq: 300.0, gain_db: -4.0, q: 2.0 },
            b3: Band { freq: 2500.0, gain_db: 5.0, q: 0.7 },
            high: Band { freq: 9000.0, gain_db: -3.0, q: 0.707 },
            ..Eq::FLAT
        };
        for f in [50.0, 300.0, 1000.0, 2500.0, 6000.0, 15_000.0] {
            let (r, m) = (eq.response_db(f, SR), measured_db(&eq, f));
            assert!((r - m).abs() < 0.05, "{f} Hz: response {r:.3}, measured {m:.3}");
        }
    }

    /// The SVFs have the Cookbook's responses: each shape, cut and boost,
    /// broad and narrow, measured on sines against the Cookbook biquad's
    /// |H| at several frequencies.
    #[test]
    fn the_svfs_have_the_cookbook_responses() {
        let mut worst = 0.0f64;
        for (slot, freq) in [(0, 150.0), (2, 1000.0), (5, 5000.0)] {
            for (gain_db, q) in [(12.0, 0.707), (-9.0, 0.5), (6.0, 4.0), (-15.0, 2.0)] {
                let band = Band { freq, gain_db, q };
                let mut eq = Eq::FLAT;
                match slot {
                    0 => eq.low = band,
                    2 => eq.b2 = band,
                    _ => eq.high = band,
                }
                for f in [40.0, 0.5 * freq, freq, 1.3 * freq, 3.0 * freq, 17_000.0] {
                    let (r, m) = (eq.response_db(f, SR), measured_db(&eq, f));
                    worst = worst.max((r - m).abs());
                    assert!((r - m).abs() < 0.05, "{:?} {band:?} at {f} Hz: Cookbook {r:.3}, SVF {m:.3}", SHAPES[slot]);
                }
            }
        }
        eprintln!("SVF vs Cookbook: worst {worst:.2e} dB");
    }

    /// With no input, the state's Euclidean norm never grows, whatever the
    /// coefficients do from one sample to the next: drawn at random at every
    /// sample (each shape, the interface's ranges), and through the stage
    /// with the settings changed at every sample.
    #[test]
    fn in_silence_the_state_never_grows() {
        let norm = |s: &[f64; 2]| s[0].hypot(s[1]);
        let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
        let mut s = [0.3, -0.7];
        let mut worst = 0.0f64;
        for i in 0..200_000 {
            let shape = SHAPES[i % BANDS];
            let c = Svf::new(shape, &rng.band().sanitized(SR).unwrap(), SR);
            let before = norm(&s);
            c.tick().run(&mut s, 0.0);
            let after = norm(&s);
            worst = worst.max(after / before);
            assert!(after <= before * (1.0 + 1e-12), "sample {i}: {before:e} → {after:e}");
            if after < 1e-100 {
                s = [rng.range(-1.0, 1.0), rng.range(-1.0, 1.0)];
            }
        }
        eprintln!("largest norm ratio per sample, random coefficients: {worst}");
        // Through the stage: an impulse, then silence, every band's
        // settings drawn again at every sample.
        let mut stage = EqStage::new(SR);
        let mut eq = Eq::FLAT;
        let mut x = vec![0.0f32; 50_000];
        x[0] = 1.0;
        let mut last = [0.0; BANDS];
        for i in 0..x.len() {
            eq.low = rng.band();
            eq.b1 = rng.band();
            eq.b2 = rng.band();
            eq.b3 = rng.band();
            eq.b4 = rng.band();
            eq.high = rng.band();
            stage.process(&eq, &mut [&mut x[..]], i, i + 1);
            for (k, last) in last.iter_mut().enumerate() {
                let now = norm(&stage.state[0][k]);
                // The input of band k is the output of the band before it:
                // silence after the first sample only for the first band;
                // the others are checked on the stage's output below. (Far
                // down, among subnormal numbers, the rounding is coarser
                // than any decay.)
                if k == 0 && i > 0 && *last > 1e-250 {
                    assert!(now <= *last * (1.0 + 1e-12), "sample {i}: {last} → {now}");
                }
                *last = now;
            }
            assert!(x[i].is_finite());
        }
        let peak = x[1..].iter().fold(0.0f32, |m, v| m.max(v.abs()));
        assert!(peak < 1e3, "the stage's output after the impulse reached {peak}");
    }

    /// The reviewer's runs on the biquads, which went non-finite (in 6.3 s
    /// and 1.1 s): an impulse, then silence, through a narrow bell moved
    /// between two frequencies. Here the output stays below the bound the
    /// structure gives: in silence the state's norm never grows past its
    /// value after the impulse (≤ 2 |x0|, the state being 2v − ic and
    /// ‖(I − A)⁻¹‖ ≤ 1), |v1|, |v2| ≤ that norm, so after the impulse
    /// |out| ≤ 2 |x0| max|m1| (m2 = 0 for a bell), and the impulse's own
    /// sample |out| ≤ |x0| (1 + max|m1|); max|m1| = (A² − 1)/(Q A), its
    /// value at the target, the ramp starting from 0.
    #[test]
    fn a_narrow_bell_moved_back_and_forth_stays_bounded() {
        for (gain_db, f1, f2, every, x0) in [(12.0, 20.0, 150.0, 1024, 0.01f32), (6.0, 20.0, 400.0, 512, 0.1)] {
            let q = 10.0;
            let n = (10.0 * SR) as usize;
            let mut x = vec![0.0f32; n];
            x[0] = x0;
            let mut stage = EqStage::new(SR);
            let mut at = 0;
            while at < n {
                let freq = if (at / every) % 2 == 0 { f1 } else { f2 };
                let eq = Eq { b2: Band { freq, gain_db, q }, ..Eq::FLAT };
                let to = (at + every).min(n);
                // In blocks of 64, as the engine does.
                for k in (at..to).step_by(64) {
                    stage.process(&eq, &mut [&mut x[..]], k, (k + 64).min(to));
                }
                at = to;
            }
            let a = 10f64.powf(gain_db / 40.0);
            let m1 = (a * a - 1.0) / (q * a);
            assert!(x.iter().all(|v| v.is_finite()));
            let first = x[0].abs() as f64;
            let after = x[1..].iter().fold(0.0f32, |m, v| m.max(v.abs())) as f64;
            eprintln!("{gain_db} dB, {f1}/{f2} Hz every {every}: |out[0]| {first:.3e}, peak after {after:.3e}, bound {:.3e}", 2.0 * x0 as f64 * m1);
            assert!(first <= x0 as f64 * (1.0 + m1) * (1.0 + 1e-6), "{first}");
            assert!(after <= 2.0 * x0 as f64 * m1 * (1.0 + 1e-6), "{after}");
        }
    }

    /// A gain step on a sine does not click: no sample-to-sample step
    /// along the change is larger than those of the steady states on either
    /// side (beyond what 1/960 of the change per sample adds). The step is
    /// taken at the sine's crest, where switching the gain at once would
    /// jump by (A² − 1) × the crest.
    #[test]
    fn a_gain_step_does_not_click() {
        let n = 24_000;
        let x: Vec<f32> = (0..n).map(|i| (std::f64::consts::TAU * 1000.0 * i as f64 / SR).cos() as f32 * 0.5).collect();
        let (up, down) = (4800, 14_400);
        let boost = Eq { b2: Band { freq: 1000.0, gain_db: 12.0, q: 1.0 }, ..Eq::FLAT };
        let mut y = x.clone();
        let mut stage = EqStage::new(SR);
        for k in (0..n).step_by(64) {
            let eq = if (up..down).contains(&k) { boost } else { Eq::FLAT };
            stage.process(&eq, &mut [&mut y[..]], k, k + 64);
        }
        let step = |a: usize, b: usize| y[a..b].windows(2).fold(0.0f32, |m, w| m.max((w[1] - w[0]).abs()));
        let settle = 2400;
        let steady = step(0, up).max(step(up + settle, down)).max(step(down + settle, n));
        let along = step(up - 1, up + settle).max(step(down - 1, down + settle));
        eprintln!("largest step: steady {steady:.4}, along the changes {along:.4}");
        assert!(along <= steady * 1.01 + 0.002, "along {along}, steady {steady}");
    }

    /// A band with a value that is not finite counts as 0 dB, a wild gain
    /// is kept within ±60 dB, and a state made non-finite by a non-finite
    /// input goes back to rest.
    #[test]
    fn non_finite_values_are_skipped_and_the_state_recovers() {
        let n = 4096;
        let input = sine(1000.0, n);
        let b3 = Band { freq: 2500.0, gain_db: 6.0, q: 1.0 };
        let mut reference = input.clone();
        run(&mut EqStage::new(SR), &Eq { b3, ..Eq::FLAT }, &mut reference);
        for bad in [
            Band { gain_db: f64::NAN, ..Eq::FLAT.b2 },
            Band { freq: f64::INFINITY, gain_db: 6.0, q: 1.0 },
            Band { freq: 1000.0, gain_db: 6.0, q: f64::NAN },
        ] {
            let mut y = input.clone();
            run(&mut EqStage::new(SR), &Eq { b2: bad, b3, ..Eq::FLAT }, &mut y);
            assert!(bits(&y, &reference), "{bad:?}");
            let mut y = input.clone();
            run(&mut EqStage::new(SR), &Eq { b2: bad, ..Eq::FLAT }, &mut y);
            assert!(bits(&y, &input), "{bad:?}");
            assert_eq!(Eq { b2: bad, b3, ..Eq::FLAT }.response_db(2500.0, SR), Eq { b3, ..Eq::FLAT }.response_db(2500.0, SR));
        }
        let mut y = input.clone();
        run(&mut EqStage::new(SR), &Eq { enabled: f64::NAN, b3, ..Eq::FLAT }, &mut y);
        assert!(bits(&y, &input));
        // A wild gain: finite, 60 dB at most.
        let wild = Eq { b2: Band { freq: 1000.0, gain_db: 1e9, q: 1.0 }, ..Eq::FLAT };
        let mut y = input.clone();
        run(&mut EqStage::new(SR), &wild, &mut y);
        assert!(y.iter().all(|v| v.is_finite()));
        assert!(rms(&y[n / 2..]) / rms(&input[n / 2..]) < 10f64.powf(60.5 / 20.0));
        // A band going non-finite while it sounds ramps to flat, then is
        // skipped.
        let mut stage = EqStage::new(SR);
        let mut y = input.clone();
        stage.process(&Eq { b3, ..Eq::FLAT }, &mut [&mut y[..]], 0, 1024);
        stage.process(&Eq { b3: Band { gain_db: f64::NAN, ..b3 }, ..Eq::FLAT }, &mut [&mut y[..]], 1024, n);
        assert!(y.iter().all(|v| v.is_finite()));
        assert!(bits(&y[1024 + 960..], &input[1024 + 960..]));
        // A NaN in the input: the span it is in is lost, the state goes
        // back to rest, the next span is finite.
        let mut stage = EqStage::new(SR);
        let mut y = input.clone();
        y[100] = f32::NAN;
        let eq = Eq { b3, ..Eq::FLAT };
        stage.process(&eq, &mut [&mut y[..]], 0, 128);
        assert!(stage.state[0].iter().all(|s| s.iter().all(|v| v.is_finite())));
        stage.process(&eq, &mut [&mut y[..]], 128, n);
        assert!(y[128..].iter().all(|v| v.is_finite()));
    }

    /// A stage built settled at its settings has them from the first
    /// sample: no ramp, the coefficients at their targets.
    #[test]
    fn a_settled_stage_starts_at_its_settings() {
        let eq = Eq { b2: Band { freq: 1000.0, gain_db: 6.0, q: 1.0 }, ..Eq::FLAT };
        let stage = EqStage::settled(SR, &eq);
        assert!(stage.runs[2].active && stage.runs[2].left == 0);
        assert_eq!(stage.runs[2].cur, Svf::new(Shape::Peak, &eq.b2, SR));
        assert!(stage.runs.iter().enumerate().all(|(k, r)| k == 2 || !r.active));
        // From rest, its first sample is the static filter's: 1 + m1·a2 for
        // an impulse.
        let mut x = vec![0.0f32; 64];
        x[0] = 1.0;
        let mut stage = stage;
        stage.process(&eq, &mut [&mut x[..]], 0, 64);
        let c = Svf::new(Shape::Peak, &eq.b2, SR).tick();
        assert_eq!(x[0], (1.0 + c.m1 * c.a2) as f32);
    }

    #[test]
    fn a_band_switched_on_starts_from_rest_and_frequencies_are_clamped() {
        let mut stage = EqStage::new(SR);
        let on = Eq { b4: Band { freq: 40_000.0, gain_db: 6.0, q: 1.0 }, ..Eq::FLAT };
        let mut x = sine(5000.0, 2048);
        stage.process(&on, &mut [&mut x[..]], 0, 2048);
        assert!(x.iter().all(|v| v.is_finite()));
        stage.process(&Eq::FLAT, &mut [&mut x[..]], 0, 2048);
        assert!(stage.runs.iter().all(|r| !r.active));
        stage.update(&on);
        assert!(stage.state.iter().all(|c| c[4] == [0.0; 2]));
        assert_eq!(stage.runs[4].cur.m1, 0.0);
        assert!(on.response_db(1000.0, SR).is_finite());
    }
}
