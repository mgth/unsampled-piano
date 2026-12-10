//! Loudness meter after ITU-R BS.1770-4 / EBU R128: short-term loudness
//! (the last 3 s) and integrated loudness (gated, since the last reset), in
//! LUFS, on the output as it leaves (docs/limiter.md, "The loudness meter").
//!
//! Each channel goes through the K-weighting (a high shelf of +4 dB above
//! ≈ 1.7 kHz, then a high pass at ≈ 38 Hz; the coefficients for any sample
//! rate as libebur128 computes them), the channels' mean squares are summed
//! with a weight of 1 (left and right; with one output per microphone,
//! every output), over 100 ms steps. Short-term: the last 30 steps.
//! Integrated: 400 ms blocks every 100 ms, gated at −70 LUFS and then 10 LU
//! under the loudness of the blocks above −70, kept in a histogram of
//! 0.1 LU bins (so its result is within 0.05 LU of the exact gating). No
//! allocation after [`Loudness::new`].

/// Up to this many channels are measured (the others are ignored).
pub const MAX_CHANNELS: usize = crate::mics::MAX_MICS;
/// Steps of the meter (s).
const STEP_S: f64 = 0.1;
/// Short-term window, in steps (3 s).
const SHORT: usize = 30;
/// Gating block, in steps (400 ms).
const BLOCK: usize = 4;
/// Histogram of the gating blocks' loudness: from −70 LUFS, 0.1 LU bins.
const HIST_FLOOR: f64 = -70.0;
const HIST_BIN: f64 = 0.1;
const HIST_BINS: usize = 900;

/// Loudness (LUFS) of a mean square summed over the channels.
fn lufs(power: f64) -> f64 {
    -0.691 + 10.0 * power.max(1e-30).log10()
}

#[derive(Clone, Copy, Default)]
struct Biquad {
    b: [f64; 3],
    a: [f64; 2],
}

/// The two K-weighting filters at `sr` (libebur128's formulas).
fn k_weighting(sr: f64) -> [Biquad; 2] {
    let pi = std::f64::consts::PI;
    let (f0, g, q) = (1681.974450955533, 3.999843853973347, 0.7071752369554196);
    let k = (pi * f0 / sr).tan();
    let vh = 10f64.powf(g / 20.0);
    let vb = vh.powf(0.4996667741545416);
    let a0 = 1.0 + k / q + k * k;
    let shelf = Biquad {
        b: [(vh + vb * k / q + k * k) / a0, 2.0 * (k * k - vh) / a0, (vh - vb * k / q + k * k) / a0],
        a: [2.0 * (k * k - 1.0) / a0, (1.0 - k / q + k * k) / a0],
    };
    let (f0, q) = (38.13547087602444, 0.5003270373238773);
    let k = (pi * f0 / sr).tan();
    let a0 = 1.0 + k / q + k * k;
    let high_pass = Biquad { b: [1.0, -2.0, 1.0], a: [2.0 * (k * k - 1.0) / a0, (1.0 - k / q + k * k) / a0] };
    [shelf, high_pass]
}

pub struct Loudness {
    filters: [Biquad; 2],
    /// Per channel and filter, the direct form I state (x1, x2, y1, y2).
    state: [[[f64; 4]; 2]; MAX_CHANNELS],
    step_len: usize,
    /// Samples and summed squares of the step being filled.
    in_step: usize,
    acc: f64,
    /// Mean squares of the last steps (ring), and how many were filled.
    steps: [f64; SHORT],
    next: usize,
    filled: usize,
    /// Gating blocks: count and summed mean squares per 0.1 LU bin.
    hist_n: Box<[u32; HIST_BINS]>,
    hist_power: Box<[f64; HIST_BINS]>,
    short_term: Option<f64>,
    integrated: Option<f64>,
}

impl Loudness {
    pub fn new(sample_rate: f64) -> Self {
        Self {
            filters: k_weighting(sample_rate),
            state: [[[0.0; 4]; 2]; MAX_CHANNELS],
            step_len: ((STEP_S * sample_rate).round() as usize).max(1),
            in_step: 0,
            acc: 0.0,
            steps: [0.0; SHORT],
            next: 0,
            filled: 0,
            hist_n: Box::new([0; HIST_BINS]),
            hist_power: Box::new([0.0; HIST_BINS]),
            short_term: None,
            integrated: None,
        }
    }

    /// Measures a block: every channel the same length.
    pub fn process(&mut self, channels: &[&[f32]]) {
        let n_ch = channels.len().min(MAX_CHANNELS);
        let len = channels.first().map_or(0, |c| c.len());
        let mut t = 0;
        while t < len {
            let run = (self.step_len - self.in_step).min(len - t);
            for (c, ch) in channels[..n_ch].iter().enumerate() {
                let st = &mut self.state[c];
                let mut sum = 0.0;
                for &x in &ch[t..t + run] {
                    let mut v = x as f64;
                    for (f, s) in self.filters.iter().zip(st.iter_mut()) {
                        let y = f.b[0] * v + f.b[1] * s[0] + f.b[2] * s[1] - f.a[0] * s[2] - f.a[1] * s[3];
                        *s = [v, s[0], y, s[2]];
                        v = y;
                    }
                    sum += v * v;
                }
                self.acc += sum;
            }
            self.in_step += run;
            t += run;
            if self.in_step == self.step_len {
                self.end_step();
            }
        }
    }

    fn end_step(&mut self) {
        self.steps[self.next] = self.acc / self.step_len as f64;
        self.next = (self.next + 1) % SHORT;
        self.filled = (self.filled + 1).min(SHORT);
        self.acc = 0.0;
        self.in_step = 0;
        // Short-term: the last 3 s (the steps not yet filled count as silence).
        self.short_term = Some(lufs(self.steps.iter().sum::<f64>() / SHORT as f64));
        if self.filled >= BLOCK {
            let block = (1..=BLOCK).map(|k| self.steps[(self.next + SHORT - k) % SHORT]).sum::<f64>() / BLOCK as f64;
            let l = lufs(block);
            if l > HIST_FLOOR {
                let bin = (((l - HIST_FLOOR) / HIST_BIN) as usize).min(HIST_BINS - 1);
                self.hist_n[bin] += 1;
                self.hist_power[bin] += block;
            }
            self.integrated = self.gated();
        }
    }

    /// Integrated loudness from the histogram: the blocks above −70 LUFS,
    /// then those above their own loudness − 10 LU.
    fn gated(&self) -> Option<f64> {
        let (n, p) = self.hist_n.iter().zip(self.hist_power.iter()).fold((0u64, 0.0), |(n, p), (&c, &s)| (n + c as u64, p + s));
        if n == 0 {
            return None;
        }
        let relative = lufs(p / n as f64) - 10.0;
        let from = (((relative - HIST_FLOOR) / HIST_BIN).ceil().max(0.0) as usize).min(HIST_BINS);
        let (n, p) = self.hist_n[from..].iter().zip(self.hist_power[from..].iter()).fold((0u64, 0.0), |(n, p), (&c, &s)| (n + c as u64, p + s));
        (n > 0).then(|| lufs(p / n as f64))
    }

    /// Loudness of the last 3 s (LUFS); None before the first 100 ms.
    pub fn short_term(&self) -> Option<f64> {
        self.short_term
    }

    /// Gated loudness since the last [`Self::reset_integrated`] (LUFS);
    /// None while nothing has passed −70 LUFS.
    pub fn integrated(&self) -> Option<f64> {
        self.integrated
    }

    /// Starts the integrated loudness again (the short-term goes on).
    pub fn reset_integrated(&mut self) {
        self.hist_n.fill(0);
        self.hist_power.fill(0.0);
        self.integrated = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sine(sr: f64, freq: f64, peak_db: f64, secs: f64) -> Vec<f32> {
        let a = 10f64.powf(peak_db / 20.0);
        (0..(secs * sr) as usize).map(|i| (a * (std::f64::consts::TAU * freq * i as f64 / sr).sin()) as f32).collect()
    }

    /// At 48 kHz the K-weighting has BS.1770's published coefficients.
    #[test]
    fn k_weighting_at_48k_is_the_standard_one() {
        let [s, h] = k_weighting(48_000.0);
        let close = |a: f64, b: f64| (a - b).abs() < 1e-9;
        assert!(close(s.b[0], 1.53512485958697) && close(s.b[1], -2.69169618940638) && close(s.b[2], 1.19839281085285));
        assert!(close(s.a[0], -1.69065929318241) && close(s.a[1], 0.73248077421585));
        assert!(close(h.a[0], -1.99004745483398) && close(h.a[1], 0.99007225036621));
    }

    /// A 1 kHz sine at −20 dBFS on both channels reads −20 LUFS (the
    /// K-weighting's +0.69 dB at 1 kHz and the −0.691 offset cancel, the
    /// two channels make up the sine's −3 dB mean square), at 44.1 and
    /// 96 kHz too; silence before it does not count (gate). The three
    /// 400 ms blocks that straddle the start hold some silence and pull the
    /// integrated loudness down by ≈ 0.15 LU, as the standard has it.
    #[test]
    fn a_stereo_1k_sine_reads_its_level() {
        for sr in [44_100.0, 48_000.0, 96_000.0] {
            let mut m = Loudness::new(sr);
            let silence = vec![0.0f32; (2.0 * sr) as usize];
            m.process(&[&silence, &silence]);
            assert_eq!(m.integrated(), None);
            let s = sine(sr, 1000.0, -20.0, 5.0);
            for (a, b) in s.chunks(500).zip(s.chunks(500)) {
                m.process(&[a, b]);
            }
            let (st, i) = (m.short_term().unwrap(), m.integrated().unwrap());
            assert!((st + 20.0).abs() < 0.05, "{sr}: short-term {st}");
            assert!((i + 20.0).abs() < 0.2, "{sr}: integrated {i}");
            m.reset_integrated();
            assert_eq!(m.integrated(), None);
        }
    }

    /// The relative gate: 10 s at −20 and 10 s at −40 dBFS give the loud
    /// part's level plus the quiet part's share: the quiet blocks (more than
    /// 10 LU under) are gated out.
    #[test]
    fn quiet_passages_are_gated_out() {
        let sr = 48_000.0;
        let mut m = Loudness::new(sr);
        let loud = sine(sr, 1000.0, -20.0, 10.0);
        let quiet = sine(sr, 1000.0, -40.0, 10.0);
        m.process(&[&loud, &loud]);
        m.process(&[&quiet, &quiet]);
        let i = m.integrated().unwrap();
        assert!((i + 20.0).abs() < 0.3, "{i}");
        assert!((m.short_term().unwrap() + 40.0).abs() < 0.1);
    }
}
