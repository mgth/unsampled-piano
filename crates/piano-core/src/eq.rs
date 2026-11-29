//! The recording chain's equaliser: six bands in series (a low shelf, four
//! peaking bells, a high shelf) on every output channel, the last thing the
//! engine does to its output (docs/eq.md).
//!
//! It is not a part of the piano: it stands for the desk after the
//! microphones. Its values are a matter of taste or fitted to a recording,
//! never measured on an instrument, and it is flat by default. A band at
//! exactly 0 dB is not computed at all, nor is the stage when `enabled` is
//! below 0.5: flat, the output is the same, bit for bit, as without it.
//!
//! The filters are the biquads of R. Bristow-Johnson's Audio EQ Cookbook
//! (peaking, low and high shelf with a Q), in transposed direct form II with
//! f64 state.

use crate::mics::MAX_MICS;

/// Bands of the equaliser, in the order the signal goes through them.
pub const BANDS: usize = 6;

/// The highest centre or corner frequency, as a share of the sample rate.
const MAX_FREQ: f64 = 0.45;
/// The lowest frequency (Hz) and Q the filters are computed with.
const MIN_FREQ: f64 = 1.0;
const MIN_Q: f64 = 0.01;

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

/// The equaliser's settings: `enabled` (0 off, 1 on) and its six bands.
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize), serde(from = "EqSaved"))]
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

    /// Gain (dB) of the whole chain at `freq` (Hz), at `sample_rate`: 0 when
    /// it is off; the bands at 0 dB count for nothing, as in the engine.
    pub fn response_db(&self, freq: f64, sample_rate: f64) -> f64 {
        if !self.is_on() {
            return 0.0;
        }
        self.bands()
            .iter()
            .zip(SHAPES)
            .filter(|(b, _)| b.gain_db != 0.0)
            .map(|(b, s)| Coefs::new(s, b, sample_rate).response_db(freq, sample_rate))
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

#[cfg(feature = "serde")]
impl From<EqSaved> for Eq {
    fn from(s: EqSaved) -> Self {
        let d = Eq::FLAT;
        Eq {
            enabled: s.enabled.unwrap_or(d.enabled),
            low: s.low.or(d.low),
            b1: s.b1.or(d.b1),
            b2: s.b2.or(d.b2),
            b3: s.b3.or(d.b3),
            b4: s.b4.or(d.b4),
            high: s.high.or(d.high),
        }
    }
}

/// A biquad's coefficients, normalised by a0.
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

/// The equaliser running on the engine's output channels: each band's
/// coefficients and the values they were computed for, and a state per
/// channel and band. No allocation.
pub struct EqStage {
    sample_rate: f64,
    /// The band the coefficients were computed for; None: skipped.
    used: [Option<Band>; BANDS],
    coefs: [Coefs; BANDS],
    /// (z1, z2) per channel and band.
    state: [[[f64; 2]; BANDS]; MAX_MICS],
}

impl EqStage {
    pub fn new(sample_rate: f64) -> Self {
        Self { sample_rate, used: [None; BANDS], coefs: [Coefs::default(); BANDS], state: [[[0.0; 2]; BANDS]; MAX_MICS] }
    }

    /// Follows `eq`: coefficients recomputed only for a band whose values
    /// changed; a band coming back from skipped starts from rest.
    fn update(&mut self, eq: &Eq) {
        let on = eq.is_on();
        for (k, (band, shape)) in eq.bands().iter().zip(SHAPES).enumerate() {
            if !on || band.gain_db == 0.0 {
                self.used[k] = None;
                continue;
            }
            if self.used[k] == Some(*band) {
                continue;
            }
            if self.used[k].is_none() {
                for ch in &mut self.state {
                    ch[k] = [0.0; 2];
                }
            }
            self.coefs[k] = Coefs::new(shape, band, self.sample_rate);
            self.used[k] = Some(*band);
        }
    }

    /// Filters samples `from..to` of each channel of `out` (at most
    /// [`MAX_MICS`]) in place, with `eq` as it stands. Off or flat, the
    /// samples are left untouched.
    pub fn process(&mut self, eq: &Eq, out: &mut [&mut [f32]], from: usize, to: usize) {
        self.update(eq);
        if self.used.iter().all(Option::is_none) {
            return;
        }
        for (ch, state) in out.iter_mut().zip(self.state.iter_mut()) {
            let x = &mut ch[from..to];
            for ((c, z), used) in self.coefs.iter().zip(state.iter_mut()).zip(&self.used) {
                if used.is_none() {
                    continue;
                }
                let [mut z1, mut z2] = *z;
                for s in x.iter_mut() {
                    let v = *s as f64;
                    let y = c.b0 * v + z1;
                    z1 = c.b1 * v - c.a1 * y + z2;
                    z2 = c.b2 * v - c.a2 * y;
                    *s = y as f32;
                }
                *z = [z1, z2];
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

    fn sine(freq: f64, n: usize) -> Vec<f32> {
        (0..n).map(|i| (std::f64::consts::TAU * freq * i as f64 / SR).sin() as f32 * 0.5).collect()
    }

    fn rms(x: &[f32]) -> f64 {
        (x.iter().map(|&v| (v as f64).powi(2)).sum::<f64>() / x.len() as f64).sqrt()
    }

    /// Gain (dB) the stage gives a sine at `freq`, measured after it settles,
    /// run in blocks of 64 as the engine does.
    fn measured_db(eq: &Eq, freq: f64) -> f64 {
        let n = 48_000;
        let input = sine(freq, n);
        let mut out = input.clone();
        let mut stage = EqStage::new(SR);
        for k in (0..n).step_by(64) {
            let mut chans: [&mut [f32]; 1] = [&mut out[..]];
            stage.process(eq, &mut chans, k, (k + 64).min(n));
        }
        // Whole periods of the second half.
        let tail = n / 2;
        let period = SR / freq;
        let len = ((tail as f64 / period).floor() * period).round() as usize;
        20.0 * (rms(&out[n - len..]) / rms(&input[n - len..])).log10()
    }

    #[test]
    fn flat_or_off_leaves_the_samples_bit_identical() {
        let input = sine(440.0, 4096);
        for eq in [Eq::FLAT, Eq { enabled: 0.0, b2: Band { gain_db: 6.0, ..Eq::FLAT.b2 }, ..Eq::FLAT }] {
            let mut stage = EqStage::new(SR);
            let mut out = input.clone();
            let mut chans: [&mut [f32]; 1] = [&mut out[..]];
            stage.process(&eq, &mut chans, 0, 4096);
            assert!(out.iter().zip(&input).all(|(a, b)| a.to_bits() == b.to_bits()), "{eq:?}");
            assert_eq!(eq.response_db(1000.0, SR), 0.0);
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

    #[test]
    fn a_band_switched_on_starts_from_rest_and_frequencies_are_clamped() {
        let mut stage = EqStage::new(SR);
        let on = Eq { b4: Band { freq: 40_000.0, gain_db: 6.0, q: 1.0 }, ..Eq::FLAT };
        let mut x = sine(5000.0, 256);
        stage.process(&on, &mut [&mut x[..]], 0, 256);
        assert!(x.iter().all(|v| v.is_finite()));
        stage.process(&Eq::FLAT, &mut [&mut x[..]], 0, 256);
        assert!(stage.used.iter().all(Option::is_none));
        stage.update(&on);
        assert!(stage.state.iter().all(|c| c[4] == [0.0; 2]));
        assert!(on.response_db(1000.0, SR).is_finite());
    }
}
