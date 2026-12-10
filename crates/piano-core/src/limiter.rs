//! Output limiter (`limiter`, `limiter_ceiling_db`, `limiter_lookahead_ms`):
//! no sample leaves above the ceiling. Loud treble attacks reach full scale
//! long before the music sounds loud (a peaky attack: docs/limiter.md).
//!
//! Without look-ahead (the default) the gain falls at once to what the
//! sample needs and comes back with a 100 ms time constant: the piano is not
//! delayed, but a fall of several dB from one sample to the next is a step
//! in the waveform, heard as a crack.
//!
//! With a look-ahead of L samples the output is delayed by L samples and
//! the gain starts falling L samples before the peak that needs it: the
//! smallest gain any of the next L + 1 samples needs (a sliding minimum),
//! averaged over L + 1 samples (a box filter), so the gain goes down along a
//! ramp and reaches the peak's own need at the peak (each value averaged
//! comes from a window that holds the peak). It comes back with the same
//! 100 ms time constant. The delayed sample's own need is applied on top,
//! so the ceiling holds whatever rounding does.

use crate::mics::MAX_MICS;

/// Release time constant (s).
const RELEASE_S: f64 = 0.1;
/// The longest look-ahead (s).
pub const MAX_LOOKAHEAD_S: f64 = 0.005;

pub struct Limiter {
    gain: f32,
    release: f32,
    sample_rate: f64,
    /// Look-ahead state, for `ahead` samples (0: none).
    ahead: usize,
    /// Each channel's delay line, and each sample's own need, over
    /// `ahead + 1` samples (rings at `pos`).
    delay: Box<[Vec<f32>; MAX_MICS]>,
    need: Vec<f32>,
    /// The sliding minimum's candidates (positions, values; a ring from
    /// `head`, `count` long) and the box filter's values and sum.
    min_pos: Vec<u64>,
    min_val: Vec<f32>,
    head: usize,
    count: usize,
    boxed: Vec<f32>,
    box_sum: f64,
    pos: usize,
    t: u64,
}

impl Limiter {
    pub fn new(sample_rate: f64) -> Self {
        let cap = (MAX_LOOKAHEAD_S * sample_rate).ceil() as usize + 1;
        Self {
            gain: 1.0,
            release: (1.0 - (-1.0 / (RELEASE_S * sample_rate)).exp()) as f32,
            sample_rate,
            ahead: 0,
            delay: Box::new(std::array::from_fn(|_| vec![0.0; cap])),
            need: vec![1.0; cap],
            min_pos: vec![0; cap],
            min_val: vec![1.0; cap],
            head: 0,
            count: 0,
            boxed: vec![1.0; cap],
            box_sum: 0.0,
            pos: 0,
            t: 0,
        }
    }

    /// Look-ahead (samples) for `ms`, within 0 and [`MAX_LOOKAHEAD_S`]; the
    /// output's delay when the limiter is on.
    pub fn lookahead_samples(&self, ms: f64) -> usize {
        if !ms.is_finite() || ms <= 0.0 {
            return 0;
        }
        ((ms / 1000.0 * self.sample_rate).round() as usize).min(self.need.len() - 1)
    }

    /// Limits a stereo block in place to `ceiling` (linear), both channels
    /// alike (the image stays); returns the lowest gain applied.
    pub fn process(&mut self, left: &mut [f32], right: &mut [f32], ceiling: f32) -> f32 {
        let mut lowest = 1.0f32;
        for (l, r) in left.iter_mut().zip(right.iter_mut()) {
            let peak = l.abs().max(r.abs());
            let want = if peak > ceiling { ceiling / peak } else { 1.0 };
            self.gain = if want < self.gain { want } else { self.gain + (want - self.gain) * self.release };
            *l *= self.gain;
            *r *= self.gain;
            lowest = lowest.min(self.gain);
        }
        lowest
    }

    /// [`Self::process`] on any number of channels (up to
    /// [`MAX_MICS`]) of the same length, all alike, with a look-ahead of
    /// `ahead` samples ([`Self::lookahead_samples`]): the output is delayed
    /// by that much. A change of `ahead` starts the delay line again from
    /// silence (a short gap).
    pub fn process_channels(&mut self, out: &mut [&mut [f32]], ceiling: f32, ahead: usize) -> f32 {
        let ahead = ahead.min(self.need.len() - 1);
        if ahead != self.ahead {
            self.ahead = ahead;
            self.clear_ahead();
        }
        if ahead > 0 {
            return self.process_ahead(out, ceiling);
        }
        let mut lowest = 1.0f32;
        let len = out.first().map_or(0, |o| o.len());
        for t in 0..len {
            let peak = out.iter().fold(0.0f32, |m, o| m.max(o[t].abs()));
            let want = if peak > ceiling { ceiling / peak } else { 1.0 };
            self.gain = if want < self.gain { want } else { self.gain + (want - self.gain) * self.release };
            for o in out.iter_mut() {
                o[t] *= self.gain;
            }
            lowest = lowest.min(self.gain);
        }
        lowest
    }

    fn process_ahead(&mut self, out: &mut [&mut [f32]], ceiling: f32) -> f32 {
        let w = self.ahead + 1;
        let cap = self.need.len();
        let len = out.first().map_or(0, |o| o.len());
        let mut lowest = 1.0f32;
        for i in 0..len {
            let peak = out.iter().fold(0.0f32, |m, o| m.max(o[i].abs()));
            let need = if peak > ceiling { ceiling / peak } else { 1.0 };
            // Sliding minimum of the needs over the last w samples.
            while self.count > 0 && self.min_val[(self.head + self.count - 1) % cap] >= need {
                self.count -= 1;
            }
            let back = (self.head + self.count) % cap;
            self.min_pos[back] = self.t;
            self.min_val[back] = need;
            self.count += 1;
            if self.min_pos[self.head] + (w as u64) <= self.t {
                self.head = (self.head + 1) % cap;
                self.count -= 1;
            }
            let m = self.min_val[self.head];
            // Box filter over the last w minima.
            let slot = (self.t % w as u64) as usize;
            self.box_sum += m as f64 - self.boxed[slot] as f64;
            self.boxed[slot] = m;
            let b = ((self.box_sum / w as f64) as f32).min(1.0);
            self.gain = if b < self.gain { b } else { self.gain + (b - self.gain) * self.release };
            // The sample `ahead` back leaves now, with its own need on top.
            let d = (self.pos + cap - self.ahead) % cap;
            let g = self.gain.min(self.need[d]);
            self.need[self.pos] = need;
            for (c, o) in out.iter_mut().enumerate() {
                let line = &mut self.delay[c];
                line[self.pos] = o[i];
                o[i] = line[d] * g;
            }
            lowest = lowest.min(g);
            self.pos = (self.pos + 1) % cap;
            self.t += 1;
        }
        lowest
    }

    /// The look-ahead's state back to silence at unity gain.
    fn clear_ahead(&mut self) {
        for line in self.delay.iter_mut() {
            line.fill(0.0);
        }
        self.need.fill(1.0);
        self.boxed.fill(1.0);
        self.box_sum = (self.ahead + 1) as f64;
        self.head = 0;
        self.count = 0;
        self.pos = 0;
        self.t = 0;
        self.gain = 1.0;
    }

    /// Off: the next block starts at unity gain.
    pub fn reset(&mut self) {
        self.gain = 1.0;
        if self.ahead > 0 {
            self.clear_ahead();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_leaves_above_the_ceiling_and_the_gain_comes_back() {
        let sr = 48_000.0;
        let mut lim = Limiter::new(sr);
        let ceiling = 10f32.powf(-1.0 / 20.0);
        // A loud burst (peaks at 4) then a quiet tone.
        let n = 48_000;
        let tone = |i: usize, a: f32| a * (std::f32::consts::TAU * 440.0 * i as f32 / sr as f32).sin();
        let mut l: Vec<f32> = (0..n).map(|i| tone(i, if i < 4800 { 4.0 } else { 0.3 })).collect();
        let mut r = l.clone();
        let lowest = lim.process(&mut l, &mut r, ceiling);
        assert!(l.iter().chain(&r).all(|x| x.abs() <= ceiling * (1.0 + 1e-6)));
        assert!(lowest < 0.25 * 1.01 && lowest > 0.2);
        // Half a second after the burst the quiet tone is back to full level.
        let tail = &l[n - 4800..];
        let peak = tail.iter().fold(0.0f32, |m, x| m.max(x.abs()));
        assert!((peak - 0.3).abs() < 0.003, "{peak}");
        // Below the ceiling it passes untouched.
        let mut a: Vec<f32> = (0..1000).map(|i| tone(i, 0.5)).collect();
        let b = a.clone();
        let mut c = a.clone();
        let mut fresh = Limiter::new(sr);
        fresh.process(&mut a, &mut c, ceiling);
        assert_eq!(a, b);
    }

    /// With look-ahead: the output is the input delayed, under the
    /// ceiling, and the gain falls along a ramp before the burst instead of
    /// in one step; quiet, it passes untouched (only delayed).
    #[test]
    fn the_look_ahead_ramps_down_before_the_peak() {
        let sr = 48_000.0;
        let ceiling = 10f32.powf(-1.0 / 20.0);
        let mut lim = Limiter::new(sr);
        let ahead = lim.lookahead_samples(2.0);
        assert_eq!(ahead, 96);
        assert_eq!(lim.lookahead_samples(50.0), 240);
        let n = 24_000;
        let tone = |i: usize, a: f32| a * (std::f32::consts::TAU * 440.0 * i as f32 / sr as f32).sin();
        let input: Vec<f32> = (0..n).map(|i| tone(i, if (4800..9600).contains(&i) { 4.0 } else { 0.3 })).collect();
        let (mut l, mut r) = (input.clone(), input.clone());
        for (a, b) in l.chunks_mut(256).zip(r.chunks_mut(256)) {
            lim.process_channels(&mut [a, b], ceiling, ahead);
        }
        assert!(l.iter().chain(&r).all(|x| x.abs() <= ceiling * (1.0 + 1e-6)));
        // Before the burst, delayed and untouched.
        assert_eq!(&l[ahead..4800 - 100], &input[..4800 - 100 - ahead]);
        // The gain (output over delayed input) falls by at most a box
        // filter's step per sample on the way down (1 / 97 of the way).
        let gains: Vec<(usize, f32)> = (4000..4800 + ahead).filter(|&i| input[i - ahead].abs() > 0.05).map(|i| (i, l[i] / input[i - ahead])).collect();
        let worst = gains.windows(2).map(|w| (w[0].1 - w[1].1) / (w[1].0 - w[0].0) as f32).fold(0.0f32, f32::max);
        assert!(worst < 1.0 / 97.0 + 1e-4, "{worst}");
        // Off again (no look-ahead): no delay.
        let mut a: Vec<f32> = (0..1000).map(|i| tone(i, 0.5)).collect();
        let b = a.clone();
        let mut c = a.clone();
        let mut fresh = Limiter::new(sr);
        fresh.process_channels(&mut [&mut a, &mut c], ceiling, 0);
        assert_eq!(a, b);
    }
}
