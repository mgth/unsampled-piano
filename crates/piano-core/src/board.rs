//! The soundboard as one multi-input, multi-output modal bank.
//!
//! Inputs: the bridge force of each of the [`REGIONS`] bridge regions.
//! Outputs: the pressure at the two microphones, at [`PROBES`] points around
//! the piano (what the room takes, [`probe_points`]), and the bridge velocity
//! at each region point (its time derivative drives the strings
//! sympathetically: a moving end forces string mode k with −(μL/kπ)·ü).
//! Each board mode n is a complex one-pole driven by Σ_r Φ_n(x_r)·T·F_r and
//! read through complex weights: radiation for the mics, Φ_n(x_p) for the
//! velocity at point p (exact at all frequencies, unlike iω_n·Φ_n for the
//! acceleration, which only holds near each mode's resonance). One bank
//! replaces one bank per region.

// Dense per-lane numeric code reads better with explicit indices.
#![allow(clippy::needless_range_loop)]

use crate::modal::{Isa, LANES};
use crate::simd::V16;
#[cfg(target_arch = "x86_64")]
use crate::simd;

pub const REGIONS: usize = 16;
/// Inputs of the bank that takes a force per key ([`LowDrive`]).
pub const KEYS: usize = 88;
/// That bank's inputs: each key's force, then each key's rocking moment
/// (`SoundboardParams::bridge_rocking`, [`LowDrive::rock_input`]).
pub const LOW_INPUTS: usize = 2 * KEYS;
/// Mic output slots ([`crate::mics::MAX_MICS`]): a bank computes those of
/// the set-up's microphones only.
pub const MICS: usize = crate::mics::MAX_MICS;
/// Points around the piano whose pressure feeds the room (after the mics).
pub const PROBES: usize = 4;
/// Index of the first bridge-velocity output (region r at `BRIDGE + r`).
pub const BRIDGE: usize = MICS + PROBES;
/// Outputs: the mics, the probes, then the bridge velocity at each region
/// point.
pub const OUTPUTS: usize = BRIDGE + REGIONS;

/// Distance (m) of the probes from the board's centre.
pub const PROBE_DISTANCE: f64 = 3.0;

/// The probes hear the board's modes below this frequency (Hz); above,
/// each takes the mics' estimate of the source as before (the room's
/// walls absorb those more, and the probes' radiation integral is the
/// costliest part of the instrument's build: 263 of 2104 modes on a 2 m
/// grand).
pub const PROBES_BELOW: f64 = 3000.0;

/// The probes, in board coordinates (m): [`PROBE_DISTANCE`] from the board's
/// centre in four directions. A grand: up through the lid's opening, up on
/// the spine's side (under the lid), towards the tail, and below. An upright
/// against its wall: in front, up and down, to either side (nothing behind).
/// The room hears the piano in every direction: their powers add in its
/// diffuse field, where two microphones close to the board would bring the
/// interference of their own few points (docs/room_feed.md).
pub fn probe_points(p: &crate::soundboard::SoundboardParams) -> [[f64; 3]; PROBES] {
    let dirs: [[f64; 3]; PROBES] = if p.vertical && p.wall_distance > 0.0 {
        [[0.8, 0.0, 0.6], [-0.8, 0.0, 0.6], [0.0, 0.6, 0.8], [0.0, -0.6, 0.8]]
    } else {
        [[0.0, -0.6, 0.8], [0.0, 0.6, 0.8], [0.8, 0.0, 0.6], [0.0, 0.0, -1.0]]
    };
    dirs.map(|d| [0.5 * p.a + PROBE_DISTANCE * d[0], 0.5 * p.b + PROBE_DISTANCE * d[1], PROBE_DISTANCE * d[2]])
}

/// One board mode, in physical units.
#[derive(Clone, Copy, Debug)]
pub struct BoardMode<const R: usize = REGIONS> {
    pub freq_hz: f64,
    pub sigma: f64,
    /// The damped strings' share of `sigma` (1/s), which the dampers'
    /// engagement scales while playing ([`BoardBank::set_load`]).
    pub load: f64,
    /// Input gain from each region (Φ_n(x_r)·T).
    pub inputs: [f64; R],
    /// Complex output weights: mics, then region displacements.
    pub outputs: [(f64, f64); OUTPUTS],
}

/// 16 modes: their poles, states and input gains (the output weights are
/// apart, [`BoardPart::w`], read in the order the kernel goes through them).
#[derive(Clone, Copy)]
#[repr(C, align(64))]
struct Chunk<const R: usize> {
    pr: [f32; LANES],
    pi: [f32; LANES],
    zr: [f32; LANES],
    zi: [f32; LANES],
    phi: [[f32; LANES]; R],
}

impl<const R: usize> Default for Chunk<R> {
    fn default() -> Self {
        Self { pr: [0.0; LANES], pi: [0.0; LANES], zr: [0.0; LANES], zi: [0.0; LANES], phi: [[0.0; LANES]; R] }
    }
}

/// 16 lanes of a complex number (re, im), on two cache lines of their own:
/// one chunk's weight on one output, or its state at one sample.
#[derive(Clone, Copy)]
#[repr(C, align(64))]
struct Pair([[f32; LANES]; 2]);

/// 16 lanes on a cache line of their own (a 16-lane load never straddles
/// two).
#[derive(Clone, Copy)]
#[repr(C, align(64))]
struct Line([f32; LANES]);

type W = Pair;
type Hist = Pair;

/// The modes are split in this many parts, computed one after the other or
/// on several threads ([`BoardBank::split`]): the same result either way.
pub const PARTS: usize = 2;

/// One part of a bank's modes, with its own working memory.
pub struct BoardPart<const R: usize = REGIONS> {
    chunks: Vec<Chunk<R>>,
    /// Weights on the bank's computed outputs (`BoardBank::outs`, j-th at
    /// `j·chunks + c` for chunk c of the part), then on its extra outputs
    /// (`ex_w[e·ex_chunks + c]`, the part's first `ex_chunks` chunks only).
    w: Vec<W>,
    n_w: usize,
    ex_w: Vec<W>,
    ex_chunks: usize,
    /// Index of the first chunk in the bank.
    c0: usize,
    /// Per output and sample: lane sums over the part's chunks, index
    /// `j·lane_stride(max_block) + t` for the j-th computed output (extra
    /// output e at `j = n_w + e`).
    lanes: Vec<Line>,
    /// State history of one block of chunks over one time segment, index
    /// `chunk·segment + t` ([`HIST`]).
    hist: Vec<Hist>,
    isa: Isa,
}

pub struct BoardBank<const R: usize = REGIONS> {
    parts: [BoardPart<R>; PARTS],
    n_modes: usize,
    /// Summed outputs, index `output·max_block + t`.
    sums: Vec<f32>,
    /// Direct feedthrough of one output over the block.
    feed: Vec<f32>,
    max_block: usize,
    /// This block: its length, the regions with input, outputs computed.
    block_len: usize,
    active: [usize; R],
    na: usize,
    no: usize,
    n_ex: usize,
    /// Microphones the modes radiate to (the first `n_mics` slots), and the
    /// outputs computed: those mics, then the probes and bridge velocities.
    n_mics: usize,
    /// Mic slots the sleep estimate reads: 0, stride, 2·stride… (the
    /// first microphone's delay zones and case slot); usize::MAX: slot 0.
    sleep_stride: usize,
    outs: Vec<usize>,
    /// Inputs transposed per sample, only the active regions.
    xin: Vec<[f32; R]>,
    /// The same per active region, `xt[a·max_block + t]`.
    xt: Vec<f32>,
    /// Direct feedthrough correcting impulse invariance (index output, region):
    /// a force impulse makes the velocity jump; the sampled response counts
    /// the jump fully at n = 0 instead of half.
    direct: [[f32; R]; OUTPUTS],
    /// Extra outputs computed on the first `extra_chunks` chunks only (the
    /// low modes; their weights in the parts, [`BoardPart::ex_w`]).
    /// They carry no direct term: meant for displacement-like outputs,
    /// which do not jump on an impulse.
    n_extra: usize,
    extra_chunks: usize,
    isa: Isa,
    /// fs², for [`Self::energy`].
    fs2: f32,
    /// Per mode: damping without the strings' load, the load (1/s), and
    /// cos/sin of ω·T, to move the poles with the dampers; sample period;
    /// the load scale the poles hold.
    poles: Vec<(f64, f64, f64, f64)>,
    t: f64,
    load_scale: f64,
    /// The probes' sums of the last block (with the bridge velocities).
    probe_out: [Vec<f32>; PROBES],
}

impl<const R: usize> BoardBank<R> {
    pub fn new(sample_rate: f64, modes: &[BoardMode<R>], max_block: usize) -> Self {
        Self::with_extra(sample_rate, modes, &[], max_block)
    }

    /// Bank with extra outputs: `extra[i]` holds the complex weights of mode
    /// `i` on each extra output (all the same length); modes past
    /// `extra.len()` do not contribute to them.
    pub fn with_extra(sample_rate: f64, modes: &[BoardMode<R>], extra: &[Vec<(f64, f64)>], max_block: usize) -> Self {
        let t = 1.0 / sample_rate;
        let n_extra = extra.first().map_or(0, |e| e.len());
        assert!(n_extra <= 64, "at most 64 extra outputs");
        let extra_chunks = if n_extra == 0 { 0 } else { extra.len().min(modes.len()).div_ceil(LANES) };
        let mut extra_w = vec![Pair([[0.0f32; LANES]; 2]); extra_chunks * n_extra];
        for (i, ws) in extra.iter().take(modes.len()).enumerate() {
            for (e, w) in ws.iter().enumerate() {
                let cell = &mut extra_w[(i / LANES) * n_extra + e];
                cell.0[0][i % LANES] = w.0 as f32;
                cell.0[1][i % LANES] = w.1 as f32;
            }
        }
        let n_chunks = modes.len().div_ceil(LANES);
        let mut chunks = vec![Chunk::<R>::default(); n_chunks];
        let isa = Isa::detect();
        // The mics the modes radiate to: up to the last slot with a weight.
        let n_mics = (0..MICS).rev().find(|&o| modes.iter().any(|m| m.outputs[o] != (0.0, 0.0))).map_or(0, |o| o + 1);
        let outs: Vec<usize> = (0..n_mics).chain(MICS..OUTPUTS).collect();
        let n_w = outs.len();
        let mut w = vec![Pair([[0.0f32; LANES]; 2]); n_chunks * n_w];
        let mut direct = [[0.0f64; R]; OUTPUTS];
        for m in modes {
            for (o, row) in direct.iter_mut().enumerate() {
                for (r, d) in row.iter_mut().enumerate() {
                    *d -= 0.5 * m.outputs[o].0 * m.inputs[r];
                }
            }
        }
        for (i, m) in modes.iter().enumerate() {
            let c = &mut chunks[i / LANES];
            let l = i % LANES;
            let r = (-m.sigma * t).exp();
            let (s, co) = (std::f64::consts::TAU * m.freq_hz * t).sin_cos();
            c.pr[l] = (r * co) as f32;
            c.pi[l] = (r * s) as f32;
            for (k, g) in m.inputs.iter().enumerate() {
                c.phi[k][l] = *g as f32;
            }
            for (j, &o) in outs.iter().enumerate() {
                let cell = &mut w[(i / LANES) * n_w + j];
                cell.0[0][l] = m.outputs[o].0 as f32;
                cell.0[1][l] = m.outputs[o].1 as f32;
            }
        }
        // Low modes first: the extra outputs live in the first part.
        let half = chunks.len().div_ceil(PARTS);
        let mut rest = chunks;
        let parts = std::array::from_fn(|p| {
            let tail = rest.split_off(half.min(rest.len()));
            let chunks = std::mem::replace(&mut rest, tail);
            let (c0, n) = (p * half, chunks.len());
            let ex = extra_chunks.saturating_sub(c0).min(n);
            // Output by output, the part's chunks in order: each output's
            // weights are one stream as the kernel goes through the chunks.
            let by_output = |src: &[W], outs: usize, n: usize| -> Vec<W> {
                (0..outs).flat_map(|j| (0..n).map(move |c| src[(c0 + c) * outs + j])).collect()
            };
            BoardPart {
                chunks,
                w: by_output(&w, n_w, n),
                n_w,
                ex_w: by_output(&extra_w, n_extra, ex),
                ex_chunks: ex,
                c0,
                lanes: vec![Line([0.0; LANES]); (n_w + n_extra) * lane_stride(max_block)],
                hist: vec![Pair([[0.0; LANES]; 2]); HIST],
                isa,
            }
        });
        Self {
            parts,
            n_modes: modes.len(),
            sums: vec![0.0; (OUTPUTS + n_extra) * max_block],
            feed: vec![0.0; max_block],
            max_block,
            block_len: 0,
            active: [0; R],
            na: 0,
            no: 0,
            n_ex: 0,
            n_mics,
            sleep_stride: usize::MAX,
            outs,
            xin: vec![[0.0; R]; max_block],
            xt: vec![0.0; R * max_block],
            direct: direct.map(|row| row.map(|d| d as f32)),
            n_extra,
            extra_chunks,
            isa,
            fs2: (sample_rate * sample_rate) as f32,
            poles: modes
                .iter()
                .map(|m| {
                    let (s, c) = (std::f64::consts::TAU * m.freq_hz * t).sin_cos();
                    (m.sigma - m.load, m.load, c, s)
                })
                .collect(),
            t,
            load_scale: 1.0,
            probe_out: std::array::from_fn(|_| vec![0.0; max_block]),
        }
    }

    /// The pressure (acceleration weights, like the mics) at the
    /// [`probe_points`] over the last block, when it computed the bridge
    /// velocities; zeros otherwise.
    pub fn probes(&self) -> [&[f32]; PROBES] {
        std::array::from_fn(|k| &self.probe_out[k][..self.block_len])
    }

    /// Scales the damped strings' load on every mode: 1 with every damper
    /// on its strings (as built), 0 with all of them lifted.
    pub fn set_load(&mut self, scale: f64) {
        if scale == self.load_scale {
            return;
        }
        self.load_scale = scale;
        for part in &mut self.parts {
            for (j, c) in part.chunks.iter_mut().enumerate() {
                for l in 0..LANES {
                    let Some(&(own, load, co, s)) = self.poles.get((part.c0 + j) * LANES + l) else { break };
                    if load == 0.0 {
                        continue;
                    }
                    let r = (-(own + scale * load) * self.t).exp();
                    c.pr[l] = (r * co) as f32;
                    c.pi[l] = (r * s) as f32;
                }
            }
        }
    }

    pub fn len(&self) -> usize {
        self.n_modes
    }

    pub fn extra_outputs(&self) -> usize {
        self.n_extra
    }

    /// Panics on an ISA this CPU does not have ([`Isa::available`]).
    pub fn set_isa(&mut self, isa: Isa) {
        assert!(Isa::available().contains(&isa), "{isa:?} is not available on this CPU");
        self.isa = isa;
        for p in &mut self.parts {
            p.isa = isa;
        }
    }

    pub fn is_empty(&self) -> bool {
        self.n_modes == 0
    }

    /// Output-weighted energy at the mics, to let the board sleep. The mic
    /// weights are acceleration weights ([`to_acceleration_weights`]): the
    /// differentiator's gain |1 − p|·fs at each mode restores the pressure.
    pub fn energy(&self) -> f32 {
        // No microphone hears the bank: nothing to stay awake for (the first
        // output computed is then a probe, not a mic slot).
        if self.n_mics == 0 {
            return 0.0;
        }
        let mut e = 0.0;
        let more = (self.sleep_stride..self.n_mics).step_by(self.sleep_stride.max(1));
        // Mic slot o is the o-th output computed.
        for p in &self.parts {
            let n = p.chunks.len();
            for (ci, c) in p.chunks.iter().enumerate() {
                let ws = |o: usize| &p.w[o * n + ci].0;
                for l in 0..LANES {
                    let mut w = ws(0)[0][l] * ws(0)[0][l] + ws(0)[1][l] * ws(0)[1][l];
                    for o in more.clone() {
                        w += ws(o)[0][l] * ws(o)[0][l] + ws(o)[1][l] * ws(o)[1][l];
                    }
                    let d = (1.0 - c.pr[l]) * (1.0 - c.pr[l]) + c.pi[l] * c.pi[l];
                    e += w * d * (c.zr[l] * c.zr[l] + c.zi[l] * c.zi[l]);
                }
            }
        }
        e * self.fs2
    }

    /// With the radiation split ([`Zones`]): the sleep estimate reads all
    /// the first microphone's slots, `mics` apart (its zone 0 may hold no
    /// path at all, when the board lies far from it).
    pub fn set_zones(&mut self, zones: &Zones) {
        self.sleep_stride = zones.mics;
    }

    /// Modulus of each mode's state, in the order of the modes given, into
    /// `out` (as many as fit); returns how many were written.
    pub fn amplitudes(&self, out: &mut [f32]) -> usize {
        let n = self.n_modes.min(out.len());
        for part in &self.parts {
            // Only the chunks holding the modes asked for.
            let used = n.div_ceil(LANES).saturating_sub(part.c0).min(part.chunks.len());
            for (ci, c) in part.chunks[..used].iter().enumerate() {
                for l in 0..LANES {
                    let i = (part.c0 + ci) * LANES + l;
                    if i < n {
                        out[i] = c.zr[l].hypot(c.zi[l]);
                    }
                }
            }
        }
        n
    }

    /// Advances by `len` samples. `inputs[r][..len]` are the region forces;
    /// the outputs are *added* to `mics[o][..len]` and, when given,
    /// `disp[r][..len]` (bridge velocity at the region points) and
    /// `extra[e][..len]`.
    pub fn process(
        &mut self,
        inputs: &[Vec<f32>],
        len: usize,
        mics: &mut [&mut [f32]],
        disp: Option<&mut [Vec<f32>]>,
        extra: Option<&mut [Vec<f32>]>,
    ) {
        self.prepare(inputs, len, disp.is_some(), extra.is_some());
        let (job, parts) = self.split();
        for part in parts {
            part.run(&job);
        }
        self.finish(mics, disp, extra);
    }

    /// [`Self::process`] in three steps, to run the parts in parallel:
    /// `prepare`, then [`BoardPart::run`] on each part of [`Self::split`],
    /// then `finish`.
    pub fn prepare(&mut self, inputs: &[Vec<f32>], len: usize, disp: bool, extra: bool) {
        assert!(len <= self.max_block && inputs.len() == R);
        // Only regions with input this block take part in the projection.
        self.na = 0;
        for (r, x) in inputs.iter().enumerate() {
            // Without an early exit: vectorises (most of the keys' inputs are
            // silent and read to the end anyway).
            if x[..len].iter().fold(false, |a, &v| a | (v != 0.0)) {
                self.active[self.na] = r;
                self.na += 1;
            }
        }
        for (t, xi) in self.xin[..len].iter_mut().enumerate() {
            for (a, &r) in self.active[..self.na].iter().enumerate() {
                xi[a] = inputs[r][t];
            }
        }
        for (a, &r) in self.active[..self.na].iter().enumerate() {
            self.xt[a * self.max_block..a * self.max_block + len].copy_from_slice(&inputs[r][..len]);
        }
        // Outputs computed: the mics, the probes and the bridge velocities
        // when asked for (then the extra outputs).
        self.block_len = len;
        self.no = if disp { self.outs.len() } else { self.n_mics };
        self.n_ex = if extra { self.n_extra } else { 0 };
    }

    /// The block's work, shared by the parts, and the parts.
    pub fn split(&mut self) -> (BoardJob<'_, R>, &mut [BoardPart<R>; PARTS]) {
        let job = BoardJob {
            xin: &self.xin[..self.block_len],
            act: &self.active[..self.na],
            ls: lane_stride(self.max_block),
            len: self.block_len,
            no: self.no,
            n_ex: self.n_ex,
        };
        (job, &mut self.parts)
    }

    /// Adds the outputs of the parts, run since [`Self::prepare`].
    pub fn finish(&mut self, mics: &mut [&mut [f32]], disp: Option<&mut [Vec<f32>]>, extra: Option<&mut [Vec<f32>]>) {
        // The same code compiled for each ISA (its plain multiplies and adds
        // in the same order: the same result).
        match self.isa {
            Isa::Generic => self.finish_with(mics, disp, extra),
            // SAFETY: only selectable when detected.
            #[cfg(target_arch = "x86_64")]
            Isa::Avx2 => unsafe { self.finish_avx2(mics, disp, extra) },
            #[cfg(target_arch = "x86_64")]
            Isa::Avx512 => unsafe { self.finish_avx512(mics, disp, extra) },
        }
    }

    #[cfg(target_arch = "x86_64")]
    #[target_feature(enable = "avx2")]
    fn finish_avx2(&mut self, mics: &mut [&mut [f32]], disp: Option<&mut [Vec<f32>]>, extra: Option<&mut [Vec<f32>]>) {
        self.finish_with(mics, disp, extra)
    }

    #[cfg(target_arch = "x86_64")]
    #[target_feature(enable = "avx512f")]
    fn finish_avx512(&mut self, mics: &mut [&mut [f32]], disp: Option<&mut [Vec<f32>]>, extra: Option<&mut [Vec<f32>]>) {
        self.finish_with(mics, disp, extra)
    }

    #[inline(always)]
    fn finish_with(&mut self, mics: &mut [&mut [f32]], disp: Option<&mut [Vec<f32>]>, extra: Option<&mut [Vec<f32>]>) {
        let (mb, len) = (self.max_block, self.block_len);
        // Computed output j (its lane sums' row in the parts) and the
        // output it is.
        let n_w = self.outs.len();
        let outs = self.outs[..self.no].iter().copied().enumerate().chain((0..self.n_ex).map(|e| (n_w + e, OUTPUTS + e)));
        // Lane by lane over the parts in order, then the lanes as a tree.
        for (j, o) in outs {
            for t in 0..len {
                let mut a = [0.0f32; LANES];
                for p in self.parts.iter().filter(|p| !p.chunks.is_empty() && (o < OUTPUTS || p.c0 < self.extra_chunks)) {
                    let l = &p.lanes[j * lane_stride(mb) + t].0;
                    for k in 0..LANES {
                        a[k] += l[k];
                    }
                }
                self.sums[o * mb + t] = hsum(&a);
            }
        }
        let act = &self.active[..self.na];
        // Output plus direct feedthrough Σ_k direct·x_k (k in order, for
        // every sample at once: vectorises).
        let (xt, direct, sums, feed) = (&self.xt, &self.direct, &self.sums, &mut self.feed[..len]);
        let mut add = |o: usize, out: &mut [f32]| {
            feed.fill(0.0);
            for (k, &r) in act.iter().enumerate() {
                let d = direct[o][r];
                for (f, x) in feed.iter_mut().zip(&xt[k * mb..]) {
                    *f += d * x;
                }
            }
            for ((y, s), f) in out[..len].iter_mut().zip(&sums[o * mb..]).zip(feed.iter()) {
                *y += s + f;
            }
        };
        for (o, m) in mics.iter_mut().enumerate().take(self.n_mics) {
            add(o, m);
        }
        let probes = self.no > self.n_mics;
        for (k, out) in self.probe_out.iter_mut().enumerate() {
            out[..len].fill(0.0);
            if probes {
                add(MICS + k, out);
            }
        }
        if let Some(disp) = disp {
            for (r, d) in disp.iter_mut().enumerate() {
                add(BRIDGE + r, d);
            }
        }
        if let Some(extra) = extra {
            for (e, out) in extra.iter_mut().take(self.n_extra).enumerate() {
                for (x, s) in out[..len].iter_mut().zip(&self.sums[(OUTPUTS + e) * mb..]) {
                    *x += s;
                }
            }
        }
    }
}

impl<const R: usize> BoardPart<R> {
    /// Advances this part's modes over the block and computes its lane sums.
    pub fn run(&mut self, job: &BoardJob<R>) {
        // Per ISA (see `kernel`): recursion chunks interleaved G, output
        // tile OT × TT, block B chunks, segment S samples, drive U samples at
        // a time, recursion with its drive inline up to IN inputs.
        match self.isa {
            // aarch64: NEON is the baseline (32 registers: three outputs a tile).
            #[cfg(target_arch = "aarch64")]
            Isa::Generic => kernel::<crate::simd::arm::N, R, 1, 3, 1, BLOCK, SEGMENT, 2, 4>(job, self),
            #[cfg(not(target_arch = "aarch64"))]
            Isa::Generic => kernel::<[f32; LANES], R, 1, 2, 1, BLOCK, SEGMENT, 2, 4>(job, self),
            // SAFETY: only selectable when detected.
            #[cfg(target_arch = "x86_64")]
            Isa::Avx2 => unsafe { kernel_avx2(job, self) },
            #[cfg(target_arch = "x86_64")]
            Isa::Avx512 => unsafe { kernel_avx512(job, self) },
        }
    }
}

/// Lane sums per output in the parts: an odd number of cache lines apart,
/// so that one sample of every output does not fall in one set of the
/// cache (`max_block` lines apart, a multiple of 4 KB, they all would).
fn lane_stride(max_block: usize) -> usize {
    max_block | 1
}

/// What one [`BoardBank::process`] computes, shared by the parts.
pub struct BoardJob<'a, const R: usize = REGIONS> {
    xin: &'a [[f32; R]],
    act: &'a [usize],
    /// Stride of the parts' lane sums, per output.
    ls: usize,
    len: usize,
    /// Outputs computed: the first `no` of the bank's `outs`, and the first
    /// `n_ex` extra outputs.
    no: usize,
    n_ex: usize,
}

/// Chunks per block and samples per time segment of the kernel. What one
/// block works on over one segment: its state history (16·8·128 B = 16 KB,
/// written by the recursion, read by every output tile), the weights of one
/// output tile (OT·16·128 B, read once per tile of samples) and that tile's
/// lane sums (OT·8·64 B): 20–24 KB, within a 32 KB L1d with room for the
/// weights streaming in; a 48 KB one holds 16 × 16 just as well (no faster
/// on Zen 5). Each (chunk, output) weight comes from L2 once per segment,
/// each output's lane sums once per block.
const BLOCK: usize = 16;
const SEGMENT: usize = 8;

/// History entries a part holds.
const HIST: usize = BLOCK * SEGMENT;

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
fn kernel_avx2<const R: usize>(job: &BoardJob<R>, part: &mut BoardPart<R>) {
    // 16 registers of 8 lanes: one output × four samples a tile.
    kernel::<simd::x86::Y, R, 2, 1, 4, BLOCK, SEGMENT, 4, 0>(job, part)
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx512f")]
fn kernel_avx512<const R: usize>(job: &BoardJob<R>, part: &mut BoardPart<R>) {
    // 32 registers: 3 × 4 lane sums, 8 states and 2 weights a tile (4 × 4
    // is no faster).
    kernel::<simd::x86::Z, R, 4, 3, 4, BLOCK, SEGMENT, 8, 4>(job, part)
}

/// Sum of the lanes as a tree (independent adds, not a serial chain).
#[inline(always)]
fn hsum(a: &[f32; LANES]) -> f32 {
    let mut v = *a;
    let mut w = LANES / 2;
    while w > 0 {
        for l in 0..w {
            v[l] += v[l + w];
        }
        w /= 2;
    }
    v[0]
}

/// Per time segment of `S` samples, per block of `B` chunks: their recursion
/// over the segment (states kept in `hist`, [`recurse`]), then the outputs,
/// `OT` outputs × `TT` samples at a time with their lane sums in registers
/// across the block's chunks ([`outputs`]). Each output sums its chunks in
/// order, lane by lane, then its lanes as a tree: the same result for any
/// G, OT, TT, B, S, U, IN or ISA.
#[inline(always)]
fn kernel<V: V16, const R: usize, const G: usize, const OT: usize, const TT: usize, const B: usize, const S: usize, const U: usize, const IN: usize>(
    job: &BoardJob<R>,
    part: &mut BoardPart<R>,
) {
    let BoardPart { chunks, w, n_w, ex_w, ex_chunks, lanes, hist, .. } = part;
    let (n_w, ex_chunks, n_chunks) = (*n_w, *ex_chunks, chunks.len());
    let (ls, len) = (job.ls, job.len);
    let hist = &mut hist[..B * S];
    let mut t0 = 0;
    while t0 < len {
        let sl = S.min(len - t0);
        let xin = &job.xin[t0..t0 + sl];
        for (bi, blk) in chunks.chunks_mut(B).enumerate() {
            let (grps, rest) = blk.as_chunks_mut::<G>();
            for (gi, grp) in grps.iter_mut().enumerate() {
                recurse::<V, R, G, S, U, IN>(grp, xin, job.act, &mut hist[gi * G * S..]);
            }
            for (k, c) in rest.iter_mut().enumerate() {
                recurse::<V, R, 1, S, U, IN>(std::array::from_mut(c), xin, job.act, &mut hist[(grps.len() * G + k) * S..]);
            }
            let (cb, nc) = (bi * B, blk.len());
            let seg = Seg { nc, first: bi == 0, ls, t0, len: sl };
            outputs::<V, OT, TT, S>(seg, job.no, &w[cb..], n_chunks, hist, lanes);
            let n = ex_chunks.saturating_sub(cb).min(nc);
            if n > 0 && job.n_ex > 0 {
                outputs::<V, OT, TT, S>(Seg { nc: n, ..seg }, job.n_ex, &ex_w[cb..], ex_chunks, hist, &mut lanes[n_w * ls..]);
            }
        }
        t0 += sl;
    }
}

/// Advances `G` chunks over the segment's inputs `xin`, states into
/// `hist[g·S + t]`. Each sample's drive is u = Σ_k φ_k·x_k, the active
/// inputs in order from zero. Up to `IN` inputs it is summed in the
/// recursion's loop, the `G` chunks interleaved to hide the recursion's
/// latency; with more, each chunk's drives are summed first, `U` samples
/// at a time (independent sums: no chain of adds to wait on), into
/// `hist[g·S + t].0`, which the recursion then reads and overwrites.
#[inline(always)]
fn recurse<V: V16, const R: usize, const G: usize, const S: usize, const U: usize, const IN: usize>(
    grp: &mut [Chunk<R>; G],
    xin: &[[f32; R]],
    act: &[usize],
    hist: &mut [Hist],
) {
    let inline = act.len() <= IN;
    if !inline {
        for g in 0..G {
            drive::<V, R, U>(&grp[g], xin, act, &mut hist[g * S..g * S + xin.len()]);
        }
    }
    let (mut pr, mut pi, mut zr, mut zi) = ([V::zero(); G], [V::zero(); G], [V::zero(); G], [V::zero(); G]);
    for g in 0..G {
        pr[g] = V::ld(&grp[g].pr);
        pi[g] = V::ld(&grp[g].pi);
        zr[g] = V::ld(&grp[g].zr);
        zi[g] = V::ld(&grp[g].zi);
    }
    if inline {
        for (t, x) in xin.iter().enumerate() {
            let mut u = [V::zero(); G];
            for (k, &r) in act.iter().enumerate() {
                let xs = V::splat(x[k]);
                for g in 0..G {
                    u[g] = u[g].add(V::ld(&grp[g].phi[r]).mul(xs));
                }
            }
            for g in 0..G {
                let r = pr[g].mul(zr[g]).sub(pi[g].mul(zi[g])).add(u[g]);
                let i = pr[g].mul(zi[g]).add(pi[g].mul(zr[g]));
                zr[g] = r;
                zi[g] = i;
                let h = &mut hist[g * S + t];
                r.st(&mut h.0[0]);
                i.st(&mut h.0[1]);
            }
        }
    } else {
        for t in 0..xin.len() {
            for g in 0..G {
                let h = &mut hist[g * S + t];
                let r = pr[g].mul(zr[g]).sub(pi[g].mul(zi[g])).add(V::ld(&h.0[0]));
                let i = pr[g].mul(zi[g]).add(pi[g].mul(zr[g]));
                zr[g] = r;
                zi[g] = i;
                r.st(&mut h.0[0]);
                i.st(&mut h.0[1]);
            }
        }
    }
    for g in 0..G {
        zr[g].st(&mut grp[g].zr);
        zi[g].st(&mut grp[g].zi);
    }
}

/// One chunk's drive over the segment, `hist[t].0 = Σ_k φ_k·x_k(t)`.
#[inline(always)]
fn drive<V: V16, const R: usize, const U: usize>(c: &Chunk<R>, xin: &[[f32; R]], act: &[usize], hist: &mut [Hist]) {
    let (xs, x1) = xin.as_chunks::<U>();
    let (hs, h1) = hist.as_chunks_mut::<U>();
    for (x, h) in xs.iter().zip(hs) {
        let mut u = [V::zero(); U];
        for (k, &r) in act.iter().enumerate() {
            let p = V::ld(&c.phi[r]);
            for i in 0..U {
                u[i] = u[i].add(p.mul(V::splat(x[i][k])));
            }
        }
        for i in 0..U {
            u[i].st(&mut h[i].0[0]);
        }
    }
    for (x, h) in x1.iter().zip(h1) {
        let mut u = V::zero();
        for (k, &r) in act.iter().enumerate() {
            u = u.add(V::ld(&c.phi[r]).mul(V::splat(x[k])));
        }
        u.st(&mut h.0[0]);
    }
}

/// One block over one time segment: its chunks `0..nc`, the lane sums of
/// samples `t0..t0 + len` (starting from zero on the first block).
#[derive(Clone, Copy)]
struct Seg {
    nc: usize,
    first: bool,
    ls: usize,
    t0: usize,
    len: usize,
}

/// `n` outputs over the block's chunks into their lane sums, by tiles:
/// output j of chunk c weighs `w[j·os + c]`, its lane sums are
/// `lanes[j·ls + t]`, the states `hist[c·S + t − t0]`.
#[inline(always)]
fn outputs<V: V16, const OT: usize, const TT: usize, const S: usize>(seg: Seg, n: usize, w: &[W], os: usize, hist: &[Hist], lanes: &mut [Line]) {
    let Seg { nc, first, ls, t0, len } = seg;
    if n == 0 || nc == 0 || len == 0 {
        return;
    }
    // Every tile below reads and writes within these.
    assert!((n - 1) * os + nc <= w.len() && (nc - 1) * S + len <= hist.len() && len <= S);
    assert!((n - 1) * ls + t0 + len <= lanes.len());
    let (w, h, l) = (w.as_ptr(), hist.as_ptr(), lanes.as_mut_ptr());
    // SAFETY (each row): outputs j..j + OT ≤ n, samples < len and chunks
    // < nc, within the bounds asserted above.
    let mut j = 0;
    while j + OT <= n {
        unsafe { out_row::<V, OT, TT, S>(nc, first, w.add(j * os), os, h, l.add(j * ls + t0), ls, len) };
        j += OT;
    }
    while OT > 2 && j + 2 <= n {
        unsafe { out_row::<V, 2, TT, S>(nc, first, w.add(j * os), os, h, l.add(j * ls + t0), ls, len) };
        j += 2;
    }
    while j < n {
        unsafe { out_row::<V, 1, TT, S>(nc, first, w.add(j * os), os, h, l.add(j * ls + t0), ls, len) };
        j += 1;
    }
}

/// `OT` outputs over the segment's `len` samples, `TT` at a time.
///
/// SAFETY: `w + j·os + c`, `h + c·S + t` readable and `l + j·ls + t`
/// writable for c < nc, j < OT, t < len.
#[allow(clippy::too_many_arguments)]
#[inline(always)]
unsafe fn out_row<V: V16, const OT: usize, const TT: usize, const S: usize>(
    nc: usize,
    first: bool,
    w: *const W,
    os: usize,
    h: *const Hist,
    l: *mut Line,
    ls: usize,
    len: usize,
) {
    let mut t = 0;
    while t + TT <= len {
        unsafe { tile::<V, OT, TT, S>(nc, first, w, os, h.add(t), l.add(t), ls) };
        t += TT;
    }
    while t < len {
        unsafe { tile::<V, OT, 1, S>(nc, first, w, os, h.add(t), l.add(t), ls) };
        t += 1;
    }
}

/// `OT` outputs × `TT` samples over the block's chunks, their lane sums in
/// registers: `acc += wr·zr − wi·zi`, chunk after chunk.
///
/// SAFETY: `w + j·os + c`, `h + c·S + k` readable and `l + j·ls + k`
/// writable for c < nc, j < OT, k < TT.
#[inline(always)]
unsafe fn tile<V: V16, const OT: usize, const TT: usize, const S: usize>(
    nc: usize,
    first: bool,
    w: *const W,
    os: usize,
    h: *const Hist,
    l: *mut Line,
    ls: usize,
) {
    // Plain loops: `array::from_fn` is not always inlined here.
    let mut acc = [[V::zero(); TT]; OT];
    if !first {
        for j in 0..OT {
            for k in 0..TT {
                acc[j][k] = V::ld(unsafe { &(*l.add(j * ls + k)).0 });
            }
        }
    }
    for c in 0..nc {
        let hc = unsafe { h.add(c * S) };
        let (mut hr, mut hi) = ([V::zero(); TT], [V::zero(); TT]);
        for k in 0..TT {
            let s = unsafe { &*hc.add(k) };
            hr[k] = V::ld(&s.0[0]);
            hi[k] = V::ld(&s.0[1]);
        }
        for j in 0..OT {
            let wj = unsafe { &*w.add(j * os + c) };
            let (wr, wi) = (V::ld(&wj.0[0]), V::ld(&wj.0[1]));
            for k in 0..TT {
                acc[j][k] = acc[j][k].add(wr.mul(hr[k]).sub(wi.mul(hi[k])));
            }
        }
    }
    for j in 0..OT {
        for k in 0..TT {
            acc[j][k].st(unsafe { &mut (*l.add(j * ls + k)).0 });
        }
    }
}

/// Transfer at angular frequency ω (rad/s) from region input `r` to output
/// `o`, as the bank renders a real sinusoid: x(t) = cos ωt gives
/// y(t) = Re(H·e^{iωt}). Includes the counter-rotating part of each pole.
pub fn transfer(modes: &[BoardMode], r: usize, o: usize, omega: f64, sample_rate: f64) -> crate::complex::C64 {
    transfer_with(modes, |_, m| m.inputs[r], o, omega, sample_rate)
}

/// [`transfer`] with each mode's input gain given by `input` (index, mode).
pub fn transfer_with(modes: &[BoardMode], input: impl Fn(usize, &BoardMode) -> f64, o: usize, omega: f64, sample_rate: f64) -> crate::complex::C64 {
    use crate::complex::C64;
    let t = 1.0 / sample_rate;
    let e_neg = C64::polar(1.0, -omega * t);
    let e_pos = C64::polar(1.0, omega * t);
    let mut h = C64::ZERO;
    for (i, m) in modes.iter().enumerate() {
        let p = C64::polar((-m.sigma * t).exp(), std::f64::consts::TAU * m.freq_hz * t);
        let g = input(i, m);
        let b = C64::new(g, 0.0);
        let w = C64::new(m.outputs[o].0, m.outputs[o].1);
        let a = b / (C64::ONE - p * e_neg).scale(2.0);
        let bb = b / (C64::ONE - p * e_pos).scale(2.0);
        h += w * a + (w * bb).conj();
        // Same direct-term correction as the bank.
        h += C64::new(-0.5 * m.outputs[o].0 * g, 0.0);
    }
    h
}

/// Every key driving the board's low modes at its own bridge point, not
/// at its region's: one region per ≈ 5.5 keys made the board's answer jump
/// from key to key (docs/evenness.md). Below 1 kHz the keys' drive shapes
/// span few dimensions: their first 16 principal profiles keep 99.98 % of
/// them (examples/board_basis.rs). The low modes then run in a bank of
/// their own whose 16 inputs are these profiles, each key feeding them
/// with its own weights; the other modes keep the regions.
/// Profiles kept (of at most [`REGIONS`] inputs).
pub const PROFILES: usize = REGIONS;

#[derive(Clone, Debug)]
pub struct LowDrive {
    /// The first `n` board modes (those below the soundboard's
    /// `exact_below`).
    pub n: usize,
    /// Per low mode: its gain from each profile (profile · T), then from
    /// each key's rocking moment (zeros without `bridge_rocking`).
    pub inputs: Vec<[f64; LOW_INPUTS]>,
    /// Per key A0..C8: its weight on each profile.
    pub keys: Vec<[f64; KEYS]>,
    /// The keys' rocking inputs are driven (`bridge_rocking` on a built board).
    pub rocking: bool,
}

impl LowDrive {
    /// From the soundboard and its rendered modes (sorted by frequency,
    /// [`board_modes`]); None when no mode lies below `f_max`.
    pub fn new(sb: &crate::soundboard::Soundboard, modes: &[BoardMode], f_max: f64, sample_rate: f64) -> Option<Self> {
        let n = modes.iter().take_while(|m| m.freq_hz < f_max).count();
        if n == 0 {
            return None;
        }
        let shapes: Vec<Vec<f64>> = crate::par::map(88, |k| sb.bridge_shapes(21 + k as u8)[..n].to_vec());
        let mut gram = vec![0.0; if sb.fem.is_some() { 0 } else { n * n }];
        for s in shapes.iter().filter(|_| sb.fem.is_none()) {
            for i in 0..n {
                for j in 0..n {
                    gram[i * n + j] += s[i] * s[j];
                }
            }
        }
        let t = 1.0 / sample_rate;
        // The built board's drive shapes change from key to key up to its
        // highest modes: a force per key, no profiles. With the bridge
        // rocking, each key's moment drives the modes by their slope.
        if sb.fem.is_some() {
            let rocking = sb.params.bridge_rocking;
            let slopes: Vec<Vec<f64>> = if rocking { crate::par::map(88, |k| sb.bridge_slopes(21 + k as u8)[..n].to_vec()) } else { Vec::new() };
            let inputs = (0..n)
                .map(|i| std::array::from_fn(|j| if j < KEYS { shapes[j][i] * t } else if rocking { slopes[j - KEYS][i] * t } else { 0.0 }))
                .collect();
            let keys = (0..KEYS).map(|k| std::array::from_fn(|j| if j == k { 1.0 } else { 0.0 })).collect();
            return Some(Self { n, inputs, keys, rocking });
        }
        let (_, mut profiles) = crate::eigen::symmetric(&gram, n);
        profiles.truncate(PROFILES);
        let inputs = (0..n).map(|i| std::array::from_fn(|j| if j < KEYS { profiles.get(j).map_or(0.0, |v| v[i] * t) } else { 0.0 })).collect();
        let keys = shapes
            .iter()
            .map(|s| std::array::from_fn(|j| profiles.get(j).map_or(0.0, |v| v.iter().zip(s).map(|(a, b)| a * b).sum())))
            .collect();
        Some(Self { n, inputs, keys, rocking: false })
    }

    /// The low modes as the bank of profiles runs them.
    pub fn modes(&self, modes: &[BoardMode]) -> Vec<BoardMode<LOW_INPUTS>> {
        modes[..self.n]
            .iter()
            .zip(&self.inputs)
            .map(|(m, i)| BoardMode { freq_hz: m.freq_hz, sigma: m.sigma, load: m.load, inputs: *i, outputs: m.outputs })
            .collect()
    }

    /// A key's weights on the profiles.
    pub fn key(&self, note: u8) -> [f64; KEYS] {
        self.keys[(note.clamp(21, 108) - 21) as usize]
    }

    /// The input a key's rocking moment drives, when the bridge rocks.
    pub fn rock_input(&self, note: u8) -> Option<usize> {
        self.rocking.then(|| KEYS + (note.clamp(21, 108) - 21) as usize)
    }
}

/// Response of the differentiator the engine applies to the summed mic
/// outputs, y[n] = (x[n] − x[n−1])·fs, at ω (rad/s).
pub fn mic_differentiator(omega: f64, sample_rate: f64) -> crate::complex::C64 {
    (crate::complex::C64::ONE - crate::complex::C64::polar(1.0, -omega / sample_rate)).scale(sample_rate)
}

/// The radiated pressure follows the surface *acceleration* (Rayleigh
/// integral, p = ρ/2π·∫ v̇(t − R/c)/R dS), while the mic weights are
/// evaluated once per mode at its own frequency. Rendering them on the
/// modal velocity made every mode radiate at its resonance's rate even when
/// driven far below it: under a bass fundamental, the quasi-static motion
/// of the modes above radiated ×ω_n/ω too much (+20–30 dB below 50 Hz,
/// docs/bass_radiation.md). The weights are divided by the engine's
/// differentiator at the mode frequency: unchanged at resonance, ∝ ω below.
pub fn to_acceleration_weights(modes: &mut [BoardMode], sample_rate: f64) {
    for m in modes {
        let d = mic_differentiator(std::f64::consts::TAU * m.freq_hz, sample_rate);
        for o in &mut m.outputs[..BRIDGE] {
            let w = crate::complex::C64::new(o.0, o.1) / d;
            *o = (w.re, w.im);
        }
    }
}

/// Transfer to a mic output as rendered (acceleration weights followed by
/// the engine's differentiator), in pressure per unit force.
pub fn mic_transfer(modes: &[BoardMode], r: usize, mic: usize, omega: f64, sample_rate: f64) -> crate::complex::C64 {
    transfer(modes, r, mic, omega, sample_rate) * mic_differentiator(omega, sample_rate)
}

/// The board's mic slots when its radiation is split
/// (`SoundboardParams::radiation_delays`, `case_field_builds`): slot
/// z·mics + m carries delay zone z of microphone m, heard z·step samples
/// after zone 0 (which is heard as without zones); with `case`, slot
/// count·mics + m carries the case's field at microphone m, heard through
/// the box's fill ([`CASE_STAGES`] all-passes, delays ∝ `case_time`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Zones {
    pub mics: usize,
    pub count: usize,
    pub step: usize,
    pub case: bool,
    /// The box's energy time constant, samples.
    pub case_time: f64,
}

impl Zones {
    /// Slots the zones (and the case's field) take.
    pub fn slots(&self) -> usize {
        self.mics * (self.count + self.case as usize)
    }
}

/// Most zones a microphone gets.
pub const MAX_ZONES: usize = 4;

/// The case's fill: all-pass stages with delays CASE_STAGES·τ and gain
/// CASE_GAIN, whose impulse response gathers its energy like a box of
/// energy time constant τ (16/43/78/98 % by τ·0.35/0.9/1.75/3.5, against
/// 30/58/83/97 % for e^(−t/τ)), each microphone's delays a little apart.
pub const CASE_STAGES: [f64; 5] = [0.07, 0.13, 0.21, 0.33, 0.47];
pub const CASE_GAIN: f32 = 0.7;

/// The split of a board's radiation, with the distance (m) zone 0 starts
/// at and the zones' width (m, a whole number of samples of sound travel):
/// the direct paths' range split evenly, as many zones as the free mic
/// slots allow. None when neither switch is on (or nothing to split).
pub fn zones_for(sb: &crate::soundboard::Soundboard, sample_rate: f64) -> Option<(Zones, f64, f64)> {
    let p = &sb.params;
    let mics = p.mics.as_slice().len();
    let case = p.case_field_builds && p.case_field && !p.vertical;
    if !(p.radiation_delays || case) || !p.radiate || mics == 0 || mics * (1 + case as usize) > MICS {
        return None;
    }
    let case_time = if case { sb.params.case_fill_time() * sample_rate } else { 0.0 };
    let (lo, hi) = sb.mic_path_range();
    let count = if p.radiation_delays && !p.vertical && hi > lo { (MICS / mics - case as usize).min(MAX_ZONES) } else { 1 };
    if count < 2 {
        return case.then_some((Zones { mics, count: 1, step: 0, case, case_time }, 0.0, 1.0));
    }
    let c = crate::soundboard::C0;
    let step = ((hi - lo) / count as f64 / c * sample_rate).round().max(1.0) as usize;
    Some((Zones { mics, count, step, case, case_time }, lo, step as f64 * c / sample_rate))
}

/// Delays (samples) of the case's all-passes at microphone `m`.
pub fn case_delays(zones: &Zones, m: usize) -> [usize; CASE_STAGES.len()] {
    std::array::from_fn(|k| ((CASE_STAGES[k] * (1.0 + 0.11 * m as f64) * zones.case_time).round() as usize).max(1))
}

/// Delays the zones' slots and adds them to their microphone's, the case's
/// field through the box's fill (each slot cleared once taken). Allocated
/// once; real-time safe.
pub struct ZoneFold {
    zones: Zones,
    rings: Vec<Vec<f32>>,
    mask: usize,
    pos: usize,
    /// Per microphone, per all-pass stage: its delay line and length.
    case: Vec<[(Vec<f32>, usize); CASE_STAGES.len()]>,
    case_pos: usize,
}

impl ZoneFold {
    pub fn new(zones: Zones, max_block: usize) -> Self {
        let size = ((zones.count - 1) * zones.step + max_block + 1).next_power_of_two();
        let case = if zones.case {
            (0..zones.mics).map(|m| case_delays(&zones, m).map(|n| (vec![0.0; n], n))).collect()
        } else {
            Vec::new()
        };
        Self { zones, rings: vec![vec![0.0; size]; (zones.count - 1) * zones.mics], mask: size - 1, pos: 0, case, case_pos: 0 }
    }

    pub fn zones(&self) -> Zones {
        self.zones
    }

    /// `slots[..zones.slots()]`, the first `len` samples.
    pub fn fold<S: AsMut<[f32]>>(&mut self, slots: &mut [S], len: usize) {
        let n = self.zones.mics;
        for (k, ring) in self.rings.iter_mut().enumerate() {
            let s = n + k;
            let d = (s / n) * self.zones.step;
            {
                let x = &mut slots[s].as_mut()[..len];
                for (t, v) in x.iter_mut().enumerate() {
                    ring[(self.pos + t) & self.mask] = *v;
                    *v = 0.0;
                }
            }
            let y = &mut slots[s % n].as_mut()[..len];
            for (t, v) in y.iter_mut().enumerate() {
                *v += ring[(self.pos + t).wrapping_sub(d) & self.mask];
            }
        }
        self.pos = (self.pos + len) & self.mask;
        let base = self.zones.count * n;
        let g = CASE_GAIN;
        for (m, stages) in self.case.iter_mut().enumerate() {
            {
                // Schroeder all-passes, y = −g·x + w[n−d], w = x + g·w[n−d].
                let x = &mut slots[base + m].as_mut()[..len];
                for (t, v) in x.iter_mut().enumerate() {
                    let mut u = *v;
                    for (line, d) in stages.iter_mut() {
                        let i = (self.case_pos + t) % *d;
                        let w = u + g * line[i];
                        let y = line[i] - g * w;
                        line[i] = w;
                        u = y;
                    }
                    *v = u;
                }
            }
            let (head, tail) = slots.split_at_mut(base);
            for (y, x) in head[m].as_mut()[..len].iter_mut().zip(tail[m].as_mut()[..len].iter_mut()) {
                *y += *x;
                *x = 0.0;
            }
        }
        self.case_pos = self.case_pos.wrapping_add(len);
    }
}

/// [`mic_transfer`] to the physical microphone `mic`: with the radiation
/// split ([`zones_for`]), its delay zones each after its delay and its
/// case's slot through the box's all-passes, as [`ZoneFold`] hears them.
pub fn mic_transfer_folded(modes: &[BoardMode], zones: Option<&Zones>, r: usize, mic: usize, omega: f64, sample_rate: f64) -> crate::complex::C64 {
    use crate::complex::C64;
    let Some(z) = zones else {
        return mic_transfer(modes, r, mic, omega, sample_rate);
    };
    let delay = |d: usize| C64::polar(1.0, -omega * d as f64 / sample_rate);
    let mut h = C64::ZERO;
    for q in 0..z.count {
        h += mic_transfer(modes, r, q * z.mics + mic, omega, sample_rate) * delay(q * z.step);
    }
    if z.case {
        h += mic_transfer(modes, r, z.count * z.mics + mic, omega, sample_rate) * case_fill(z, mic, omega, sample_rate);
    }
    h
}

/// How the engine drives the board's modes from a key's bridge force.
pub struct KeyDrive {
    /// The first board modes, driven at each key itself (those below
    /// `exact_below`, as [`LowDrive::new`] counts them among the modes the
    /// bank runs); the others take the force at the key's regions' centres.
    pub keyed: usize,
    /// The bridge shapes of every region's centre, `[region][mode]`.
    regions: Vec<Vec<f64>>,
    sample_rate: f64,
}

impl KeyDrive {
    pub fn new(sb: &crate::soundboard::Soundboard, sample_rate: f64) -> Self {
        let (below, nyq) = (sb.params.exact_below, 0.45 * sample_rate);
        let keyed = sb.modes.iter().map(|md| md.omega / std::f64::consts::TAU).filter(|f| *f < nyq).take_while(|f| *f < below).count();
        Self { keyed, regions: region_shapes(sb), sample_rate }
    }

    /// The shape at which `note`'s bridge force at ω (rad/s) drives board
    /// mode `n`, `shapes` the key's own bridge shapes. The modes below
    /// `exact_below` are driven at the key itself. The others take the force
    /// at the centres of its regions (`Voice::mix`): whole at its own region
    /// when the low modes have their own drive, else its low band shared
    /// between the two regions around the key ([`region_weights`]).
    pub fn shape(&self, note: u8, shapes: &[f64], n: usize, omega: f64) -> crate::complex::C64 {
        use crate::complex::C64;
        if n < self.keyed {
            return C64::new(shapes[n], 0.0);
        }
        let own = self.regions[region_of(note)][n];
        if self.keyed > 0 {
            return C64::new(own, 0.0);
        }
        let lp = crate::voice::share_lowpass(omega, self.sample_rate);
        let shared = region_weights(note).iter().fold(0.0, |s, &(r, w)| s + w as f64 * self.regions[r][n]);
        lp.scale(shared) + (C64::ONE - lp).scale(own)
    }
}

/// Partials per key, and the frequencies (Hz) they are taken between, where
/// the case's field is set in power ([`case_in_power`]). Lower, the keys
/// share the board's first mode or two and the box has no diffuse field;
/// the board's own modes, driven at the key itself, end at 6 kHz.
pub const IN_POWER_PARTIALS: usize = 8;
pub const IN_POWER_RANGE: (f64, f64) = (100.0, 6000.0);
/// Passes over all the partials (the error hardly falls after some ten),
/// then over each key's lowest alone, the one its level is heard by.
const IN_POWER_PASSES: (usize, usize) = (12, 5);

/// Moves the phases of the case's field in `zr` (the zoned radiation,
/// [`Soundboard::radiation_zoned`](crate::soundboard::Soundboard::radiation_zoned)
/// with the case apart), its levels untouched, so that at every partial of
/// every key ([`Soundboard::partials`](crate::soundboard::Soundboard)) each
/// output gets |direct|² + Σ_n|case field of mode n|²: the sum in power a
/// diffuse field gives on average over its phases, which are not known. The
/// outputs are the two ears of the stereo mix or, with `outputs_per_mic`,
/// each microphone alone, whatever its pan. The direct sound is the board's
/// as heard: with `forced_radiation`, its correction added
/// ([`crate::forced::corrections`]).
///
/// Per partial and output, one equation |D + Σ_z a_z·x_z| = √P on the
/// case's weights x_z of fixed modulus (z: mode and microphone; a_z: the
/// mode's velocity at the partial, driven as the engine drives it
/// ([`KeyDrive`]), the box's all-passes and the microphone's gain in that
/// output). Taken in turn (Kaczmarz's method): the least move that satisfies
/// it, then each weight back to its modulus. In the low middle there are more
/// equations than modes to turn, so some error stays. The weakest partials
/// come last in a pass: they share their modes with stronger neighbours,
/// whose own corrections, small for them, would undo a weak one's.
pub fn case_in_power(sb: &crate::soundboard::Soundboard, zones: &Zones, zr: &mut [Vec<crate::complex::C64>], sample_rate: f64) {
    use crate::complex::C64;
    let (mics, per) = (heard_mics(sb), zones.count + 1);
    let mics = mics.as_slice();
    let n_mics = zones.mics.min(mics.len());
    // Each output's gain on every microphone.
    let outputs: Vec<Vec<f64>> = if sb.params.outputs_per_mic {
        (0..n_mics).map(|o| (0..n_mics).map(|q| (q == o) as u8 as f64).collect()).collect()
    } else {
        let ears: Vec<[C64; 2]> = (0..n_mics).map(|q| stereo_mix(mics, |m| if m == q { C64::ONE } else { C64::ZERO })).collect();
        (0..2).map(|ear| ears.iter().map(|g| g[ear].re).collect()).collect()
    };
    let drive = KeyDrive::new(sb, sample_rate);
    let nyq = std::f64::consts::TAU * 0.45 * sample_rate;
    let slot = |q: usize| q * per + zones.count;
    let modulus: Vec<f64> = zr.iter().flat_map(|r| (0..n_mics).map(move |q| r[slot(q)].norm())).collect();
    struct Row {
        /// 1/√P, already on `direct` and `at`.
        direct: C64,
        /// Σ|a_z|²·|x_z|², the case's share of the power.
        share: f64,
        power: f64,
        /// The key's lowest partial.
        lowest: bool,
        at: Vec<(u32, C64)>,
    }
    let direct = &*zr;
    // [partial][microphone]: what the forced radiation adds to the bank.
    let forced: Vec<Vec<C64>> = if sb.params.forced_radiation { forced_at_partials(sb, sample_rate) } else { Vec::new() };
    let mut rows: Vec<Row> = crate::par::map(sb.partials.len(), |i| {
        let (note, w) = sb.partials[i];
        let lowest = !sb.partials.iter().any(|p| p.0 == note && p.1 < w);
        let shapes = sb.bridge_shapes(note);
        let velocity: Vec<C64> = sb
            .modes
            .iter()
            .enumerate()
            .map(|(n, md)| {
                // (The bank does not run the modes over its Nyquist margin.)
                if md.omega >= nyq {
                    return C64::ZERO;
                }
                let motion = C64::new(0.0, w * w / md.omega) / C64::new(md.omega * md.omega - w * w, sb.mode_eta(md) * md.omega * w);
                drive.shape(note, &shapes, n, w) * motion
            })
            .collect();
        // The modes that count: the others move no partial by 0.1 dB.
        let floor = 1e-5 * velocity.iter().map(|v| v.norm_sqr()).fold(0.0, f64::max);
        let delays: Vec<C64> = (0..zones.count).map(|z| C64::polar(1.0, -w * (z * zones.step) as f64 / sample_rate)).collect();
        let fill: Vec<C64> = (0..n_mics).map(|q| case_fill(zones, q, w, sample_rate)).collect();
        let row = |gains: &Vec<f64>| {
            let mut d = forced.get(i).map_or(C64::ZERO, |f| f.iter().zip(gains).fold(C64::ZERO, |s, (f, g)| s + f.scale(*g)));
            let mut at = Vec::new();
            for (n, v) in velocity.iter().enumerate() {
                for (q, g) in gains.iter().enumerate().filter(|(_, g)| **g != 0.0) {
                    let v = v.scale(*g);
                    d += delays.iter().enumerate().fold(C64::ZERO, |s, (z, e)| s + direct[n][q * per + z] * *e) * v;
                    let z = n * n_mics + q;
                    if velocity[n].norm_sqr() > floor && modulus[z] > 0.0 {
                        at.push((z as u32, v * fill[q]));
                    }
                }
            }
            let share: f64 = at.iter().map(|(z, a)| a.norm_sqr() * modulus[*z as usize].powi(2)).sum();
            let power = d.norm_sqr() + share;
            // (An output with no field, or none to set.)
            if share <= 1e-9 * power || power <= 0.0 {
                return Row { direct: C64::ZERO, share: 0.0, power, lowest, at: Vec::new() };
            }
            let s = 1.0 / power.sqrt();
            at.iter_mut().for_each(|(_, a)| *a = a.scale(s));
            Row { direct: d.scale(s), share: share / power, power, lowest, at }
        };
        outputs.iter().map(row).collect::<Vec<_>>()
    })
    .into_iter()
    .flatten()
    .filter(|r| r.share > 0.0)
    .collect();
    let mut x: Vec<C64> = zr.iter().flat_map(|r| (0..n_mics).map(move |q| r[slot(q)])).collect();
    rows.sort_by(|a, b| b.power.total_cmp(&a.power));
    let (all, lowest) = IN_POWER_PASSES;
    for pass in 0..all + lowest {
        for row in rows.iter().filter(|r| pass < all || r.lowest) {
            let y = row.at.iter().fold(row.direct, |s, (z, a)| s + *a * x[*z as usize]);
            let e = y.scale((1.0 / y.norm().max(1e-9) - 1.0) / row.share);
            for (z, a) in &row.at {
                let (z, m) = (*z as usize, modulus[*z as usize]);
                let moved = x[z] + (C64::new(a.re, -a.im) * e).scale(m * m);
                let len = moved.norm();
                if len > 0.0 {
                    x[z] = moved.scale(m / len);
                }
            }
        }
    }
    for (r, x) in zr.iter_mut().zip(x.chunks(n_mics.max(1))) {
        for (q, x) in x.iter().enumerate() {
            r[slot(q)] = *x;
        }
    }
}

/// [`crate::forced::corrections`] at each of the board's `partials`, per
/// microphone; empty when the board takes none.
fn forced_at_partials(sb: &crate::soundboard::Soundboard, sample_rate: f64) -> Vec<Vec<crate::complex::C64>> {
    let mut freqs = vec![Vec::new(); 88];
    let at: Vec<(usize, usize)> = sb
        .partials
        .iter()
        .map(|&(note, w)| {
            let key = note as usize - 21;
            freqs[key].push(w / std::f64::consts::TAU);
            (key, freqs[key].len() - 1)
        })
        .collect();
    crate::forced::corrections(sb, &freqs, sample_rate).map_or_else(Vec::new, |c| at.iter().map(|&(key, k)| c[key][k].clone()).collect())
}

/// The box's fill at microphone `m`: its all-passes' response at ω.
fn case_fill(zones: &Zones, m: usize, omega: f64, sample_rate: f64) -> crate::complex::C64 {
    use crate::complex::C64;
    let g = CASE_GAIN as f64;
    case_delays(zones, m).iter().fold(C64::ONE, |a, &d| {
        let e = C64::polar(1.0, -omega * d as f64 / sample_rate);
        a * (e - C64::new(g, 0.0)) / (C64::ONE - e.scale(g))
    })
}

/// Board modes for a soundboard: inputs through the bridge at the region
/// keys, outputs at the two mics (Rayleigh) and bridge velocity there.
pub fn board_modes(sb: &crate::soundboard::Soundboard, sample_rate: f64) -> Vec<BoardMode> {
    board_modes_with(sb, &region_shapes(sb), true, true, sample_rate)
}

fn region_shapes(sb: &crate::soundboard::Soundboard) -> Vec<Vec<f64>> {
    (0..REGIONS).map(|r| sb.bridge_shapes(region_center_note(r))).collect()
}

/// Same as [`board_modes`] with point inputs at `points` (m), no probes,
/// and the plain radiation at the mics whatever the switches (the frame's
/// own path, `structure::frame_modes`, has no delay zones of its own).
pub fn board_modes_at(sb: &crate::soundboard::Soundboard, points: &[(f64, f64)], sample_rate: f64) -> Vec<BoardMode> {
    board_modes_with(sb, &point_shapes(sb, points), false, false, sample_rate)
}

/// Same as [`board_modes_at`] with the mics as the engine hears them: the
/// delay zones and the case's slot of the switches ([`zones_for`]), to be
/// read through [`mic_transfer_folded`].
pub fn board_modes_heard_at(sb: &crate::soundboard::Soundboard, points: &[(f64, f64)], sample_rate: f64) -> Vec<BoardMode> {
    board_modes_with(sb, &point_shapes(sb, points), false, true, sample_rate)
}

fn point_shapes(sb: &crate::soundboard::Soundboard, points: &[(f64, f64)]) -> Vec<Vec<f64>> {
    points.iter().map(|&(x, y)| sb.modes.iter().map(|md| sb.shape(md, x, y)).collect()).collect()
}

/// The physical microphones the engine renders (a pair at the origin when
/// the preset names none, as `Engine::new` takes it).
pub fn heard_mics(sb: &crate::soundboard::Soundboard) -> crate::mics::Mics {
    let mics = sb.params.mics;
    if mics.is_empty() { crate::mics::Mics::pair((0.0, 0.0, 0.0), (0.0, 0.0, 0.0)) } else { mics }
}

/// Σ over the physical microphones of |[`mic_transfer_folded`]|², region `r`.
pub fn heard_power(modes: &[BoardMode], zones: Option<&Zones>, n_mics: usize, r: usize, omega: f64, sample_rate: f64) -> f64 {
    (0..n_mics.min(MICS)).map(|m| mic_transfer_folded(modes, zones, r, m, omega, sample_rate).norm_sqr()).sum()
}

/// The stereo pair the engine mixes from the physical microphones (each by
/// its gain and pan, `Engine::process`), microphone `m` heard as `heard(m)`.
pub fn stereo_mix(mics: &[crate::mics::Mic], heard: impl Fn(usize) -> crate::complex::C64) -> [crate::complex::C64; 2] {
    let mut out = [crate::complex::C64::ZERO; 2];
    for (m, mic) in mics.iter().enumerate().take(MICS) {
        let (g, (l, r)) = (10f64.powf(mic.gain_db / 20.0), mic.pan_gains());
        let h = heard(m);
        out[0] += h.scale(g * l);
        out[1] += h.scale(g * r);
    }
    out
}

/// [`stereo_mix`] of each physical microphone's [`mic_transfer_folded`],
/// region `r`.
pub fn stereo_transfer(modes: &[BoardMode], zones: Option<&Zones>, mics: &[crate::mics::Mic], r: usize, omega: f64, sample_rate: f64) -> [crate::complex::C64; 2] {
    stereo_mix(mics, |m| mic_transfer_folded(modes, zones, r, m, omega, sample_rate))
}

/// The physical microphones' transfers from region `r` (acceleration
/// weights, [`to_acceleration_weights`]) with the radiation split into `nz`
/// zones of `width` m from `from` ([`Soundboard::radiation_zoned`](crate::soundboard::Soundboard::radiation_zoned)),
/// zone z heard z·width/c later, whatever the switches: `[ω][mic]`. One
/// zone is the plain radiation.
pub fn zoned_mic_transfers(sb: &crate::soundboard::Soundboard, from: f64, width: f64, nz: usize, r: usize, omegas: &[f64], sample_rate: f64) -> Vec<Vec<crate::complex::C64>> {
    use crate::complex::C64;
    let nz = nz.max(1);
    let rad = sb.radiation_zoned(from, width, nz, false);
    let n_mics = heard_mics(sb).len().min(MICS);
    let mut h = vec![vec![C64::ZERO; n_mics]; omegas.len()];
    let base = board_modes_with(sb, &region_shapes(sb), true, false, sample_rate);
    for z in 0..nz {
        let mut mz = base.clone();
        // The modes kept (under Nyquist) are the first ones, sorted.
        for (i, (m, md)) in mz.iter_mut().zip(&sb.modes).enumerate() {
            let shape = C64::new(1.0, sb.sigma(md) / md.omega);
            for mic in 0..n_mics {
                let w = rad[i][mic * nz + z] * shape;
                m.outputs[mic] = (w.re, w.im);
            }
        }
        to_acceleration_weights(&mut mz, sample_rate);
        let delay = z as f64 * width / crate::soundboard::C0;
        for (hw, &w) in h.iter_mut().zip(omegas) {
            for (mic, x) in hw.iter_mut().enumerate() {
                *x += mic_transfer(&mz, r, mic, w, sample_rate) * C64::polar(1.0, -w * delay);
            }
        }
    }
    h
}

/// The probes' outputs of every mode (before the impulse-shape factor):
/// pressure at [`PROBE_DISTANCE`] such that times that distance it is the
/// source at 1 m the room takes. Below [`PROBES_BELOW`], the radiation at
/// the probes, levelled so that the modes' summed power matches the mics'
/// estimate, their mean Σ p_m·r_m/N (r: the mics' distances to the room's
/// source point), each mode weighed by the energy a white force on the
/// bridge puts into it (Σ_r φ_r²/σ) per octave (1/f), from 50 Hz: the room
/// keeps the level it was set by ear with, only its colour follows the
/// probes. Above, that estimate itself.
fn probe_outputs(sb: &crate::soundboard::Soundboard, rad: &[Vec<crate::complex::C64>], shapes: &[Vec<f64>]) -> Vec<[crate::complex::C64; PROBES]> {
    use crate::complex::C64;
    let p = &sb.params;
    let r = crate::room::mic_distances(p);
    let n_mics = r.len().max(1) as f64;
    let estimate: Vec<C64> = rad.iter().map(|w| w.iter().zip(&r).fold(C64::ZERO, |s, (x, r)| s + x.scale(*r)).scale(1.0 / n_mics)).collect();
    let n = sb.modes.iter().take_while(|m| m.omega / std::f64::consts::TAU < PROBES_BELOW).count();
    let at = sb.radiation_points(&probe_points(p), n);
    let (mut mics, mut probes) = (0.0, 0.0);
    for (i, a) in at.iter().enumerate() {
        let f = sb.modes[i].omega / std::f64::consts::TAU;
        if f < 50.0 {
            continue;
        }
        let w = shapes.iter().map(|s| s[i] * s[i]).sum::<f64>() / (sb.sigma(&sb.modes[i]).max(1e-3) * f);
        mics += w * estimate[i].norm_sqr();
        probes += w * a.iter().map(|x| x.scale(PROBE_DISTANCE).norm_sqr()).sum::<f64>() / PROBES as f64;
    }
    let level = if probes > 0.0 { (mics / probes).sqrt() } else { 1.0 };
    (0..sb.modes.len())
        .map(|i| match at.get(i) {
            Some(a) => std::array::from_fn(|k| a[k].scale(level)),
            None => [estimate[i].scale(1.0 / PROBE_DISTANCE); PROBES],
        })
        .collect()
}

/// Board modes with per-region input shapes `shapes[r][mode]`, and the
/// probes' radiation when `probes` (else none), the mics' slots split by
/// [`zones_for`] when `zoned` (else the plain radiation).
fn board_modes_with(sb: &crate::soundboard::Soundboard, shapes: &[Vec<f64>], probes: bool, zoned: bool, sample_rate: f64) -> Vec<BoardMode> {
    use crate::complex::C64;
    // With delay zones, each zone's weights into its own slot; the plain
    // weights (the probes') are their sum once delayed.
    let zones = if zoned { zones_for(sb, sample_rate) } else { None };
    let zoned = zones.map(|(z, from, w)| {
        let mut zr = sb.radiation_zoned(from, w, z.count, z.case);
        if z.case && sb.params.case_field_in_power {
            case_in_power(sb, &z, &mut zr, sample_rate);
        }
        (z, w, zr)
    });
    let rad = match &zoned {
        Some((z, w, zr)) => zr
            .iter()
            .zip(&sb.modes)
            .map(|(r, md)| {
                let k = md.omega / crate::soundboard::C0;
                let per = z.count + z.case as usize;
                // Zone q heard q·w later; the case's slot undelayed.
                let delay = |q: usize| if q < z.count { q as f64 * w } else { 0.0 };
                (0..z.mics).map(|m| (0..per).fold(C64::ZERO, |s, q| s + r[m * per + q] * C64::polar(1.0, -k * delay(q)))).collect()
            })
            .collect(),
        None => sb.radiation(),
    };
    let at_probes = if probes { probe_outputs(sb, &rad, shapes) } else { Vec::new() };
    let nyq = 0.45 * sample_rate;
    let t = 1.0 / sample_rate;
    sb.modes
        .iter()
        .zip(&rad)
        .enumerate()
        .filter(|(_, (md, _))| md.omega / std::f64::consts::TAU < nyq)
        .map(|(i, (md, w))| {
            let mut outputs = [(0.0, 0.0); OUTPUTS];
            match &zoned {
                Some((z, _, zr)) => {
                    let per = z.count + z.case as usize;
                    for m in 0..z.mics {
                        for q in 0..per {
                            let x = zr[i][m * per + q];
                            outputs[q * z.mics + m] = (x.re, x.im);
                        }
                    }
                }
                None => {
                    for (o, x) in outputs.iter_mut().zip(w.iter().take(MICS)) {
                        *o = (x.re, x.im);
                    }
                }
            }
            for (k, p) in at_probes.get(i).into_iter().flatten().enumerate() {
                outputs[MICS + k] = (p.re, p.im);
            }
            for (r, sh) in shapes.iter().enumerate() {
                outputs[BRIDGE + r] = (sh[i], 0.0);
            }
            // Exact velocity impulse response of a damped mode,
            // e^{−σt}(cos ω_d t − σ/ω_d·sin ω_d t) = Re((1 + iσ/ω_d)·e^{(−σ+iω_d)t}):
            // the factor matters for the strongly damped high modes.
            let sigma = sb.sigma(md);
            let shape = C64::new(1.0, sigma / md.omega);
            for o in outputs.iter_mut() {
                let w = C64::new(o.0, o.1) * shape;
                *o = (w.re, w.im);
            }
            BoardMode {
                freq_hz: md.omega / std::f64::consts::TAU,
                sigma,
                load: md.load,
                inputs: std::array::from_fn(|r| shapes[r][i] * t),
                outputs,
            }
        })
        .collect()
}

/// Bridge region of a key.
pub fn region_of(note: u8) -> usize {
    ((note.clamp(21, 108) - 21) as usize * REGIONS / 88).min(REGIONS - 1)
}

/// Below this frequency a key's bridge forces are shared between the two
/// regions around it, above it the nearest region takes them. Neighbouring
/// regions drive the board alike at low frequencies (their drive shapes
/// correlate by 0.9 at 100–200 Hz, 0.6–0.7 at 200–400 Hz, 0.2 at 400–800 Hz
/// in the middle: examples/region_coherence.rs), where one region per key
/// made the board's answer jump at the regions' ends (E4 to F4: 13 dB on
/// the fundamental). Above, they no longer add coherently: sharing lost
/// ≈ 3 dB of the treble's upper partials.
pub const SHARE_HZ: f64 = 400.0;

/// The two regions a key's low-frequency forces are shared between, and
/// their weights (linear between the regions' centres).
pub fn region_weights(note: u8) -> [(usize, f32); 2] {
    let x = ((note.clamp(21, 108) - 21) as f64 + 0.5) * REGIONS as f64 / 88.0 - 0.5;
    let r0 = (x.max(0.0).floor() as usize).min(REGIONS - 1);
    let r1 = (r0 + 1).min(REGIONS - 1);
    let w1 = if r1 == r0 { 0.0 } else { (x - r0 as f64).clamp(0.0, 1.0) as f32 };
    [(r0, 1.0 - w1), (r1, w1)]
}

/// Key at the middle of a region (its bridge point stands for the region).
pub fn region_center_note(r: usize) -> u8 {
    21 + ((2 * r + 1) * 88 / (2 * REGIONS)) as u8
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::soundboard::{Soundboard, SoundboardParams};

    /// The profiles rebuild every key's drive of the modes below 1 kHz.
    #[test]
    fn low_drive_rebuilds_each_key() {
        let sr = 48_000.0;
        let sb = crate::params::PianoModel::default().board().unwrap();
        let modes = board_modes(&sb, sr);
        let ld = LowDrive::new(&sb, &modes, 1000.0, sr).unwrap();
        assert!(ld.n > 30 && modes[ld.n].freq_hz >= 1000.0);
        let (mut err, mut sum) = (0.0, 0.0);
        for note in 21..=108 {
            let exact = sb.bridge_shapes(note);
            for i in 0..ld.n {
                let rebuilt: f64 = ld.inputs[i].iter().zip(ld.key(note)).map(|(a, b)| a * b).sum::<f64>() * sr;
                err += (rebuilt - exact[i]).powi(2);
                sum += exact[i].powi(2);
            }
        }
        assert!((err / sum).sqrt() < 0.02, "{}", (err / sum).sqrt());
    }

    /// With every damper lifted, the board has the poles it has without the
    /// strings' load.
    #[test]
    fn lifted_dampers_remove_the_string_load() {
        let sr = 48_000.0;
        let model = crate::params::PianoModel::default();
        let loaded = board_modes(&model.board().unwrap(), sr);
        let bare = board_modes(&Soundboard::new(model.soundboard.unwrap()), sr);
        // The load is a fair share of every low mode's damping (≥ 0.197 since
        // the board's mobility × 0.8, docs/board_hump.md: the (2,2) mode at
        // 247 Hz has its nodal line along the bridge).
        assert!(loaded.iter().filter(|m| m.freq_hz < 400.0).all(|m| m.load > 0.15 * m.sigma));
        let mut a = BoardBank::new(sr, &loaded, 64);
        let b = BoardBank::new(sr, &bare, 64);
        a.set_load(0.0);
        for (pa, pb) in a.parts.iter().zip(&b.parts) {
            for (ca, cb) in pa.chunks.iter().zip(&pb.chunks) {
                for l in 0..LANES {
                    assert!((ca.pr[l] - cb.pr[l]).abs() < 1e-6 && (ca.pi[l] - cb.pi[l]).abs() < 1e-6);
                }
            }
        }
    }

    /// The rendered velocity transfer matches the plate's own mobility Y at
    /// the driving point, and a rendered sine matches `transfer`.
    #[test]
    fn transfer_matches_mobility_and_rendering() {
        let sr = 48_000.0;
        let sb = Soundboard::new(SoundboardParams::GRAND_2M);
        let modes = board_modes(&sb, sr);
        let r = 7;
        let shapes = sb.bridge_shapes(region_center_note(r));
        for f in [80.0, 440.0, 2500.0] {
            let w = std::f64::consts::TAU * f;
            let h = transfer(&modes, r, BRIDGE + r, w, sr);
            let want = sb.mobility(&shapes, w);
            // Impulse invariance departs from the continuous mobility for the
            // strongly damped high modes (η up to ≈ 0.6): in the 80 Hz
            // conductance valley the small real part is off by ≈ 2.4×, i.e.
            // ≈ 27 % of |Y| (the reactive part matches to 0.3 %).
            let tol = if f < 100.0 { 0.3 } else { 0.2 };
            assert!((h - want).norm() < tol * want.norm(), "f {f}: {h:?} vs {want:?}");
        }
        // Render a sine through the bank and compare its steady state.
        let f = 440.0;
        let mut bank = BoardBank::new(sr, &modes, 256);
        let mut inputs = vec![vec![0.0f32; 256]; REGIONS];
        let mut disp = vec![vec![0.0f32; 256]; REGIONS];
        let (mut m0, mut m1) = (vec![0.0f32; 256], vec![0.0f32; 256]);
        let h = transfer(&modes, r, BRIDGE + r, std::f64::consts::TAU * f, sr);
        let mut err = 0.0f64;
        let mut refp = 0.0f64;
        for blk in 0..400 {
            for (t, x) in inputs[r].iter_mut().enumerate() {
                *x = (std::f64::consts::TAU * f * (blk * 256 + t) as f64 / sr).cos() as f32;
            }
            for d in disp.iter_mut() {
                d.fill(0.0);
            }
            bank.process(&inputs, 256, &mut [&mut m0[..], &mut m1[..]], Some(&mut disp), None);
            if blk >= 380 {
                for t in 0..256 {
                    let ph = std::f64::consts::TAU * f * (blk * 256 + t) as f64 / sr;
                    let want = (h * crate::complex::C64::polar(1.0, ph)).re;
                    err += (disp[r][t] as f64 - want).powi(2);
                    refp += want * want;
                }
            }
        }
        assert!(err / refp < 1e-3, "relative error {}", err / refp);
    }

    /// The bank against its sums written out one lane at a time: each mode's
    /// recursion with its drive summed over the active inputs in order; for
    /// each output and sample, each lane takes its chunks' terms wr·zr − wi·zi
    /// in chunk order from +0 within each part, the parts are added lane by
    /// lane in order, the lanes as a tree, then the direct term. Bit for bit,
    /// on every ISA, with few and many inputs (the drive summed in the
    /// recursion or before it), odd block lengths, mics with gaps, the
    /// velocities and probes or not, and extra outputs on the low modes.
    #[test]
    fn kernel_matches_a_plain_reference() {
        fn run<const R: usize>(n_modes: usize, active: &[usize], disp: bool, n_extra: usize, extra_modes: usize) {
            let mut seed = 0x2545_f491_4f6c_dd1du64;
            let mut rnd = move || {
                seed ^= seed << 13;
                seed ^= seed >> 7;
                seed ^= seed << 17;
                (seed >> 11) as f64 / (1u64 << 53) as f64 * 2.0 - 1.0
            };
            let sr = 48_000.0;
            let modes: Vec<BoardMode<R>> = (0..n_modes)
                .map(|i| BoardMode {
                    freq_hz: 40.0 + 9000.0 * (i as f64 / n_modes as f64),
                    sigma: 5.0 + 40.0 * rnd().abs(),
                    load: 0.0,
                    inputs: std::array::from_fn(|_| rnd()),
                    // Mic slots 0..5 only: the bank computes slots up to the last with a weight.
                    outputs: std::array::from_fn(|o| if o < MICS && o >= 5 { (0.0, 0.0) } else { (rnd(), rnd()) }),
                })
                .collect();
            let extra: Vec<Vec<(f64, f64)>> = (0..extra_modes).map(|_| (0..n_extra).map(|_| (rnd(), rnd())).collect()).collect();
            // Blocks of these lengths, the same inputs for every ISA.
            let lens = [1, 7, 63, 64, 33, 64];
            let blocks: Vec<Vec<Vec<f32>>> = lens
                .iter()
                .map(|&len| (0..R).map(|r| (0..64).map(|t| if t < len && active.contains(&r) { rnd() as f32 } else { 0.0 }).collect()).collect())
                .collect();
            let mut want = Vec::new();
            for (n, isa) in crate::modal::Isa::available().into_iter().enumerate() {
                let mut bank = BoardBank::<R>::with_extra(sr, &modes, &extra, 64);
                bank.set_isa(isa);
                // The reference's state, poles and gains, mode by mode.
                let chunks: Vec<Chunk<R>> = bank.parts.iter().flat_map(|p| p.chunks.iter().copied()).collect();
                let (mut zr, mut zi) = (vec![0.0f32; chunks.len() * LANES], vec![0.0f32; chunks.len() * LANES]);
                let mut got = Vec::new();
                for (&len, inputs) in lens.iter().zip(&blocks) {
                    let mut mics = vec![vec![0.0f32; 64]; MICS];
                    let mut dv = vec![vec![0.0f32; 64]; REGIONS];
                    let mut ex = vec![vec![0.0f32; 64]; n_extra];
                    {
                        let mut m: Vec<&mut [f32]> = mics.iter_mut().map(|v| &mut v[..]).collect();
                        bank.process(inputs, len, &mut m, disp.then_some(&mut dv[..]), (n_extra > 0).then_some(&mut ex[..]));
                    }
                    for b in mics.iter().chain(&dv).chain(&ex) {
                        got.extend_from_slice(&b[..len]);
                    }
                    for p in bank.probes() {
                        got.extend_from_slice(p);
                    }
                    if n > 0 {
                        continue;
                    }
                    // The reference, once (the first ISA).
                    let n_mics = 5;
                    let half = chunks.len().div_ceil(PARTS);
                    let ex_chunks = extra_modes.min(n_modes).div_ceil(LANES);
                    let w = |i: usize, o: usize| -> (f32, f32) {
                        if o < OUTPUTS {
                            modes.get(i).map_or((0.0, 0.0), |m| (m.outputs[o].0 as f32, m.outputs[o].1 as f32))
                        } else {
                            extra.get(i).filter(|_| i < n_modes).map_or((0.0, 0.0), |e| (e[o - OUTPUTS].0 as f32, e[o - OUTPUTS].1 as f32))
                        }
                    };
                    let (mut out, mut hz) = (vec![vec![0.0f32; len]; OUTPUTS + n_extra], vec![(vec![0.0f32; len], vec![0.0f32; len]); chunks.len() * LANES]);
                    for i in 0..chunks.len() * LANES {
                        let (c, l) = (&chunks[i / LANES], i % LANES);
                        for t in 0..len {
                            let mut u = 0.0f32;
                            for &r in active {
                                u += c.phi[r][l] * inputs[r][t];
                            }
                            let r = c.pr[l] * zr[i] - c.pi[l] * zi[i] + u;
                            let im = c.pr[l] * zi[i] + c.pi[l] * zr[i];
                            (zr[i], zi[i]) = (r, im);
                            (hz[i].0[t], hz[i].1[t]) = (r, im);
                        }
                    }
                    let computed = (0..n_mics).chain((MICS..OUTPUTS).filter(|_| disp)).chain(OUTPUTS..OUTPUTS + n_extra);
                    for o in computed {
                        for t in 0..len {
                            let mut a = [0.0f32; LANES];
                            for p in 0..PARTS {
                                let cs = p * half..((p + 1) * half).min(chunks.len());
                                let cs = if o < OUTPUTS { cs } else { cs.start..cs.end.min(ex_chunks) };
                                if cs.is_empty() {
                                    continue;
                                }
                                for l in 0..LANES {
                                    let mut s = 0.0f32;
                                    for c in cs.clone() {
                                        let (i, (wr, wi)) = (c * LANES + l, w(c * LANES + l, o));
                                        s += wr * hz[i].0[t] - wi * hz[i].1[t];
                                    }
                                    a[l] += s;
                                }
                            }
                            for wd in [8, 4, 2, 1] {
                                for l in 0..wd {
                                    a[l] += a[l + wd];
                                }
                            }
                            let mut f = 0.0f32;
                            if o < OUTPUTS {
                                for &r in active {
                                    f += bank.direct[o][r] * inputs[r][t];
                                }
                            }
                            out[o][t] = if o < OUTPUTS { 0.0 + (a[0] + f) } else { 0.0 + a[0] };
                        }
                    }
                    for o in (0..MICS).chain(BRIDGE..OUTPUTS).chain(OUTPUTS..OUTPUTS + n_extra) {
                        want.extend_from_slice(&out[o]);
                    }
                    for o in MICS..BRIDGE {
                        want.extend_from_slice(&out[o]);
                    }
                }
                assert_eq!(got.len(), want.len());
                for (k, (a, b)) in got.iter().zip(&want).enumerate() {
                    assert!(a.is_finite() && a.to_bits() == b.to_bits(), "{isa:?} R {R} value {k}: {a} vs {b}");
                }
            }
        }
        // The low bank's shape: inputs per key, one or many active.
        run::<LOW_INPUTS>(213, &[39], true, 5, 40);
        run::<LOW_INPUTS>(213, &[3, 17, 39, 40, 41, 90, 175], true, 5, 40);
        // The regions' banks, with and without the velocities.
        run::<REGIONS>(301, &[0, 7, 15], true, 3, 301);
        run::<REGIONS>(301, &(0..REGIONS).collect::<Vec<_>>(), false, 0, 0);
    }

    #[test]
    fn all_isas_are_bit_identical() {
        let sr = 48_000.0;
        let modes = board_modes(&Soundboard::new(SoundboardParams::GRAND_2M), sr);
        let mut inputs = vec![vec![0.0f32; 64]; REGIONS];
        for (r, x) in inputs.iter_mut().enumerate().filter(|(r, _)| r % 3 != 1) {
            for (t, v) in x.iter_mut().enumerate() {
                *v = (((t * 31 + r * 7) % 13) as f32 - 6.0) * 0.1;
            }
        }
        let mut reference: Option<Vec<f32>> = None;
        for isa in crate::modal::Isa::available() {
            let mut bank = BoardBank::new(sr, &modes, 64);
            bank.set_isa(isa);
            let mut out = Vec::new();
            for _ in 0..4 {
                let (mut m0, mut m1) = (vec![0.0f32; 64], vec![0.0f32; 64]);
                let mut disp = vec![vec![0.0f32; 64]; REGIONS];
                bank.process(&inputs, 64, &mut [&mut m0[..], &mut m1[..]], Some(&mut disp), None);
                out.extend(m0.into_iter().chain(m1).chain(disp.into_iter().flatten()));
            }
            match &reference {
                None => reference = Some(out),
                Some(r) => assert!(r.iter().zip(&out).all(|(a, b)| a.to_bits() == b.to_bits()), "{isa:?}"),
            }
        }
    }

    /// The default model with a small built board and the case's field.
    fn case_model(on: bool, exact_below: f64, per_mic: bool, forced: bool) -> crate::params::PianoModel {
        let mut m = crate::params::PianoModel::default();
        let p = m.soundboard.as_mut().unwrap();
        p.structure.enabled = true;
        p.structure.below = 3000.0;
        p.structure.air = true;
        p.exact_below = exact_below;
        p.outputs_per_mic = per_mic;
        p.case_field = true;
        p.case_field_builds = true;
        p.case_field_in_power = on;
        p.forced_radiation = forced;
        // The microphones in metres, as the instrument builds its board.
        *p = p.resolved();
        m
    }

    /// `case_field_in_power`: at the keys' fundamentals each output gets the
    /// two fields' power, where the drawn phases leave some keys many dB
    /// short, as the engine drives the modes (at the regions, the low ones at
    /// the keys, all at the keys) and as it is heard (the stereo mix, each
    /// microphone alone); no mode's level moves, and nothing without the
    /// switch.
    #[test]
    fn the_case_field_adds_in_power() {
        use crate::complex::C64;
        let sr = 48_000.0;
        // The bound (dB rms) of each: a microphone alone has only its own
        // phases to turn, where an ear mixes several microphones'.
        // The last two: the forced radiation's correction added to the bank,
        // at the coupled modes' own frequencies as the voices play it.
        for (exact_below, per_mic, forced, bound) in [
            (0.0, false, false, 1.5),
            (300.0, false, false, 1.5),
            (6000.0, false, false, 1.5),
            (0.0, true, false, 2.0),
            (6000.0, true, false, 2.5),
            (6000.0, false, true, 1.5),
            (6000.0, true, true, 2.5),
        ] {
            let board = |on| case_model(on, exact_below, per_mic, forced).board().unwrap();
            let (off, on) = (board(false), board(true));
            assert!(off.partials.is_empty() && on.partials.len() > 88);
            let (z, ..) = zones_for(&on, sr).unwrap();
            let mics = heard_mics(&on);
            let (a, b) = (board_modes(&off, sr), board_modes(&on, sr));
            for (a, b) in a.iter().zip(&b) {
                for (k, (x, y)) in a.outputs[..z.slots()].iter().zip(&b.outputs).enumerate() {
                    if k < z.count * z.mics {
                        assert_eq!(x, y, "the direct field moved");
                    } else {
                        assert!((x.0.hypot(x.1) - y.0.hypot(y.1)).abs() <= 1e-9 * x.0.hypot(x.1), "a mode's level moved");
                    }
                }
            }
            // The bank's own inputs: the profiles of the modes driven at the
            // keys, the regions' (their low band shared) for the others.
            let low = LowDrive::new(&on, &b, exact_below, sr);
            let keyed = low.as_ref().map_or(0, |l| l.n);
            let correction = forced.then(|| {
                let table = crate::note_model::PianoTable::with_resolution(&case_model(true, exact_below, per_mic, true), Some(&on), Some(&b), low.as_ref(), None, sr, Default::default());
                let freqs: Vec<f64> = table.notes().iter().map(|n| crate::forced::cluster_freqs(n)[0]).collect();
                (crate::forced::Forced::new(&on, sr).unwrap(), freqs)
            });
            let heard = |modes: &[BoardMode], from: usize, note: u8, slot: usize, w: f64| {
                let n = keyed.saturating_sub(from).min(modes.len());
                let key = low.as_ref().map(|l| l.key(note));
                let at_key = |i: usize, _: &BoardMode| low.as_ref().unwrap().inputs[from + i].iter().zip(key.as_ref().unwrap()).map(|(a, b)| a * b).sum::<f64>();
                let region = |r: usize| transfer(&modes[n..], r, slot, w, sr);
                let own = region(region_of(note));
                let rest = if keyed > 0 {
                    own
                } else {
                    let lp = crate::voice::share_lowpass(w, sr);
                    region_weights(note).iter().fold(C64::ZERO, |s, &(r, g)| s + region(r).scale(g as f64)) * lp + own * (C64::ONE - lp)
                };
                let low = if n > 0 { transfer_with(&modes[..n], at_key, slot, w, sr) } else { C64::ZERO };
                (low + rest) * mic_differentiator(w, sr)
            };
            let outputs = |h: &dyn Fn(usize) -> C64| if per_mic { (0..z.mics).map(h).collect() } else { stereo_mix(mics.as_slice(), h).to_vec() };
            let error = |modes: &[BoardMode]| {
                let mut modes = modes.to_vec();
                to_acceleration_weights(&mut modes, sr);
                let mut e = Vec::new();
                for &(note, w) in on.partials.iter().rev().take_while(|p| p.0 >= 48).filter(|p| p.1 < std::f64::consts::TAU * 3000.0) {
                    let (w, delta) = match &correction {
                        Some((forced, freqs)) => {
                            let f = freqs[note as usize - 21];
                            assert!((f * std::f64::consts::TAU / w).log2().abs() < 0.02, "key {note}: {f} Hz for {w} rad/s");
                            (f * std::f64::consts::TAU, forced.delta(note, &on.bridge_shapes(note), f))
                        }
                        None => (w, vec![C64::ZERO; z.mics]),
                    };
                    let delay = |q: usize| C64::polar(1.0, -w * (q * z.step) as f64 / sr);
                    let direct: Vec<C64> = (0..z.mics).map(|m| (0..z.count).fold(delta[m], |s, q| s + heard(&modes, 0, note, q * z.mics + m, w) * delay(q))).collect();
                    let case: Vec<C64> = (0..z.mics).map(|m| heard(&modes, 0, note, z.count * z.mics + m, w) * case_fill(&z, m, w, sr)).collect();
                    let mut power: Vec<f64> = outputs(&|m| direct[m]).iter().map(|x| x.norm_sqr()).collect();
                    for (i, mode) in modes.iter().enumerate() {
                        for q in 0..z.mics {
                            let x = heard(std::slice::from_ref(mode), i, note, z.count * z.mics + q, w);
                            for (p, x) in power.iter_mut().zip(outputs(&|m| if m == q { x } else { C64::ZERO })) {
                                *p += x.norm_sqr();
                            }
                        }
                    }
                    e.extend(outputs(&|m| direct[m] + case[m]).iter().zip(&power).map(|(h, p)| 10.0 * (h.norm_sqr() / p).log10()));
                }
                (e.iter().map(|x| x * x).sum::<f64>() / e.len() as f64).sqrt()
            };
            let (e0, e1) = (error(&a), error(&b));
            assert!(e1 < bound && e1 < 0.5 * e0, "exact_below {exact_below} per_mic {per_mic} forced {forced}: {e0} -> {e1} dB");
        }
    }

    /// With an output per microphone, the pan of the stereo mix, which
    /// nobody then hears, does not reach the microphones' own signals; in
    /// the stereo mix it does count.
    #[test]
    fn the_pan_leaves_separate_outputs_alone() {
        let modes = |per_mic: bool, pan: f64| {
            let mut m = case_model(true, 0.0, per_mic, false);
            m.soundboard.as_mut().unwrap().mics.as_mut_slice()[0].pan = pan;
            board_modes(&m.board().unwrap(), 48_000.0).iter().map(|m| m.outputs).collect::<Vec<_>>()
        };
        assert!(modes(true, -1.0) == modes(true, 0.0));
        assert!(modes(false, -1.0) != modes(false, 0.0));
    }

    /// Delayed by their own travel time, the zones (and the case's slot)
    /// sum to the plain radiation at each mode's frequency.
    #[test]
    fn zones_sum_to_the_plain_radiation() {
        let sr = 48_000.0;
        let mut model = crate::params::PianoModel::default();
        let p = model.soundboard.as_mut().unwrap();
        p.radiation_delays = true;
        p.case_field_builds = true;
        p.case_field = true;
        p.mics = crate::mics::Mics::new(&p.mics.as_slice()[..2]);
        let model = crate::params::PianoModel { soundboard: model.soundboard.map(|s| s.resolved()), ..model };
        let sb = model.board().unwrap();
        let (z, from, w) = zones_for(&sb, sr).unwrap();
        assert_eq!((z.mics, z.count, z.case), (2, 3, true));
        let zr = sb.radiation_zoned(from, w, z.count, z.case);
        let plain = sb.radiation();
        let per = z.count + 1;
        let (mut err, mut norm) = (0.0f64, 0.0f64);
        for (i, md) in sb.modes.iter().enumerate().take(400) {
            let k = md.omega / crate::soundboard::C0;
            for m in 0..z.mics {
                let sum = (0..per).fold(crate::complex::C64::ZERO, |s, q| {
                    let d = if q < z.count { q as f64 * w } else { 0.0 };
                    s + zr[i][m * per + q] * crate::complex::C64::polar(1.0, -k * d)
                });
                err = err.max((sum - plain[i][m]).norm());
                norm = norm.max(plain[i][m].norm());
            }
        }
        assert!(err < 1e-6 * norm, "{err} against {norm}");
    }

    /// The fold delays each zone by whole samples and passes the case's slot
    /// through an all-pass: an impulse comes out with all its energy.
    #[test]
    fn the_fold_delays_zones_and_keeps_the_case_energy() {
        let zones = Zones { mics: 2, count: 2, step: 5, case: true, case_time: 4.6e-3 * 48_000.0 };
        let mut fold = ZoneFold::new(zones, 64);
        let (mut zone_out, mut case_e) = (Vec::new(), 0.0f64);
        for b in 0..200 {
            let mut slots: Vec<Vec<f32>> = vec![vec![0.0; 64]; zones.slots()];
            if b == 0 {
                slots[2][0] = 1.0; // zone 1 of mic 0
                slots[5][0] = 1.0; // the case of mic 1
            }
            fold.fold(&mut slots, 64);
            zone_out.extend_from_slice(&slots[0]);
            case_e += slots[1].iter().map(|x| (*x as f64).powi(2)).sum::<f64>();
            assert!(slots[2..].iter().all(|s| s.iter().all(|&x| x == 0.0)));
        }
        assert_eq!(zone_out.iter().position(|&x| x != 0.0), Some(5));
        assert!((case_e - 1.0).abs() < 1e-3, "{case_e}");
    }

    /// A microphone far from the board, listed first, has nothing in its
    /// zone 0: the board must not fall asleep while it still rings there.
    #[test]
    fn a_far_first_microphone_keeps_the_board_awake() {
        let sr = 48_000.0;
        let mut model = crate::params::PianoModel::default();
        let p = model.soundboard.as_mut().unwrap();
        p.radiation_delays = true;
        p.mics_relative = false;
        p.mics = crate::mics::Mics::pair((0.5, 0.5, 3.0), (0.5, 0.5, 0.25));
        let model = crate::params::PianoModel { soundboard: model.soundboard.map(|s| s.resolved()), ..model };
        let sb = model.board().unwrap();
        let (z, ..) = zones_for(&sb, sr).unwrap();
        let modes = board_modes(&sb, sr);
        assert!(modes.iter().all(|m| m.outputs[0] == (0.0, 0.0)), "zone 0 of the far microphone should be empty");
        let mut bank = BoardBank::new(sr, &modes, 64);
        bank.set_zones(&z);
        let mut inputs = vec![vec![0.0f32; 64]; REGIONS];
        inputs[5][0] = 1.0;
        let mut slots = vec![vec![0.0f32; 64]; z.slots()];
        let mut refs: Vec<&mut [f32]> = slots.iter_mut().map(|v| &mut v[..]).collect();
        bank.process(&inputs, 64, &mut refs, None, None);
        assert!(slots.iter().skip(1).any(|s| s.iter().any(|&x| x != 0.0)));
        assert!(bank.energy() > 0.0);
    }

    /// A bank no microphone hears (its modes carry probe and bridge weights
    /// only) has no energy at the mics, ringing or not: it never keeps the
    /// board awake.
    #[test]
    fn a_bank_without_microphones_has_no_energy() {
        let sr = 48_000.0;
        let sb = crate::params::PianoModel::default().board().unwrap();
        let mut modes = board_modes(&sb, sr);
        for m in &mut modes {
            m.outputs[..MICS].fill((0.0, 0.0));
        }
        assert!(modes.iter().any(|m| m.outputs[MICS] != (0.0, 0.0)), "the probes should hear the board");
        let mut bank = BoardBank::new(sr, &modes, 64);
        let mut inputs = vec![vec![0.0f32; 64]; REGIONS];
        inputs[5][0] = 1.0;
        let mut disp = vec![vec![0.0f32; 64]; REGIONS];
        bank.process(&inputs, 64, &mut [], Some(&mut disp), None);
        assert!(disp.iter().any(|d| d.iter().any(|&x| x != 0.0)), "the bank should ring");
        assert_eq!(bank.energy(), 0.0);
    }

    /// A board with the switches set, its mics `mics` (absolute).
    fn switched_board(delays: bool, case: bool, mics: crate::mics::Mics) -> crate::soundboard::Soundboard {
        let mut model = crate::params::PianoModel::default();
        let p = model.soundboard.as_mut().unwrap();
        p.radiation_delays = delays;
        p.case_field_builds = case;
        p.case_field |= case;
        p.mics_relative = false;
        p.mics = mics;
        let model = crate::params::PianoModel { soundboard: model.soundboard.map(|s| s.resolved()), ..model };
        model.board().unwrap()
    }

    /// Mean of `heard_power` over 400–630 Hz at region 0, dB.
    fn band_db(modes: &[BoardMode], zones: Option<&Zones>, n_mics: usize, sr: f64) -> f64 {
        let fs: Vec<f64> = (0..=46).map(|k| 400.0 + 5.0 * k as f64).collect();
        let s: f64 = fs.iter().map(|f| heard_power(modes, zones, n_mics, 0, std::f64::consts::TAU * f, sr)).sum();
        10.0 * (s / fs.len() as f64).log10()
    }

    /// The point-driven diagnostics hear the switches; `board_modes_at`
    /// (the frame's path) keeps the plain radiation.
    #[test]
    fn point_diagnostics_hear_the_radiation_switches() {
        let sr = 48_000.0;
        let pair = crate::mics::Mics::pair((0.6, 0.5, 0.4), (1.4, 0.9, 0.4));
        let pts = [(0.8, 0.6); REGIONS];
        let w = std::f64::consts::TAU * 500.0;
        let off = switched_board(false, false, pair);
        let on = switched_board(true, false, pair);
        let z = zones_for(&on, sr).map(|z| z.0);
        assert!(z.is_some_and(|z| z.count > 1));
        let plain = board_modes_at(&off, &pts, sr);
        let heard_off = board_modes_heard_at(&off, &pts, sr);
        let heard_on = board_modes_heard_at(&on, &pts, sr);
        let frame_on = board_modes_at(&on, &pts, sr);
        for m in 0..2 {
            let a = mic_transfer(&plain, 0, m, w, sr);
            // Switches off: the same modes, bit for bit.
            assert_eq!(a, mic_transfer_folded(&heard_off, None, 0, m, w, sr));
            // The frame's path stays unzoned with the switches on.
            assert_eq!(a, mic_transfer(&frame_on, 0, m, w, sr));
            // The heard one moves with them.
            let b = mic_transfer_folded(&heard_on, z.as_ref(), 0, m, w, sr);
            assert!((b - a).norm() > 1e-3 * a.norm(), "{a:?} {b:?}");
        }
    }

    /// One microphone and four zones: only that microphone's slots count,
    /// and the zoned power stays near the plain one.
    #[test]
    fn one_microphone_sums_only_its_own_slots() {
        let sr = 48_000.0;
        let one = crate::mics::Mics::new(&[crate::mics::Mic::omni((0.8, 0.6, 0.4))]);
        let on = switched_board(true, false, one);
        let off = switched_board(false, false, one);
        let z = zones_for(&on, sr).map(|z| z.0);
        assert!(z.is_some_and(|z| z.mics == 1 && z.count == MAX_ZONES), "{:?}", z.map(|z| z.count));
        assert_eq!(heard_mics(&on).len(), 1);
        let zoned = board_modes(&on, sr);
        let plain = board_modes(&off, sr);
        let heard = band_db(&zoned, z.as_ref(), 1, sr);
        let reference = band_db(&plain, None, 1, sr);
        assert!((heard - reference).abs() < 1.0, "{heard} against {reference}");
        // Counting slot 1 as a second microphone would add mic 0's shifted zones.
        assert!(band_db(&zoned, z.as_ref(), 2, sr) > heard + 0.5);
    }

    /// The stereo pair mixes each physical microphone's folded transfer by
    /// its gain and pan, as the engine's output does.
    #[test]
    fn the_stereo_transfer_mixes_by_gain_and_pan() {
        let sr = 48_000.0;
        let mut left = crate::mics::Mic::omni((0.6, 0.5, 0.4));
        left.pan = -1.0;
        left.gain_db = -6.0;
        let mut right = crate::mics::Mic::omni((1.4, 0.9, 0.4));
        right.pan = 1.0;
        let sb = switched_board(true, true, crate::mics::Mics::new(&[left, right]));
        let z = zones_for(&sb, sr).map(|z| z.0);
        let modes = board_modes(&sb, sr);
        let mics = heard_mics(&sb);
        for f in [120.0, 500.0, 2000.0] {
            let w = std::f64::consts::TAU * f;
            let [l, r] = stereo_transfer(&modes, z.as_ref(), mics.as_slice(), 3, w, sr);
            let hl = mic_transfer_folded(&modes, z.as_ref(), 3, 0, w, sr).scale(10f64.powf(-6.0 / 20.0));
            let hr = mic_transfer_folded(&modes, z.as_ref(), 3, 1, w, sr);
            assert!((l - hl).norm() <= 1e-12 * hl.norm() && (r - hr).norm() <= 1e-12 * hr.norm());
        }
    }

    /// One zone is the plain radiation: the zoned comparison, mixed like
    /// the render, matches the reference (one mic hard left at −12 dB).
    #[test]
    fn one_zone_is_the_plain_transfer() {
        let sr = 48_000.0;
        let mut mic = crate::mics::Mic::omni((0.8, 0.6, 0.4));
        mic.pan = -1.0;
        mic.gain_db = -12.0;
        let sb = switched_board(false, false, crate::mics::Mics::new(&[mic]));
        let mics = heard_mics(&sb);
        let mut modes = board_modes(&sb, sr);
        to_acceleration_weights(&mut modes, sr);
        let omegas: Vec<f64> = [150.0, 700.0, 3000.0].iter().map(|f| std::f64::consts::TAU * f).collect();
        let r = 4;
        let zoned = zoned_mic_transfers(&sb, 0.0, 10.0, 1, r, &omegas, sr);
        for (hw, &w) in zoned.iter().zip(&omegas) {
            assert_eq!(hw.len(), 1);
            let [a, b] = stereo_mix(mics.as_slice(), |m| hw[m]);
            let [pa, pb] = stereo_transfer(&modes, None, mics.as_slice(), r, w, sr);
            assert!((a - pa).norm() <= 1e-9 * pa.norm(), "{a:?} {pa:?}");
            assert!(b.norm() == 0.0 && pb.norm() == 0.0);
            let plain = mic_transfer(&modes, r, 0, w, sr).scale(10f64.powf(-12.0 / 20.0));
            assert!((pa - plain).norm() <= 1e-12 * plain.norm());
        }
    }

    /// A mic given relative to the board or in metres, once resolved, is
    /// the same mic: same zones, same transfer.
    #[test]
    fn relative_and_absolute_mics_hear_alike() {
        let sr = 48_000.0;
        let mut p = crate::params::PianoModel::default().soundboard.unwrap();
        p.radiation_delays = true;
        let (a, b) = (p.a, p.b);
        let at = |rel: bool, m: (f64, f64, f64)| {
            let mut q = p;
            q.mics_relative = rel;
            q.mics = crate::mics::Mics::new(&[crate::mics::Mic::omni(m)]);
            crate::soundboard::Soundboard::new(q.resolved())
        };
        let rel = at(true, (0.4, 0.4, 0.4));
        let abs = at(false, (0.4 * a, 0.4 * b, 0.4));
        let (zr, za) = (zones_for(&rel, sr).map(|z| z.0), zones_for(&abs, sr).map(|z| z.0));
        assert_eq!(zr.map(|z| (z.count, z.step)), za.map(|z| (z.count, z.step)));
        assert!(zr.is_some_and(|z| z.count > 1));
        let (mr, ma) = (board_modes(&rel, sr), board_modes(&abs, sr));
        let (hr, ha) = (band_db(&mr, zr.as_ref(), 1, sr), band_db(&ma, za.as_ref(), 1, sr));
        assert!((hr - ha).abs() < 1e-9, "{hr} against {ha}");
    }

    /// Microphones under a grand hear the back face directly: the zones
    /// span those paths too.
    #[test]
    fn microphones_below_the_board_get_their_zones() {
        let sr = 48_000.0;
        let mut model = crate::params::PianoModel::default();
        let p = model.soundboard.as_mut().unwrap();
        p.radiation_delays = true;
        p.mics_relative = false;
        p.mics = crate::mics::Mics::pair((0.6, 0.5, -0.4), (1.4, 0.9, -0.4));
        let model = crate::params::PianoModel { soundboard: model.soundboard.map(|s| s.resolved()), ..model };
        let sb = model.board().unwrap();
        let (lo, hi) = sb.mic_path_range();
        assert!(lo >= 0.4 && hi > lo, "{lo} {hi}");
        assert!(zones_for(&sb, sr).is_some_and(|(z, ..)| z.count > 1));
    }

    /// The folded transfer is what the bank, the fold and the engine's
    /// differentiator give a sine at the region.
    #[test]
    fn the_folded_transfer_is_what_the_microphone_hears() {
        let sr = 48_000.0;
        let mut model = crate::params::PianoModel::default();
        let p = model.soundboard.as_mut().unwrap();
        p.radiation_delays = true;
        p.case_field_builds = true;
        p.case_field = true;
        p.mics = crate::mics::Mics::new(&p.mics.as_slice()[..2]);
        let model = crate::params::PianoModel { soundboard: model.soundboard.map(|s| s.resolved()), ..model };
        let mut sb = model.board().unwrap();
        for m in sb.modes.iter_mut() {
            m.air = 0.01;
        }
        let (z, ..) = zones_for(&sb, sr).unwrap();
        assert!(z.count > 1 && z.case);
        let mut modes = board_modes(&sb, sr);
        to_acceleration_weights(&mut modes, sr);
        assert!(modes.iter().any(|m| m.outputs[z.count * z.mics] != (0.0, 0.0)), "the case's slot should hold the field");
        let r = 6;
        for f in [700.0, 2500.0] {
            let w = std::f64::consts::TAU * f;
            let h = mic_transfer_folded(&modes, Some(&z), r, 1, w, sr);
            let mut bank = BoardBank::new(sr, &modes, 256);
            let mut fold = ZoneFold::new(z, 256);
            let mut inputs = vec![vec![0.0f32; 256]; REGIONS];
            let mut slots = vec![vec![0.0f32; 256]; z.slots()];
            let (mut last, mut err, mut refp) = (0.0f32, 0.0f64, 0.0f64);
            for blk in 0..400 {
                for (t, x) in inputs[r].iter_mut().enumerate() {
                    *x = (w * (blk * 256 + t) as f64 / sr).cos() as f32;
                }
                slots.iter_mut().for_each(|s| s.fill(0.0));
                let mut refs: Vec<&mut [f32]> = slots.iter_mut().map(|v| &mut v[..]).collect();
                bank.process(&inputs, 256, &mut refs, None, None);
                fold.fold(&mut slots, 256);
                for t in 0..256 {
                    let y = (slots[1][t] - last) as f64 * sr;
                    last = slots[1][t];
                    if blk >= 380 {
                        let want = (h * crate::complex::C64::polar(1.0, w * (blk * 256 + t) as f64 / sr)).re;
                        err += (y - want).powi(2);
                        refp += want * want;
                    }
                }
            }
            assert!(err / refp < 1e-3, "{f} Hz: relative error {}", err / refp);
        }
    }
}
