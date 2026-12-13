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
//! largest level among the next L + 1 samples (a sliding maximum) gives the
//! gain they need, averaged over L + 1 samples (a box filter), so the gain
//! goes down along a ramp and reaches the peak's own need at the peak (each
//! value averaged comes from a window that holds the peak). It comes back
//! with the same 100 ms time constant. Without look-ahead the same
//! computation over one sample is the plain limiter above.
//!
//! The ceiling is kept per sample, with the levels: each sample's need is
//! its level under the ceiling asked at its own frame. The window then sees
//! a ceiling change coming as it sees a peak coming (a lowered ceiling at
//! frame f brings the gain down along the ramp before f, as a look-ahead
//! limiter whose threshold is automated does), and while on every sample
//! that leaves is held to what it needs under its own frame's ceiling, so
//! the ceiling holds whatever rounding does. Samples that came in while off
//! and that a longer delay replays once switched on are held to the
//! ceiling asked now.
//!
//! The delay lines and the levels' history run all the time, the limiter
//! off included. A change of the look-ahead (or the limiter switched on or
//! off, which is a look-ahead of 0 and no ceiling) rebuilds the window from
//! that history and moves from the old delay to the new one with a 5 ms
//! crossfade: no gap, no click, whatever the automation does. A change that
//! comes during a crossfade waits for it to end, then goes to the latest
//! look-ahead asked. Switched off, the gain goes back to exactly 1 along a
//! 5 ms ramp, after which the samples pass as they are. A channel that
//! comes back (one output per microphone again) starts from silence.
//!
//! With a fixed delay D ([`Limiter::set_fixed_delay`], for an offline
//! render whose host compensates one latency for the whole export) the
//! output is always delayed by D: the look-ahead (at most D) sets only the
//! window, which runs on the levels D − L samples behind, and a change of
//! it, or the limiter switched on or off, rebuilds the window without
//! moving the output. The switch and the look-ahead then travel with the
//! delayed sound: a change asked at an input sample applies D samples
//! later, when that sample leaves, so in the compensated export it lands at
//! its own frame (the queue holds one change per sample of the delay).

use crate::mics::MAX_MICS;

/// Release time constant (s).
const RELEASE_S: f64 = 0.1;
/// The longest look-ahead (s).
pub const MAX_LOOKAHEAD_S: f64 = 0.005;
/// Crossfade (s) from one delay to another.
const CROSSFADE_S: f64 = 0.005;

pub struct Limiter {
    /// The gain as smoothed (falls along the box filter, released).
    gain: f32,
    release: f32,
    sample_rate: f64,
    /// Longest look-ahead + 1, and the history's length (twice that: a
    /// window is rebuilt from the last 2·L samples).
    cap: usize,
    hist: usize,
    /// The look-ahead the window is built for, and whether the limiter is
    /// on (off: the gain goes back to 1).
    ahead: usize,
    on: bool,
    /// The look-ahead asked for (taken once a crossfade under way ends).
    want: usize,
    /// The output's delay held whatever the look-ahead (offline renders).
    fixed: Option<usize>,
    /// With it, the switch and look-ahead last asked and those waiting for
    /// their sample to leave: (time, on, look-ahead), a ring from
    /// `queue_head`, `queued` long, room for one per sample of the delay.
    asked: (bool, usize),
    queue: Vec<(u64, bool, usize)>,
    queue_head: usize,
    queued: usize,
    /// Per sample, the gain's ramp back to 1 once switched off.
    unity_step: f32,
    /// Crossfade from the delay `from` (samples left of `fade`).
    from: usize,
    fade_left: usize,
    fade: usize,
    /// Each channel's delay line, the channels' linked level and the
    /// ceiling asked per sample (infinite: off) (rings of `hist` at `pos`,
    /// sample count `t`), and how many channels the last block had.
    delay: Box<[Vec<f32>; MAX_MICS]>,
    peaks: Vec<f32>,
    ceils: Vec<f32>,
    /// The ceiling asked with the latest block (infinite: off).
    now: f32,
    pos: usize,
    t: u64,
    channels: usize,
    /// The sliding minimum's candidates (times, needs; a ring of `hist`
    /// from `head`, `count` long) and the box filter's needs and sum.
    min_t: Vec<u64>,
    min_v: Vec<f32>,
    head: usize,
    count: usize,
    boxed: Vec<f32>,
    box_sum: f64,
}

/// The gain a level `peak` needs under `ceiling`.
fn need(peak: f32, ceiling: f32) -> f32 {
    if peak > ceiling { ceiling / peak } else { 1.0 }
}

impl Limiter {
    pub fn new(sample_rate: f64) -> Self {
        let cap = (MAX_LOOKAHEAD_S * sample_rate).ceil() as usize + 1;
        let hist = 2 * cap;
        Self {
            gain: 1.0,
            release: (1.0 - (-1.0 / (RELEASE_S * sample_rate)).exp()) as f32,
            sample_rate,
            cap,
            hist,
            ahead: 0,
            on: false,
            want: 0,
            fixed: None,
            asked: (false, 0),
            queue: vec![(0, false, 0); cap + 1],
            queue_head: 0,
            queued: 0,
            unity_step: 0.0,
            from: 0,
            fade_left: 0,
            fade: ((CROSSFADE_S * sample_rate).round() as usize).max(1),
            delay: Box::new(std::array::from_fn(|_| vec![0.0; hist])),
            peaks: vec![0.0; hist],
            ceils: vec![f32::INFINITY; hist],
            now: f32::INFINITY,
            pos: 0,
            t: 0,
            channels: 0,
            min_t: vec![0; hist],
            min_v: vec![1.0; hist],
            head: 0,
            count: 0,
            boxed: vec![1.0; cap],
            box_sum: 1.0,
        }
    }

    /// The output's delay (samples) as it stands: the fixed delay if any,
    /// else the look-ahead when on, 0 when off.
    pub fn latency(&self) -> usize {
        self.fixed.unwrap_or(self.ahead)
    }

    /// The longest look-ahead (samples).
    pub fn max_lookahead(&self) -> usize {
        self.cap - 1
    }

    /// Holds the output's delay at `delay` samples (at most
    /// [`Self::max_lookahead`]) whatever the look-ahead and the switch, or
    /// lets it follow them again (None). Starts from silence.
    pub fn set_fixed_delay(&mut self, delay: Option<usize>) {
        self.fixed = delay.map(|d| d.min(self.cap - 1));
        // The look-ahead never passes the fixed delay.
        if let Some(d) = self.fixed {
            self.want = self.want.min(d);
            self.ahead = self.ahead.min(d);
        }
        self.reset();
    }

    /// How far the window's levels lag the input: D − L with a fixed delay,
    /// 0 otherwise.
    fn lag(&self) -> usize {
        self.fixed.map_or(0, |d| d - self.ahead)
    }

    /// Look-ahead (samples) for `ms`, within 0 and [`MAX_LOOKAHEAD_S`]; the
    /// output's delay when the limiter is on.
    pub fn lookahead_samples(&self, ms: f64) -> usize {
        if !ms.is_finite() || ms <= 0.0 {
            return 0;
        }
        ((ms / 1000.0 * self.sample_rate).round() as usize).min(self.cap - 1)
    }

    /// Limits a stereo block in place to `ceiling` (linear), without
    /// look-ahead; returns the lowest gain applied.
    pub fn process(&mut self, left: &mut [f32], right: &mut [f32], ceiling: f32) -> f32 {
        self.process_channels(&mut [left, right], Some(ceiling), 0)
    }

    /// Limits any number of channels (up to [`MAX_MICS`]) of the same
    /// length in place, all alike, to `ceiling` (linear; None: off, the
    /// samples pass as they are once a change has faded), with a look-ahead
    /// of `ahead` samples ([`Self::lookahead_samples`]; ignored when off):
    /// the output is delayed by that much. Returns the lowest gain applied.
    pub fn process_channels(&mut self, out: &mut [&mut [f32]], ceiling: Option<f32>, ahead: usize) -> f32 {
        let n = out.len().min(MAX_MICS);
        if n > self.channels {
            for line in &mut self.delay[self.channels..n] {
                line.fill(0.0);
            }
        }
        self.channels = n;
        let (ceiling, on, ahead) = self.settings(ceiling, ahead);
        self.now = ceiling;
        match self.fixed {
            // Applied when the next input sample leaves, D samples on.
            Some(d) => {
                if (on, ahead) != self.asked {
                    self.asked = (on, ahead);
                    let room = self.queue.len();
                    if self.queued == room {
                        // Never with one change per sample at most.
                        let (_, o, a) = self.queue[self.queue_head];
                        self.queue_head = (self.queue_head + 1) % room;
                        self.queued -= 1;
                        self.apply(o, a);
                    }
                    self.queue[(self.queue_head + self.queued) % room] = (self.t + d as u64, on, ahead);
                    self.queued += 1;
                }
            }
            None => self.apply(on, ahead),
        }
        let len = out.first().map_or(0, |o| o.len());
        let mut lowest = 1.0f32;
        for i in 0..len {
            while self.queued > 0 && self.queue[self.queue_head].0 <= self.t {
                let (_, o, a) = self.queue[self.queue_head];
                self.queue_head = (self.queue_head + 1) % self.queue.len();
                self.queued -= 1;
                self.apply(o, a);
            }
            let peak = out[..n].iter().fold(0.0f32, |m, o| m.max(o[i].abs()));
            for (c, o) in out[..n].iter().enumerate() {
                self.delay[c][self.pos] = o[i];
            }
            self.peaks[self.pos] = peak;
            self.ceils[self.pos] = ceiling;
            let lag = self.lag();
            let behind = (self.pos + self.hist - lag) % self.hist;
            let b = self.push(self.t + self.cap as u64 - lag as u64, need(self.peaks[behind], self.ceils[behind]));
            // Off: up to exactly 1 along the ramp. On: falls at once, comes
            // back with the release, snapping to the target once within
            // 1e-6 or when a step no longer moves it (f32).
            self.gain = if !self.on {
                (self.gain + self.unity_step.max(1e-6)).min(1.0)
            } else if b - self.gain < 1e-6 {
                b
            } else {
                let next = self.gain + (b - self.gain) * self.release;
                if next == self.gain { b } else { next }
            };
            let delay = self.latency();
            let at = (self.pos + self.hist - delay) % self.hist;
            // Each sample held to its own frame's ceiling while on; off, the
            // gain's ramp back to 1 alone (the limiting fades out).
            let held = |k: usize| if self.on { need(self.peaks[k], self.ceiling_of(k)) } else { 1.0 };
            let mut g = self.gain.min(held(at));
            if self.fade_left > 0 {
                // Each tap under its own samples' ceilings.
                let was = (self.pos + self.hist - self.from) % self.hist;
                let g_was = self.gain.min(held(was));
                let a = 1.0 - self.fade_left as f32 / self.fade as f32;
                for (c, o) in out[..n].iter_mut().enumerate() {
                    let line = &self.delay[c];
                    o[i] = (1.0 - a) * g_was * line[was] + a * g * line[at];
                }
                g = g.min(g_was);
                self.fade_left -= 1;
            } else if delay > 0 || g < 1.0 {
                for (c, o) in out[..n].iter_mut().enumerate() {
                    o[i] = g * self.delay[c][at];
                }
            }
            lowest = lowest.min(g);
            self.pos = (self.pos + 1) % self.hist;
            self.t += 1;
            if self.fade_left == 0 && self.want != self.ahead {
                self.retarget();
            }
        }
        lowest
    }

    /// The ceiling (infinite: off), the switch and the look-ahead (at most
    /// the fixed delay) for the settings asked.
    fn settings(&self, ceiling: Option<f32>, ahead: usize) -> (f32, bool, usize) {
        match ceiling {
            Some(c) if c.is_finite() && c > 0.0 => (c, true, ahead.min(self.fixed.unwrap_or(self.cap - 1))),
            _ => (f32::INFINITY, false, 0),
        }
    }

    /// Back to silence with `ceiling` and `ahead` in force at once (as
    /// [`Self::process_channels`] takes them), the delay kept (fixed or
    /// not): the state of a limiter just made and given these settings,
    /// nothing pending, no ramp under way. A host restarting the
    /// transport. Allocates nothing.
    pub fn reset_to(&mut self, ceiling: Option<f32>, ahead: usize) {
        let (ceiling, on, ahead) = self.settings(ceiling, ahead);
        self.now = ceiling;
        self.on = on;
        self.want = ahead;
        self.unity_step = 0.0;
        self.reset();
    }

    /// Puts the switch and a look-ahead in force.
    fn apply(&mut self, on: bool, ahead: usize) {
        if on != self.on {
            // Switched off: back to unity over a crossfade's length.
            if !on {
                self.unity_step = (1.0 - self.gain).max(0.0) / self.fade as f32;
            }
            self.on = on;
        }
        self.want = ahead;
        self.retarget();
    }

    /// Moves to the look-ahead asked for, unless a crossfade is under way
    /// (it is taken when that one ends): a crossfade from the delay in force
    /// (at once when nothing played yet) and the window rebuilt.
    fn retarget(&mut self) {
        if self.want == self.ahead || self.fade_left > 0 {
            return;
        }
        // With a fixed delay the output does not move: no crossfade.
        if self.t > 0 && self.fixed.is_none() {
            self.from = self.ahead;
            self.fade_left = self.fade;
        }
        self.ahead = self.want;
        self.rebuild();
    }

    /// One sample's need into the sliding minimum (over `ahead + 1`
    /// samples) and the minimum into the box filter; returns the box
    /// filter's output.
    fn push(&mut self, t: u64, need: f32) -> f32 {
        let w = self.ahead + 1;
        // The oldest candidate leaves first, then the larger ones behind.
        if self.count > 0 && self.min_t[self.head] + (w as u64) <= t {
            self.head = (self.head + 1) % self.hist;
            self.count -= 1;
        }
        while self.count > 0 && self.min_v[(self.head + self.count - 1) % self.hist] >= need {
            self.count -= 1;
        }
        let back = (self.head + self.count) % self.hist;
        self.min_t[back] = t;
        self.min_v[back] = need;
        self.count += 1;
        let m = self.min_v[self.head];
        let slot = (t % w as u64) as usize;
        self.box_sum += m as f64 - self.boxed[slot] as f64;
        self.boxed[slot] = m;
        ((self.box_sum / w as f64) as f32).min(1.0)
    }

    /// The window for the look-ahead in force, from the levels' and
    /// ceilings' history: the last 2·L samples go through it again.
    fn rebuild(&mut self) {
        let w = self.ahead + 1;
        self.head = 0;
        self.count = 0;
        self.boxed[..w].fill(1.0);
        self.box_sum = w as f64;
        // The window's levels are keyed by sample time + cap (so that a
        // fixed delay's lag never makes them negative); the last one pushed
        // is `end` − 1.
        let end = self.t + self.cap as u64 - self.lag() as u64;
        let back = (2 * self.ahead) as u64;
        for k in end.saturating_sub(back)..end {
            let at = (self.pos + self.hist - (self.t + self.cap as u64 - k) as usize) % self.hist;
            let n = need(self.peaks[at], self.ceiling_of(at));
            self.push(k, n);
        }
    }

    /// The ceiling a sample in the history is held to. One that came in
    /// while off (infinite) takes the ceiling asked now when the delay
    /// follows the look-ahead: switched on, the new delay replays it. With
    /// a fixed delay the switch reaches the output with its own frame, so
    /// no sample that came in while off leaves while on.
    fn ceiling_of(&self, k: usize) -> f32 {
        let c = self.ceils[k];
        if c.is_infinite() && self.fixed.is_none() { self.now } else { c }
    }

    /// Back to silence at unity gain, every channel.
    pub fn reset(&mut self) {
        for line in self.delay.iter_mut() {
            line.fill(0.0);
        }
        self.peaks.fill(0.0);
        self.ceils.fill(f32::INFINITY);
        self.gain = 1.0;
        self.fade_left = 0;
        self.ahead = self.want;
        self.asked = (self.on, self.want);
        self.queued = 0;
        self.pos = 0;
        self.t = 0;
        self.rebuild();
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
            lim.process_channels(&mut [a, b], Some(ceiling), ahead);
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
        fresh.process_channels(&mut [&mut a, &mut c], Some(ceiling), 0);
        assert_eq!(a, b);
    }

    fn tone(sr: f64, freq: f64, n: usize, amp: impl Fn(usize) -> f32) -> Vec<f32> {
        (0..n).map(|i| amp(i) * (std::f64::consts::TAU * freq * i as f64 / sr).sin() as f32).collect()
    }

    /// Lowering the ceiling with samples already in the delay line: those
    /// leave under the ceiling of their own frame, the new ones under the
    /// new ceiling (review of #110, remarks 1 and 30).
    #[test]
    fn a_lowered_ceiling_holds_for_the_delayed_samples() {
        let mut lim = Limiter::new(48_000.0);
        let mut x = vec![0.8f32; 512];
        let mut y = x.clone();
        lim.process_channels(&mut [&mut x, &mut y], Some(1.0), 96);
        let mut x = vec![0.8f32; 512];
        let mut y = x.clone();
        lim.process_channels(&mut [&mut x, &mut y], Some(0.5), 96);
        assert!(x[96..].iter().chain(&y[96..]).all(|v| v.abs() <= 0.5 * (1.0 + 1e-6)), "{}", x[96]);
        // The delayed ones come down along the ramp to meet it.
        assert!(x[95] < 0.8 && x[95] > 0.5 && x[0] <= 0.8, "{} {}", x[0], x[95]);
    }

    /// The look-ahead swept every callback, longer than the callback: the
    /// sound goes on (no run of zeros), each change crossfades (remark 4);
    /// switching it off comes back to the input exactly.
    #[test]
    fn a_swept_look_ahead_never_mutes() {
        let sr = 48_000.0;
        let mut lim = Limiter::new(sr);
        let input = tone(sr, 220.0, 128 * 64 + 4800, |_| 0.5);
        let mut out = input.clone();
        let mut zeros = 0usize;
        let mut worst = 0usize;
        for (k, (a, b)) in out.clone().chunks_mut(64).zip(out.chunks_mut(64)).enumerate() {
            let ms = if k < 128 { 2.0 + 2.65 * k as f64 / 127.0 } else { 0.0 };
            let ahead = lim.lookahead_samples(ms);
            let mut a = a.to_vec();
            lim.process_channels(&mut [&mut a, b], Some(0.9), ahead);
            // The first 96 samples are the delay's start.
            if k > 1 {
                for v in b.iter() {
                    zeros = if v.abs() < 1e-9 { zeros + 1 } else { 0 };
                    worst = worst.max(zeros);
                }
            }
        }
        // A 220 Hz sine crosses zero, but never stays there.
        assert!(worst < 3, "{worst} zeros in a row");
        let n = out.len();
        assert_eq!(&out[n - 1000..], &input[n - 1000..]);
    }

    /// At the longest look-ahead, a falling low waveform over the ceiling:
    /// the sliding maximum stays exact (remark 9), checked against a
    /// direct computation of the same gain.
    #[test]
    fn the_sliding_window_is_exact_at_the_longest_look_ahead() {
        let sr = 48_000.0;
        let mut lim = Limiter::new(sr);
        let ahead = lim.lookahead_samples(5.0);
        let w = ahead + 1;
        let ceiling = 0.5f32;
        let input = tone(sr, 27.5, 9600, |i| 2.0 * (1.0 - i as f32 / 9600.0));
        let mut out = input.clone();
        for c in out.chunks_mut(100) {
            lim.process_channels(&mut [c], Some(ceiling), ahead);
        }
        let peaks: Vec<f32> = input.iter().map(|v| v.abs()).collect();
        let needs: Vec<f32> = (0..peaks.len())
            .map(|t| {
                let m = peaks[t.saturating_sub(w - 1)..=t].iter().fold(0.0f32, |a, &b| a.max(b));
                need(m, ceiling)
            })
            .collect();
        let rel = (1.0 - (-1.0 / (RELEASE_S * sr)).exp()) as f32;
        let mut gain = 1.0f32;
        let mut worst = 0.0f32;
        for t in 0..peaks.len() {
            let lo = t + 1 - w.min(t + 1);
            let b = (needs[lo..=t].iter().map(|&v| v as f64).sum::<f64>() + (w - (t + 1 - lo)) as f64) / w as f64;
            let b = (b as f32).min(1.0);
            gain = if b - gain < 1e-6 {
                b
            } else {
                let next = gain + (b - gain) * rel;
                if next == gain { b } else { next }
            };
            if t >= ahead {
                let g = gain.min(need(peaks[t - ahead], ceiling));
                worst = worst.max((out[t] - g * input[t - ahead]).abs());
            }
        }
        assert!(worst < 1e-4, "{worst}");
        assert!(out.iter().all(|v| v.abs() <= ceiling * (1.0 + 1e-6)));
    }

    /// One output per microphone, then stereo, then per microphone again:
    /// the channel that comes back starts from silence (remark 12).
    #[test]
    fn a_channel_that_comes_back_starts_from_silence() {
        let mut lim = Limiter::new(48_000.0);
        let ahead = lim.lookahead_samples(2.0);
        let mut b = [vec![0.3f32; 256], vec![0.3f32; 256], vec![0.3f32; 256]];
        let [x, y, z] = &mut b;
        lim.process_channels(&mut [x, y, z], Some(0.9), ahead);
        for _ in 0..200 {
            let (mut x, mut y) = (vec![0.1f32; 256], vec![0.1f32; 256]);
            lim.process_channels(&mut [&mut x, &mut y], Some(0.9), ahead);
        }
        let (mut x, mut y, mut z) = (vec![0.1f32; 256], vec![0.1f32; 256], vec![0.0f32; 256]);
        lim.process_channels(&mut [&mut x, &mut y, &mut z], Some(0.9), ahead);
        assert!(z.iter().all(|&v| v == 0.0));
    }

    /// The look-ahead moved by one sample every 64 frames on a 220 Hz tone
    /// under the ceiling: the output moves no more from one sample to the
    /// next than the tone does (twice, for the crossfades' slopes) (review
    /// of #110, remark 4).
    #[test]
    fn a_creeping_look_ahead_crossfades_smoothly() {
        let sr = 48_000.0;
        let mut lim = Limiter::new(sr);
        let tone = |k: usize| 0.5 * (2.0 * std::f32::consts::PI * 220.0 * k as f32 / sr as f32).sin();
        let input_step = (1..4800).map(|k| (tone(k) - tone(k - 1)).abs()).fold(0.0f32, f32::max);
        let mut out = Vec::new();
        for b in 0..400 {
            let ahead = 96 + (b % 100).min(100 - b % 100);
            let mut l: Vec<f32> = (0..64).map(|i| tone(64 * b + i)).collect();
            let mut r = l.clone();
            lim.process_channels(&mut [&mut l, &mut r], Some(1.0), ahead);
            out.extend_from_slice(&l);
        }
        let step = out[200..].windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0f32, f32::max);
        assert!(step <= 2.0 * input_step, "output step {step}, input step {input_step}");
    }

    /// Switched off while it holds the gain down, the limiter goes back to
    /// exactly unity within a crossfade's length, with or without
    /// look-ahead, and from there the samples pass as they are (review of
    /// #110, remark 23).
    #[test]
    fn switched_off_it_comes_back_to_unity() {
        let sr = 48_000.0;
        for ahead in [0, 96] {
            let mut lim = Limiter::new(sr);
            // The same level throughout: the output goes from the ceiling
            // up to it.
            let mut loud = [vec![4.0f32; 480], vec![4.0f32; 480]];
            let [l, r] = &mut loud;
            lim.process_channels(&mut [l, r], Some(1.0), ahead);
            assert!(lim.gain < 0.3, "{}", lim.gain);
            let mut steps = Vec::new();
            for _ in 0..20 {
                let mut x = [vec![4.0f32; 48], vec![4.0f32; 48]];
                let [l, r] = &mut x;
                lim.process_channels(&mut [l, r], None, ahead);
                steps.extend_from_slice(&x[0]);
            }
            // After 5 ms (240 samples) of ramp, and the old tap gone.
            assert!(steps[300..].iter().all(|&v| v == 4.0), "ahead {ahead}: {:?}", &steps[290..310]);
            assert_eq!(lim.latency(), 0);
            let jump = steps.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0f32, f32::max);
            assert!(jump < 0.02, "ahead {ahead}: a step of {jump}");
        }
    }

    /// With a fixed delay (an offline render), the output stays the input
    /// delayed by exactly that much while the look-ahead is swept and the
    /// limiter switched on and off, and the ceiling holds (review of #110,
    /// remark 28).
    #[test]
    fn a_fixed_delay_holds_whatever_the_settings() {
        let sr = 48_000.0;
        let mut lim = Limiter::new(sr);
        let d = lim.max_lookahead();
        lim.set_fixed_delay(Some(d));
        assert_eq!(lim.latency(), d);
        let quiet = |k: usize| 0.3 * (2.0 * std::f32::consts::PI * 220.0 * k as f32 / sr as f32).sin();
        let mut input = Vec::new();
        let mut out = Vec::new();
        for b in 0..300 {
            let mut l: Vec<f32> = (0..64).map(|i| quiet(64 * b + i)).collect();
            input.extend_from_slice(&l);
            let (ceiling, ahead) = match b % 5 {
                0 => (None, 96),
                1 => (Some(1.0), 0),
                2 => (Some(1.0), 240),
                3 => (Some(1.0), 17),
                _ => (Some(1.0), 500),
            };
            lim.process_channels(&mut [&mut l], ceiling, ahead);
            assert_eq!(lim.latency(), d);
            out.extend_from_slice(&l);
        }
        assert!(out[..d].iter().all(|&v| v == 0.0));
        assert_eq!(&out[d..], &input[..input.len() - d]);
        // Over the ceiling, swept: nothing leaves above it.
        let ceiling = 0.5f32;
        let mut all = Vec::new();
        for b in 0..300 {
            let mut l: Vec<f32> = (0..64).map(|i| 4.0 * quiet(64 * b + i)).collect();
            lim.process_channels(&mut [&mut l], Some(ceiling), [0, 48, 240, 120][b % 4]);
            all.extend_from_slice(&l);
        }
        assert!(all.iter().all(|v| v.abs() <= ceiling * (1.0 + 1e-6)));
    }

    /// Under a fixed delay the look-ahead's ramp is where it would be
    /// without: it starts L samples before a peak and reaches the peak's
    /// need at the peak, the ramp's steps no steeper than 1/(L + 1).
    #[test]
    fn a_fixed_delay_keeps_the_ramp_before_the_peak() {
        let sr = 48_000.0;
        let mut lim = Limiter::new(sr);
        let d = lim.max_lookahead();
        lim.set_fixed_delay(Some(d));
        let ahead = 96;
        let mut x = vec![0.1f32; 6000];
        x[3000] = 4.0;
        let mut out = x.clone();
        for c in out.chunks_mut(64) {
            lim.process_channels(&mut [c], Some(1.0), ahead);
        }
        let gain: Vec<f32> = (0..x.len() - d).map(|k| out[k + d] / x[k]).collect();
        let first = gain.iter().position(|&g| g < 1.0 - 1e-6).unwrap();
        assert_eq!(first, 3000 - ahead);
        assert!((gain[3000] - 0.25).abs() < 1e-6, "{}", gain[3000]);
        let steepest = gain[first - 1..=3000].windows(2).map(|w| w[0] - w[1]).fold(0.0f32, f32::max);
        assert!(steepest <= 0.75 / (ahead + 1) as f32 + 1e-5, "{steepest}");
    }

    /// Under a fixed delay the settings travel with the delayed sound: with
    /// no look-ahead, the compensated output (D samples on) is the one
    /// without a fixed delay, sample for sample, through a switch on, a
    /// ceiling change and a switch off at their frames (review of #110,
    /// remark 30).
    #[test]
    fn under_a_fixed_delay_the_settings_land_at_their_frames() {
        let sr = 48_000.0;
        let tone = |k: usize| 0.9 * (2.0 * std::f32::consts::PI * 330.0 * k as f32 / sr as f32).sin();
        let settings = |b: usize| match b {
            0..32 => None,
            32..47 => Some(0.5),
            47..62 => Some(0.3),
            _ => None,
        };
        let run = |fixed: Option<usize>| {
            let mut lim = Limiter::new(sr);
            lim.set_fixed_delay(fixed);
            let mut out = Vec::new();
            for b in 0..100 {
                let mut l: Vec<f32> = (0..64).map(|i| tone(64 * b + i)).collect();
                lim.process_channels(&mut [&mut l], settings(b), 0);
                out.extend_from_slice(&l);
            }
            out
        };
        let plain = run(None);
        let d = Limiter::new(sr).max_lookahead();
        let fixed = run(Some(d));
        assert_eq!(&fixed[d..], &plain[..plain.len() - d]);
    }

    /// Under a fixed delay a look-ahead change asked at a frame leaves the
    /// samples before it as they were: a peak already passed keeps its
    /// attack (review of #110, remark 30).
    #[test]
    fn under_a_fixed_delay_a_look_ahead_change_spares_what_came_before() {
        let sr = 48_000.0;
        let d = Limiter::new(sr).max_lookahead();
        let mut x = vec![0.1f32; 64 * 80];
        x[64 * 40 - 50] = 4.0;
        let run = |change: bool| {
            let mut lim = Limiter::new(sr);
            lim.set_fixed_delay(Some(d));
            let mut out = x.clone();
            for (b, c) in out.chunks_mut(64).enumerate() {
                let ahead = if change && b >= 40 { 200 } else { 0 };
                lim.process_channels(&mut [c], Some(1.0), ahead);
            }
            out
        };
        let (same, changed) = (run(false), run(true));
        // Compensated, everything before frame 64·40 is untouched.
        assert_eq!(&changed[..64 * 40 + d], &same[..64 * 40 + d]);
        assert_ne!(&changed[64 * 40 + d..], &same[64 * 40 + d..]);
    }

    /// A fixed delay shorter than the look-ahead in force clamps it
    /// (review of #110, remark 31).
    #[test]
    fn a_shorter_fixed_delay_clamps_the_look_ahead() {
        let mut lim = Limiter::new(48_000.0);
        let mut x = vec![0.5f32; 256];
        lim.process_channels(&mut [&mut x], Some(1.0), 96);
        lim.set_fixed_delay(Some(48));
        let mut x = vec![2.0f32; 256];
        lim.process_channels(&mut [&mut x], Some(1.0), 96);
        assert_eq!(lim.latency(), 48);
        assert!(x.iter().all(|v| v.abs() <= 1.0 + 1e-6));
    }

    /// A loud chord-like signal, peaks well over 0.5.
    fn loud(sr: f64, n: usize) -> Vec<f32> {
        (0..n)
            .map(|k| {
                let t = k as f32 / sr as f32;
                0.6 * (std::f32::consts::TAU * 220.0 * t).sin() + 0.5 * (std::f32::consts::TAU * 277.0 * t).sin()
            })
            .collect()
    }

    /// Runs `x` in blocks of `step` samples, `settings(frame)` giving the
    /// ceiling and look-ahead asked at each block's first frame.
    fn run(lim: &mut Limiter, x: &[f32], step: usize, settings: impl Fn(usize) -> (Option<f32>, usize)) -> Vec<f32> {
        let mut out = x.to_vec();
        for (b, c) in out.chunks_mut(step).enumerate() {
            let (ceiling, ahead) = settings(b * step);
            lim.process_channels(&mut [c], ceiling, ahead);
        }
        out
    }

    /// Under a fixed delay, a look-ahead changed at every sample from frame
    /// f on (as dense as automation gets): the compensated output before f
    /// is untouched; the queue never applies a change early (review of
    /// #110, remark 30).
    #[test]
    fn under_a_fixed_delay_dense_automation_waits_for_its_frames() {
        let sr = 48_000.0;
        let d = Limiter::new(sr).max_lookahead();
        let x = loud(sr, 8192);
        let f = 2048;
        let fixed = || {
            let mut l = Limiter::new(sr);
            l.set_fixed_delay(Some(d));
            l
        };
        let plain = run(&mut fixed(), &x, 1, |_| (Some(0.5), 0));
        let ramp = run(&mut fixed(), &x, 1, |k| (Some(0.5), if k < f { 0 } else { (k - f) % (d + 1) }));
        assert_eq!(&ramp[..f + d], &plain[..f + d]);
        assert_ne!(&ramp[f + d..], &plain[f + d..]);
        // A ceiling ramp, a step every two samples: before f untouched, from
        // f each sample under its own frame's ceiling.
        let ceiling = |k: usize| if k < f { 0.9 } else { 0.9 - 0.4 * ((k - f) as f32 / 256.0).min(1.0) };
        let stepped = run(&mut fixed(), &x, 2, |k| (Some(ceiling(k)), 0));
        let flat = run(&mut fixed(), &x, 2, |_| (Some(0.9), 0));
        assert_eq!(&stepped[..f + d], &flat[..f + d]);
        for k in f..x.len() - d {
            let frame = k - k % 2;
            assert!(stepped[k + d].abs() <= ceiling(frame) * (1.0 + 1e-6), "frame {k}");
        }
    }

    /// Playing (the delay follows the look-ahead L), a ceiling lowered at
    /// frame f: samples of frames before f leave under their own ceiling;
    /// the look-ahead's ramp starts L frames before f, as for a peak, so
    /// nothing before f − L changes and from f on each sample keeps the new
    /// ceiling (review of #110, remark 30).
    #[test]
    fn a_ceiling_change_is_seen_coming_like_a_peak() {
        let sr = 48_000.0;
        let x = loud(sr, 8192);
        let (f, l) = (2048, 96);
        let plain = run(&mut Limiter::new(sr), &x, 64, |_| (Some(1.0), l));
        let lowered = run(&mut Limiter::new(sr), &x, 64, |k| (Some(if k < f { 1.0 } else { 0.5 }), l));
        // Compensated by L.
        assert_eq!(&lowered[..f], &plain[..f]);
        for k in f - l..f {
            assert!(lowered[k + l].abs() <= plain[k + l].abs() + 1e-6, "frame {k}");
        }
        assert!(lowered[f + l..].iter().all(|v| v.abs() <= 0.5 * (1.0 + 1e-6)));
    }

    /// Switched on during a loud passage with a look-ahead: the new delay
    /// replays samples that came in while off; they too leave under the
    /// ceiling, crossfade included (review of #110, remark 32).
    #[test]
    fn switched_on_the_replayed_samples_stay_under_the_ceiling() {
        let sr = 48_000.0;
        let x: Vec<f32> = loud(sr, 8192).iter().map(|v| 10.0 * v).collect();
        let c = 10f32.powf(-1.0 / 20.0);
        let mut lim = Limiter::new(sr);
        let l = lim.max_lookahead();
        let out = run(&mut lim, &x, 64, |k| (if k < 1024 { None } else { Some(c) }, l));
        assert_eq!(&out[..1024], &x[..1024]);
        let worst = out[1024..].iter().fold(0.0f32, |m, v| m.max(v.abs()));
        assert!(worst <= c * (1.0 + 1e-6), "{worst}");
    }

    /// Reset with settings changes pending (fixed delay) or a crossfade
    /// and a release under way (delay following the look-ahead): from then
    /// on the output is that of a fresh limiter given the settings in force,
    /// sample for sample (review of #110, remark 36).
    #[test]
    fn a_reset_starts_as_a_fresh_limiter_with_the_settings_in_force() {
        let sr = 48_000.0;
        let x: Vec<f32> = loud(sr, 4096).iter().map(|v| 4.0 * v).collect();
        let c = Some(10f32.powf(-1.0 / 20.0));
        for fixed in [false, true] {
            let make = || {
                let mut l = Limiter::new(sr);
                if fixed {
                    l.set_fixed_delay(Some(l.max_lookahead()));
                }
                l
            };
            let mut lim = make();
            let max = lim.max_lookahead();
            // Loud, 5 ms of look-ahead, then 0 asked 64 frames before the
            // reset: pending under the fixed delay, crossfading otherwise.
            run(&mut lim, &x[..2048], 64, |k| (c, if k < 1984 { max } else { 0 }));
            lim.reset_to(c, 0);
            let after = run(&mut lim, &x, 64, |_| (c, 0));
            let fresh = run(&mut make(), &x, 64, |_| (c, 0));
            assert_eq!(after, fresh, "fixed {fixed}");
            // Switched off just before: comes back as a fresh limiter off.
            let mut lim = make();
            run(&mut lim, &x[..2048], 64, |k| (if k < 1984 { c } else { None }, max));
            lim.reset_to(None, max);
            let after = run(&mut lim, &x, 64, |_| (None, max));
            let fresh = run(&mut make(), &x, 64, |_| (None, max));
            assert_eq!(after, fresh, "fixed {fixed}, off");
        }
    }
}
