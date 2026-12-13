//! The recording chain's compressor: an optional mastering stage on the
//! sum of the engines, before the limiter, off by default (docs/limiter.md,
//! "Mastering").
//!
//! It is not a part of the piano. A real piano heard in a room, or recorded
//! at one fixed gain, has its whole dynamics: about 20 dB from its peaks to
//! its loudness, and soft pieces 8 dB under loud ones. Records and the
//! system's other sounds are louder because they are compressed and limited
//! at mastering; this stage does the same when asked, and only then.
//!
//! Feed-forward, the channels linked (one gain for all, the image stays): the
//! largest sample's level in dB goes through a static curve with a 6 dB soft
//! knee (`threshold_db`, `ratio`), and the gain reduction it asks for is
//! smoothed in dB, with `attack_ms` while it grows and `release_ms` while it
//! falls (the "smooth branching" detector of Giannoulis, Massberg and Reiss,
//! JAES 2012). `makeup_db` is added after. Switching it on or off, and the
//! make-up gain, move over 20 ms: no jump. While it fades out it keeps
//! computing with the settings it had when on, so the gain only moves
//! between the compressed one and unity, never above both. Off, and once
//! that ramp has run out, the output is the input, bit for bit. A stage
//! made for a model that has it on starts on, at its make-up gain.

/// Knee width (dB): the curve bends over this range around the threshold.
const KNEE_DB: f64 = 6.0;
/// Time constant (s) of the on/off ramp and of the make-up gain.
const SMOOTH_S: f64 = 0.02;

/// The compressor's settings (live parameters `compressor.*`).
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize), serde(default, try_from = "CompressorSaved"))]
pub struct Compressor {
    /// 0 off, 1 on (a number, like `limiter`, so that it is live).
    pub enabled: f64,
    /// Level (dBFS, of the largest sample) above which the gain falls.
    pub threshold_db: f64,
    /// Above the threshold, dB in for each dB out.
    pub ratio: f64,
    /// Time constants (ms) of the gain reduction growing and falling.
    pub attack_ms: f64,
    pub release_ms: f64,
    /// Gain (dB) after the compression.
    pub makeup_db: f64,
}

impl Compressor {
    /// Off; once on, a gentle mastering setting: −24 dBFS, 3:1, 10 ms /
    /// 200 ms, +8 dB of make-up.
    pub const OFF: Self = Self { enabled: 0.0, threshold_db: -24.0, ratio: 3.0, attack_ms: 10.0, release_ms: 200.0, makeup_db: 8.0 };

    pub fn is_on(&self) -> bool {
        self.enabled >= 0.5
    }

    /// Output level (dB) for an input level `x` (dB), the make-up apart:
    /// the static curve with its soft knee.
    pub fn curve_db(&self, x: f64) -> f64 {
        let (t, r) = (self.threshold_db, self.ratio.max(1.0));
        let over = x - t;
        if 2.0 * over < -KNEE_DB {
            x
        } else if 2.0 * over <= KNEE_DB {
            x + (1.0 / r - 1.0) * (over + KNEE_DB / 2.0).powi(2) / (2.0 * KNEE_DB)
        } else {
            t + over / r
        }
    }
}

impl Default for Compressor {
    fn default() -> Self {
        Self::OFF
    }
}

impl Compressor {
    /// An error naming the first value that is not finite
    /// (`compressor.ratio`).
    pub fn check_finite(&self) -> Result<(), String> {
        let c = self;
        for (name, v) in [
            ("enabled", c.enabled),
            ("threshold_db", c.threshold_db),
            ("ratio", c.ratio),
            ("attack_ms", c.attack_ms),
            ("release_ms", c.release_ms),
            ("makeup_db", c.makeup_db),
        ] {
            if !v.is_finite() {
                return Err(format!("compressor.{name} is not a finite number ({v})"));
            }
        }
        Ok(())
    }
}

/// A saved compressor: a missing value takes its default; one that is not
/// finite is an error naming it.
#[cfg(feature = "serde")]
#[derive(serde::Deserialize)]
#[serde(default)]
struct CompressorSaved {
    enabled: f64,
    threshold_db: f64,
    ratio: f64,
    attack_ms: f64,
    release_ms: f64,
    makeup_db: f64,
}

#[cfg(feature = "serde")]
impl Default for CompressorSaved {
    fn default() -> Self {
        let c = Compressor::OFF;
        Self { enabled: c.enabled, threshold_db: c.threshold_db, ratio: c.ratio, attack_ms: c.attack_ms, release_ms: c.release_ms, makeup_db: c.makeup_db }
    }
}

#[cfg(feature = "serde")]
impl TryFrom<CompressorSaved> for Compressor {
    type Error = String;

    fn try_from(s: CompressorSaved) -> Result<Self, String> {
        let c = Compressor { enabled: s.enabled, threshold_db: s.threshold_db, ratio: s.ratio, attack_ms: s.attack_ms, release_ms: s.release_ms, makeup_db: s.makeup_db };
        c.check_finite()?;
        Ok(c)
    }
}

/// Time constant `secs` as a one-pole coefficient at `sr`.
fn pole(secs: f64, sr: f64) -> f64 {
    (-1.0 / (secs.max(1e-5) * sr)).exp()
}

pub struct CompressorStage {
    sample_rate: f64,
    smooth: f64,
    /// The settings while it was last on (used while it fades out).
    last: Compressor,
    /// Gain reduction (dB, ≤ 0) as smoothed.
    reduction_db: f64,
    /// How much of the stage is in (0 off … 1 on) and the make-up (linear).
    wet: f64,
    makeup: f64,
}

impl CompressorStage {
    /// A stage starting with `c`: on and at its make-up gain if `c` is on
    /// (a preset that has it), else off.
    pub fn new(sample_rate: f64, c: &Compressor) -> Self {
        let mut s = Self { sample_rate, smooth: pole(SMOOTH_S, sample_rate), last: Compressor::OFF, reduction_db: 0.0, wet: 0.0, makeup: 1.0 };
        if Self::usable(c) {
            s.last = *c;
            s.wet = 1.0;
            s.makeup = Self::makeup_gain(c);
        }
        s
    }

    fn usable(c: &Compressor) -> bool {
        c.is_on() && [c.threshold_db, c.ratio, c.attack_ms, c.release_ms, c.makeup_db].iter().all(|v| v.is_finite())
    }

    fn makeup_gain(c: &Compressor) -> f64 {
        10f64.powf(c.makeup_db.clamp(-24.0, 48.0) / 20.0)
    }

    /// Back to the state of a stage just made with `c` (the settings in
    /// force): the detector at rest, on and at its make-up if `c` is on,
    /// else off, no ramp under way. A host restarting the transport.
    /// Allocates nothing.
    pub fn reset_to(&mut self, c: &Compressor) {
        *self = Self::new(self.sample_rate, c);
    }

    /// Compresses the channels in place, all alike; returns the largest
    /// gain reduction of the block (dB, ≥ 0) as heard: through the mix
    /// while it fades in or out, make-up apart.
    pub fn process(&mut self, out: &mut [&mut [f32]], c: &Compressor) -> f64 {
        let on = Self::usable(c);
        if on {
            self.last = *c;
        }
        let target_wet = if on { 1.0 } else { 0.0 };
        if !on && self.wet == 0.0 {
            self.reduction_db = 0.0;
            self.makeup = 1.0;
            return 0.0;
        }
        // Fading out: the curve, times and make-up it had when on.
        let c = self.last;
        let makeup_target = Self::makeup_gain(&c);
        let (att, rel) = (pole(c.attack_ms / 1000.0, self.sample_rate), pole(c.release_ms / 1000.0, self.sample_rate));
        let len = out.first().map_or(0, |o| o.len());
        let mut most = 0.0f64;
        for t in 0..len {
            let peak = out.iter().fold(0.0f32, |m, o| m.max(o[t].abs())) as f64;
            let x = 20.0 * peak.max(1e-9).log10();
            let want = c.curve_db(x) - x;
            let k = if want < self.reduction_db { att } else { rel };
            self.reduction_db = k * self.reduction_db + (1.0 - k) * want;
            self.wet = self.smooth * self.wet + (1.0 - self.smooth) * target_wet;
            self.makeup = self.smooth * self.makeup + (1.0 - self.smooth) * makeup_target;
            if !on && self.wet < 1e-6 {
                // Out: back to the state of a stage off, whatever the
                // block boundaries; the rest passes untouched.
                self.wet = 0.0;
                self.reduction_db = 0.0;
                self.makeup = 1.0;
                break;
            }
            let squeeze = 10f64.powf(self.reduction_db / 20.0);
            let g = 1.0 + self.wet * (squeeze * self.makeup - 1.0);
            for o in out.iter_mut() {
                o[t] = (o[t] as f64 * g) as f32;
            }
            // The reduction heard: through the mix, make-up apart.
            most = most.max(-20.0 * (1.0 + self.wet * (squeeze - 1.0)).log10());
        }
        most
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(sr: f64, peak: f64, n: usize) -> Vec<f32> {
        (0..n).map(|i| (peak * (std::f64::consts::TAU * 440.0 * i as f64 / sr).sin()) as f32).collect()
    }

    #[test]
    fn the_curve_has_its_threshold_ratio_and_knee() {
        let c = Compressor { ratio: 4.0, threshold_db: -20.0, ..Compressor::OFF };
        assert_eq!(c.curve_db(-40.0), -40.0);
        assert!((c.curve_db(0.0) - (-15.0)).abs() < 1e-12);
        // Continuous at both ends of the knee, under the line in between.
        for x in [-23.0, -17.0] {
            let (a, b) = (c.curve_db(x - 1e-9), c.curve_db(x + 1e-9));
            assert!((a - b).abs() < 1e-6);
        }
        assert!(c.curve_db(-20.0) < -20.0 && c.curve_db(-20.0) > -21.0);
    }

    /// A steady tone 12 dB over the threshold at 3:1 comes out 8 dB
    /// lower, plus the make-up.
    #[test]
    fn a_steady_tone_settles_on_the_curve() {
        let sr = 48_000.0;
        let c = Compressor { enabled: 1.0, threshold_db: -24.0, ratio: 3.0, makeup_db: 2.0, ..Compressor::OFF };
        let mut st = CompressorStage::new(sr, &Compressor::OFF);
        let mut l = tone(sr, 10f64.powf(-12.0 / 20.0), 96_000);
        let mut r = l.clone();
        st.process(&mut [&mut l, &mut r], &c);
        let tail = &l[90_000..];
        let peak = tail.iter().fold(0.0f32, |m, x| m.max(x.abs())) as f64;
        // A peak detector on a sine dips between peaks: within 1 dB.
        let got = 20.0 * peak.log10();
        assert!((got - (-12.0 - 8.0 + 2.0)).abs() < 1.0, "{got}");
    }

    /// Off from the start, nothing changes, bit for bit; switched on and
    /// off again, the gain moves without a jump.
    #[test]
    fn off_is_transparent_and_switching_does_not_jump() {
        let sr = 48_000.0;
        let mut st = CompressorStage::new(sr, &Compressor::OFF);
        let a = tone(sr, 0.5, 4800);
        let mut l = a.clone();
        let mut r = a.clone();
        st.process(&mut [&mut l, &mut r], &Compressor::OFF);
        assert_eq!(l, a);
        let on = Compressor { enabled: 1.0, ..Compressor::OFF };
        let dc = vec![0.5f32; 9600];
        let (mut l, mut r) = (dc.clone(), dc.clone());
        st.process(&mut [&mut l, &mut r], &on);
        let (mut l2, mut r2) = (dc.clone(), dc.clone());
        st.process(&mut [&mut l2, &mut r2], &Compressor::OFF);
        let all: Vec<f32> = l.iter().chain(&l2).copied().collect();
        let biggest_step = all.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0f32, f32::max);
        assert!(biggest_step < 0.01, "{biggest_step}");
        // Off again: back to the input exactly once the ramp has run out.
        let (mut l3, mut r3) = (dc.clone(), dc.clone());
        st.process(&mut [&mut l3, &mut r3], &Compressor::OFF);
        let (mut l4, mut r4) = (dc.clone(), dc.clone());
        st.process(&mut [&mut l4, &mut r4], &Compressor::OFF);
        assert_eq!(l4, dc);
    }

    /// Switched off with a heavy setting on a steady full-scale input: the
    /// level goes from the compressed one to the input's without passing
    /// above either (review of #110, remark 2).
    #[test]
    fn switching_off_does_not_overshoot() {
        let sr = 48_000.0;
        let hard = Compressor { enabled: 1.0, threshold_db: -30.0, ratio: 4.0, release_ms: 10.0, makeup_db: 16.0, ..Compressor::OFF };
        let mut st = CompressorStage::new(sr, &hard);
        let (mut l, mut r) = (vec![1.0f32; 48_000], vec![1.0f32; 48_000]);
        st.process(&mut [&mut l, &mut r], &hard);
        let settled = l[47_999];
        let (mut l, mut r) = (vec![1.0f32; 48_000], vec![1.0f32; 48_000]);
        st.process(&mut [&mut l, &mut r], &Compressor::OFF);
        let top = l.iter().fold(0.0f32, |m, &v| m.max(v));
        assert!(top <= settled.max(1.0) * (1.0 + 1e-6), "{top} after {settled}");
        assert_eq!(l[47_999], 1.0);
    }

    /// A stage made for a model that has it on starts at its make-up gain:
    /// the first note is treated like a later one (remark 14).
    #[test]
    fn it_starts_on_when_the_preset_has_it() {
        let sr = 48_000.0;
        let c = Compressor { enabled: 1.0, ratio: 1.0, makeup_db: 12.0, ..Compressor::OFF };
        let mut st = CompressorStage::new(sr, &c);
        let (mut l, mut r) = (vec![0.1f32; 480], vec![0.1f32; 480]);
        st.process(&mut [&mut l, &mut r], &c);
        let want = 0.1 * 10f32.powf(12.0 / 20.0);
        assert!((l[0] - want).abs() < 1e-4 && (l[479] - want).abs() < 1e-4, "{} {}", l[0], l[479]);
    }

    /// Switched off, then on again once the fade is over: the same audio
    /// whatever the block size (review of #110, remark 33).
    #[test]
    fn switching_back_on_does_not_depend_on_the_blocks() {
        let sr = 44_100.0;
        let x = tone(sr, 0.9, 20_000);
        let on = Compressor { enabled: 1.0, ..Compressor::OFF };
        let render = |block: usize| {
            let mut st = CompressorStage::new(sr, &on);
            let mut l = x.clone();
            for (b, c) in l.chunks_mut(block).enumerate() {
                let f = b * block;
                let set = if (2048..14_336).contains(&f) { Compressor::OFF } else { on };
                st.process(&mut [c], &set);
            }
            l
        };
        assert_eq!(render(64), render(128));
    }

    /// Reset mid-ramp (switched off, or on, or the make-up changed, 64
    /// frames before): from then on the output is that of a fresh stage
    /// made with the settings in force (review of #110, remark 36).
    #[test]
    fn a_reset_starts_as_a_fresh_stage_with_the_settings_in_force() {
        let sr = 48_000.0;
        let x = tone(sr, 0.9, 9600);
        let on = Compressor { enabled: 1.0, makeup_db: 12.0, ..Compressor::OFF };
        let louder = Compressor { makeup_db: 18.0, ..on };
        for (before, now) in [(on, Compressor::OFF), (Compressor::OFF, on), (on, louder)] {
            let mut st = CompressorStage::new(sr, &before);
            let mut a = x[..4800].to_vec();
            let (head, tail) = a.split_at_mut(4736);
            st.process(&mut [head], &before);
            st.process(&mut [tail], &now);
            st.reset_to(&now);
            let mut after = x.clone();
            st.process(&mut [&mut after], &now);
            let mut fresh = x.clone();
            CompressorStage::new(sr, &now).process(&mut [&mut fresh], &now);
            assert_eq!(after, fresh, "{} → {}", before.makeup_db, now.makeup_db);
        }
    }

    /// The reduction reported is the one heard: switched off during
    /// silence, a loud chord 100 ms later reports only what the fading mix
    /// lets through; switched on, it grows with the mix (review of #110,
    /// remark 39).
    #[test]
    fn the_reported_reduction_goes_through_the_mix() {
        let sr = 48_000.0;
        let on = Compressor { enabled: 1.0, threshold_db: -30.0, ratio: 8.0, attack_ms: 1.0, makeup_db: 0.0, ..Compressor::OFF };
        let loud = tone(sr, 0.9, 4800);
        // Off: 100 ms of silence, then the chord.
        let mut st = CompressorStage::new(sr, &on);
        st.process(&mut [&mut vec![0.0f32; 4800]], &Compressor::OFF);
        let mut x = loud.clone();
        let reported = st.process(&mut [&mut x], &Compressor::OFF);
        let heard = x.iter().zip(&loud).filter(|(_, b)| b.abs() > 0.1).map(|(a, b)| -20.0 * (a.abs() / b.abs()).log10() as f64).fold(0.0, f64::max);
        assert!(reported <= heard + 1e-3 && reported < 0.1, "reported {reported} dB, heard {heard} dB");
        // On from off: the first samples' mix is small, the report grows
        // with it and stays within what is heard.
        let mut st = CompressorStage::new(sr, &Compressor::OFF);
        let mut x = loud[..48].to_vec();
        let reported = st.process(&mut [&mut x], &on);
        let heard = x.iter().zip(&loud).filter(|(_, b)| b.abs() > 0.1).map(|(a, b)| -20.0 * (a.abs() / b.abs()).log10() as f64).fold(0.0, f64::max);
        assert!(reported <= heard + 1e-3 && reported > 0.0, "reported {reported} dB, heard {heard} dB");
    }
}
