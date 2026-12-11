//! Loudness of a stationary sound, in sones, by Zwicker's method
//! (ISO 532-1:2017, method for stationary sounds, free field).
//!
//! This is a port of `loudness_zwst_freq` from MoSQITo 1.2.1
//! (<https://github.com/Eomys/MoSQITo>, Copyright Eomys, Apache License 2.0,
//! whose text is in `crates/piano-compare/LICENSE-MoSQITo-Apache-2.0`),
//! with the pieces it calls: the third-octave synthesis of `noct_synthesis`
//! (third-order Butterworth band filters applied to a fine spectrum),
//! `_main_loudness` (core loudness of the 20 critical bands) and
//! `_calc_slopes` (upper slopes of the specific-loudness pattern and its
//! integral over 0-24 Bark). The tables are copied from MoSQITo's sources.
//!
//! Two places differ from MoSQITo on purpose:
//! - The fine spectrum is the exact RMS spectrum of the segment (real FFT, no
//!   window, scaled so that the bin powers sum to the mean square of the
//!   signal, Parseval; a segment cut from a longer sound is tapered first,
//!   [`taper`]). MoSQITo's `comp_spectrum` applies a Hann window normalised
//!   by its sum and multiplies by 1.42: a steady sound's power reads 1.8 dB
//!   high (a 40 dB SPL 1 kHz tone gives 1.16 sone instead of 1), and a
//!   decaying one's is off by an amount that depends on its envelope (the
//!   Hann window weighs the segment's middle, not its start). Fed the same
//!   spectrum, the two give the same loudness.
//! - The equal-loudness correction of the bands below 315 Hz picks the level
//!   range as ISO 532-1's reference program does (the last range applies to
//!   every level above the seventh). MoSQITo's vectorised version applies no
//!   correction in that last range (levels of roughly 100-120 dB in the
//!   25-250 Hz bands); below it the two agree.

use realfft::RealFftPlanner;

/// Loudness N in sones of the sound pressure `p` (pascals, one channel, the
/// segment already cut) sampled at `sr` Hz, free field. ISO 532-1 asks for
/// 48 kHz; another rate works as long as the 12.5 kHz band fits under
/// Nyquist, else the bands above it count as silent. Returns NaN when a band
/// between 25 and 250 Hz exceeds 120 dB, where the method is not defined.
pub fn sones(p: &[f64], sr: f64) -> f64 {
    let n = p.len();
    if n < 2 {
        return 0.0;
    }
    let mut planner = RealFftPlanner::<f64>::new();
    let fft = planner.plan_fft_forward(n);
    let mut input = p.to_vec();
    let mut spectrum = fft.make_output_vec();
    fft.process(&mut input, &mut spectrum).expect("buffer lengths come from the plan");
    // RMS power per bin: |X_k|^2 / n^2, doubled for the bins that stand for
    // both a positive and a negative frequency.
    let scale = 1.0 / (n as f64 * n as f64);
    let power: Vec<f64> = spectrum
        .iter()
        .enumerate()
        .map(|(k, c)| {
            let one_sided = k == 0 || (n.is_multiple_of(2) && k == n / 2);
            c.norm_sqr() * scale * if one_sided { 1.0 } else { 2.0 }
        })
        .collect();
    sones_of_power_spectrum(&power, sr / n as f64, sr)
}

/// Loudness level in phons of a loudness of `n` sones: 40 + 10 log2 N for
/// N >= 1, 40 (N + 0.0005)^0.35 below, never under 3 phons (ISO 532-1 /
/// DIN 45631; MoSQITo's `sone_to_phon` leaves out the 0.0005). An undefined
/// loudness (NaN, from [`sones`] past the method's range) stays undefined:
/// it must not read as silence.
pub fn phons(n: f64) -> f64 {
    if n.is_nan() {
        f64::NAN
    } else if n >= 1.0 {
        40.0 + 10.0 * n.log2()
    } else {
        (40.0 * (n.max(0.0) + 0.0005).powf(0.35)).max(3.0)
    }
}

/// Tapers a segment cut out of a longer sound: a raised-cosine rise over its
/// first `rise` samples and fall over its last `fall`, the whole scaled so
/// that a steady sound keeps its mean square. [`sones`] reads the segment as
/// one period of a periodic sound; cut bare, the jump between its two ends
/// spreads a low note's energy into the higher, more audible bands (a 55 Hz
/// tone at 80 dB SPL read 64 or 78 phons over 0.3 s depending on its phase
/// at the cut).
pub fn taper(p: &mut [f64], rise: usize, fall: usize) {
    let n = p.len();
    if n == 0 {
        return;
    }
    let (rise, fall) = (rise.min(n / 2), fall.min(n / 2));
    let w = |i: usize| -> f64 {
        let ramp = |j: usize, len: usize| 0.5 - 0.5 * (std::f64::consts::PI * (j as f64 + 0.5) / len as f64).cos();
        if i < rise {
            ramp(i, rise)
        } else if i >= n - fall {
            ramp(n - 1 - i, fall)
        } else {
            1.0
        }
    };
    let energy: f64 = (0..n).map(|i| w(i).powi(2)).sum();
    let g = (n as f64 / energy).sqrt();
    for (i, v) in p.iter_mut().enumerate() {
        *v *= w(i) * g;
    }
}

/// Loudness from a fine power spectrum: `power[k]` is the mean-square
/// pressure (Pa^2) at `k * bin_hz`.
fn sones_of_power_spectrum(power: &[f64], bin_hz: f64, sr: f64) -> f64 {
    let levels = third_octave_levels(power, bin_hz, sr);
    match main_loudness(&levels) {
        Some(nm) => calc_slopes(&nm),
        None => f64::NAN,
    }
}

/// Number of third-octave bands, 25 Hz to 12.5 kHz.
const N_BANDS: usize = 28;

/// Third-octave band levels in dB re 20 uPa, 25 Hz to 12.5 kHz, as
/// MoSQITo's `noct_synthesis(spectrum, freqs, fmin=24, fmax=12600)` followed
/// by `amp2db(., ref=2e-5)`: each band is a third-order Butterworth band-pass
/// (ANSI S1.11 order-3 design, digital by the bilinear transform as
/// scipy's `butter` makes it) whose squared magnitude weights the fine
/// spectrum. The magnitude is written in closed form: with t = tan(pi f / sr)
/// and t1, t2 the prewarped band edges, |H|^2 = 1 / (1 + W^6),
/// W = |t1 t2 - t^2| / ((t2 - t1) t), which is what `sosfreqz` evaluates.
fn third_octave_levels(power: &[f64], bin_hz: f64, sr: f64) -> [f64; N_BANDS] {
    let nyquist = sr / 2.0;
    // Bins strictly between DC and Nyquist: the band-passes are zero at both.
    let bins: Vec<(f64, f64)> = power
        .iter()
        .enumerate()
        .filter_map(|(k, &pw)| {
            let f = k as f64 * bin_hz;
            (k > 0 && f < nyquist && pw > 0.0).then(|| ((std::f64::consts::PI * f / sr).tan(), pw))
        })
        .collect();
    let mut levels = [0.0; N_BANDS];
    for (b, level) in levels.iter_mut().enumerate() {
        // Exact centre frequencies, base 10 (ANSI S1.1): 1000 * 10^(k/10),
        // k = -16 (25 Hz) .. 11 (12.5 kHz).
        let fc = 1000.0 * 10f64.powf((b as f64 - 16.0) / 10.0);
        // _filter_bandwidth with n = 3 bands per octave, filter order N = 3.
        let f1 = fc / 2f64.powf(1.0 / 6.0);
        let f2 = fc * 2f64.powf(1.0 / 6.0);
        let qr = fc / (f2 - f1);
        let order = 3.0;
        let qd = (std::f64::consts::PI / 2.0 / order) / (std::f64::consts::PI / 2.0 / order).sin() * qr;
        let alpha = (1.0 + (1.0 + 4.0 * qd * qd).sqrt()) / 2.0 / qd;
        let mut sum = 0.0;
        // noct_synthesis drops the bands whose upper edge passes Nyquist.
        if f2 <= nyquist {
            let t1 = (std::f64::consts::PI * fc / alpha / sr).tan();
            let t2 = (std::f64::consts::PI * fc * alpha / sr).tan();
            for &(t, pw) in &bins {
                let w = (t1 * t2 - t * t).abs() / ((t2 - t1) * t);
                sum += pw / (1.0 + w.powi(6));
            }
        }
        // amp2db replaces a zero amplitude by 2e-12.
        let amp = if sum > 0.0 { sum.sqrt() } else { 2e-12 };
        *level = 20.0 * (amp / 2e-5).log10();
    }
    levels
}

// Tables of _main_loudness.py (names and meaning after Zwicker 1991).

/// Ranges of third-octave levels for the low-frequency correction along the
/// equal-loudness contours.
const RAP: [f64; 8] = [45.0, 55.0, 65.0, 71.0, 80.0, 90.0, 100.0, 120.0];
/// Reduction of the third-octave levels below 315 Hz in each range of RAP.
const DLL: [[f64; 11]; 8] = [
    [-32.0, -24.0, -16.0, -10.0, -5.0, 0.0, -7.0, -3.0, 0.0, -2.0, 0.0],
    [-29.0, -22.0, -15.0, -10.0, -4.0, 0.0, -7.0, -2.0, 0.0, -2.0, 0.0],
    [-27.0, -19.0, -14.0, -9.0, -4.0, 0.0, -6.0, -2.0, 0.0, -2.0, 0.0],
    [-25.0, -17.0, -12.0, -9.0, -3.0, 0.0, -5.0, -2.0, 0.0, -2.0, 0.0],
    [-23.0, -16.0, -11.0, -7.0, -3.0, 0.0, -4.0, -1.0, 0.0, -1.0, 0.0],
    [-20.0, -14.0, -10.0, -6.0, -3.0, 0.0, -4.0, -1.0, 0.0, -1.0, 0.0],
    [-18.0, -12.0, -9.0, -6.0, -2.0, 0.0, -3.0, -1.0, 0.0, -1.0, 0.0],
    [-15.0, -10.0, -8.0, -4.0, -2.0, 0.0, -3.0, -1.0, 0.0, -1.0, 0.0],
];
/// Critical-band level at the absolute threshold, without the transmission
/// of the ear.
const LTQ: [f64; 20] = [30.0, 18.0, 12.0, 8.0, 7.0, 6.0, 5.0, 4.0, 3.0, 3.0, 3.0, 3.0, 3.0, 3.0, 3.0, 3.0, 3.0, 3.0, 3.0, 3.0];
/// Transmission of the ear (free field).
const A0: [f64; 20] = [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, -0.5, -1.6, -3.2, -5.4, -5.6, -4.0, -1.5, 2.0, 5.0, 12.0];
/// Adaptation of the third-octave levels to the critical-band levels.
const DCB: [f64; 20] = [-0.25, -0.6, -0.8, -0.8, -0.5, 0.0, 0.5, 1.1, 1.5, 1.7, 1.8, 1.8, 1.7, 1.6, 1.4, 1.2, 0.8, 0.5, 0.0, -0.5];

/// Core loudness of the 20 critical bands (and a 21st at zero), from the 28
/// third-octave levels, free field (_main_loudness). None when a band from
/// 25 to 250 Hz exceeds 120 dB, beyond the tables.
fn main_loudness(levels: &[f64; N_BANDS]) -> Option<[f64; 21]> {
    if levels[..11].iter().any(|&l| l > 120.0) {
        return None;
    }
    // Levels below 315 Hz corrected along the equal-loudness contours, as
    // intensities. The range is the first whose bound the level does not
    // pass, the last one otherwise (ISO 532-1 reference program).
    let mut ti = [0.0; 11];
    for (j, t) in ti.iter_mut().enumerate() {
        let l = levels[j];
        let mut i = 0;
        while i < RAP.len() - 1 && l > RAP[i] - DLL[i][j] {
            i += 1;
        }
        *t = 10f64.powf((l + DLL[i][j]) / 10.0);
    }
    // Levels of the first three critical bands.
    let gi = [ti[0..6].iter().sum::<f64>(), ti[6..9].iter().sum(), ti[9..11].iter().sum()];
    let mut le = [0.0; 20];
    le.copy_from_slice(&levels[8..]);
    for (l, &g) in le.iter_mut().zip(&gi) {
        *l = if g > 0.0 { 10.0 * g.log10() } else { 0.0 };
    }
    let s = 0.25;
    let mut nm = [0.0; 21];
    for i in 0..20 {
        let mut l = le[i] - A0[i];
        if l > LTQ[i] {
            l -= DCB[i];
            let mp1 = 0.0635 * 10f64.powf(0.025 * LTQ[i]);
            let mp2 = (1.0 - s + s * 10f64.powf(0.1 * (l - LTQ[i]))).powf(0.25) - 1.0;
            nm[i] = (mp1 * mp2).max(0.0);
        }
    }
    // Lowest critical band: the absolute threshold varies within it.
    let korry = 0.4 + 0.32 * nm[0].powf(0.2);
    if korry <= 1.0 {
        nm[0] *= korry;
    }
    Some(nm)
}

// Tables of _calc_slopes.py.

/// Upper limits of the approximated critical bands, in Bark.
const ZUP: [f64; 21] = [0.9, 1.8, 2.8, 3.5, 4.4, 5.4, 6.6, 7.9, 9.2, 10.6, 12.3, 13.8, 15.2, 16.7, 18.1, 19.3, 20.6, 21.8, 22.7, 23.6, 24.0];
/// Ranges of specific loudness that set the steepness of the upper slopes.
const RNS: [f64; 18] = [21.5, 18.0, 15.1, 11.5, 9.0, 6.1, 4.4, 3.1, 2.13, 1.36, 0.82, 0.42, 0.3, 0.22, 0.15, 0.1, 0.035, 0.0];
/// Steepness of the upper slopes for the ranges RNS, by critical band.
const USL: [[f64; 8]; 18] = [
    [13.0, 8.2, 6.3, 5.5, 5.5, 5.5, 5.5, 5.5],
    [9.0, 7.5, 6.0, 5.1, 4.5, 4.5, 4.5, 4.5],
    [7.8, 6.7, 5.6, 4.9, 4.4, 3.9, 3.9, 3.9],
    [6.2, 5.4, 4.6, 4.0, 3.5, 3.2, 3.2, 3.2],
    [4.5, 3.8, 3.6, 3.2, 2.9, 2.7, 2.7, 2.7],
    [3.7, 3.0, 2.8, 2.35, 2.2, 2.2, 2.2, 2.2],
    [2.9, 2.3, 2.1, 1.9, 1.8, 1.7, 1.7, 1.7],
    [2.4, 1.7, 1.5, 1.35, 1.3, 1.3, 1.3, 1.3],
    [1.95, 1.45, 1.3, 1.15, 1.1, 1.1, 1.1, 1.1],
    [1.5, 1.2, 0.94, 0.86, 0.82, 0.82, 0.82, 0.82],
    [0.72, 0.67, 0.64, 0.63, 0.62, 0.62, 0.62, 0.62],
    [0.59, 0.53, 0.51, 0.5, 0.42, 0.42, 0.42, 0.42],
    [0.4, 0.33, 0.26, 0.24, 0.24, 0.22, 0.22, 0.22],
    [0.27, 0.21, 0.2, 0.18, 0.17, 0.17, 0.17, 0.17],
    [0.16, 0.15, 0.14, 0.12, 0.11, 0.11, 0.11, 0.11],
    [0.12, 0.11, 0.1, 0.08, 0.08, 0.08, 0.08, 0.08],
    [0.09, 0.08, 0.07, 0.06, 0.06, 0.06, 0.06, 0.05],
    [0.06, 0.05, 0.03, 0.02, 0.02, 0.02, 0.02, 0.02],
];
/// int32(ZUP * 10): the row of the 0.1-Bark grid where each band ends.
const ZUP_ROW: [usize; 21] = [9, 18, 28, 35, 44, 54, 66, 79, 92, 106, 123, 138, 152, 167, 181, 193, 206, 218, 227, 236, 240];
/// Rows of the 0.1-Bark grid, 0 to 24 Bark.
const N_ROWS: usize = 240;

/// numpy's round(x, 8), which MoSQITo applies before comparing.
fn round8(x: f64) -> f64 {
    (x * 1e8).round_ties_even() / 1e8
}

/// _get_rns_index for one value: the number of RNS ranges above it (or at
/// or above it with `equal_too`), 17 at most.
fn rns_index(v: f64, equal_too: bool) -> usize {
    let v = round8(v);
    let count = RNS
        .iter()
        .filter(|&&r| if equal_too { v <= round8(r) } else { v < round8(r) })
        .count();
    count.min(17)
}

/// Total loudness from the core loudness: the specific-loudness pattern
/// with its upper slopes, integrated over the critical-band rate, rounded
/// as ISO 532-1 does (to 0.001 sone up to 16 sones, 0.01 above).
///
/// This follows MoSQITo's `_calc_slopes` step by step for one column,
/// including its Python indexing at -1 (row -1 of the grid is row 239,
/// band -1 of `zup_ea` is 0, column -1 of the steepness table is its last),
/// so that the result is the same to rounding.
fn calc_slopes(nm: &[f64; 21]) -> f64 {
    // zup_ea[i] with zup_ea[-1] = 0 (MoSQITo appends a zero).
    let row_end = |i: isize| if i < 0 { 0 } else { ZUP_ROW[i as usize] };
    // usl_reshaped[row, col]: columns 8..20 repeat column 7; col -1 is 20.
    let usl = |row: usize, col: isize| USL[row][if col < 0 { 7 } else { (col as usize).min(7) }];
    let prev_row = |j: usize| if j == 0 { N_ROWS - 1 } else { j - 1 };

    let rns_ind: Vec<usize> = nm.iter().map(|&v| rns_index(v, false)).collect();
    let mut dz_band = [0.0; 21];
    for i in 0..21 {
        dz_band[i] = ZUP[i] - ZUP[(i + 20) % 21];
    }
    dz_band[0] = ZUP[1];
    dz_band[1] = ZUP[1];

    let mut n2 = [1.0; N_ROWS];
    let mut z2 = [1.0; N_ROWS];
    let mut slope = [1.0; N_ROWS];
    let mut dz = [1.0; N_ROWS];
    let mut rns_val = [1.0; N_ROWS];
    for i in 0..21 {
        for j in row_end(i as isize - 1)..row_end(i as isize) {
            n2[j] = nm[i];
            dz[j] = dz_band[i];
            z2[j] = ZUP[i];
            slope[j] = usl(rns_ind[i], i as isize);
            rns_val[j] = RNS[rns_ind[i]];
        }
    }

    let mut total = 0.0;
    let mut n1 = 0.0;
    let mut z1 = 0.0;
    for i in 0..21 {
        let band = i as isize;
        let j0 = row_end(band - 1);
        let idx = rns_index(n2[prev_row(j0)], false);
        rns_val[j0] = RNS[idx];
        slope[j0] = usl(idx, band - 1);

        let mut falling = round8(n2[prev_row(j0)]) > round8(nm[i]);
        if !falling {
            total += n2[j0] * (z2[j0] - z1);
            n1 = n2[j0];
            z1 = z2[j0];
            continue;
        }
        let m = rns_val[prev_row(j0)].max(nm[i]);
        z2[j0] = ((n1 - m) / slope[j0] + z1).min(ZUP[i]);
        dz[j0] = z2[j0] - z1;
        n2[j0] = n1 - dz[j0] * slope[j0];
        total += dz[j0] * (n1 + n2[j0]) / 2.0;

        let mut z = ZUP[(i + 20) % 21] + 0.1;
        let mut last = j0;
        let mut past_z2 = false;
        for j in j0..row_end(band) {
            last = j;
            if j != j0 {
                z2[j] = z2[j - 1];
                n2[j] = n2[j - 1];
                dz[j] = dz[j - 1];
                slope[j] = slope[j - 1];
                rns_val[j] = rns_val[j - 1];
            }
            past_z2 = round8(z2[j]) <= round8(z);
            if past_z2 {
                let idx = rns_index(n2[j], true);
                rns_val[j] = RNS[idx];
                slope[j] = usl(idx, band - 1);
                n1 = n2[j];
                z1 = z2[j];
                if round8(n1) <= round8(nm[i]) {
                    n2[j] = nm[i];
                    z2[j] = ZUP[i];
                    dz[j] = z2[j] - z1;
                    total += n2[j] * (z2[j] - z1);
                    falling = false;
                } else {
                    let m = rns_val[j].max(nm[i]);
                    z2[j] = ((n1 - m) / slope[j] + z1).min(ZUP[i]);
                    dz[j] = z2[j] - z1;
                    n2[j] = n1 - dz[j] * slope[j];
                    total += dz[j] * (n1 + n2[j]) / 2.0;
                }
            }
            // MoSQITo also sets z1, n1 to this row here; the next row reads
            // them only after setting them again, so that step is left out.
            z += 0.1;
            if !falling {
                break;
            }
        }
        z1 = z2[row_end(band) - 1];
        n1 = n2[row_end(band) - 1];
        if past_z2 {
            let idx = rns_index(n2[last], true);
            rns_val[last] = RNS[idx];
            slope[last] = usl(idx, band - 1);
        }
    }

    let total = total.max(0.0);
    if total <= 16.0 {
        (total * 1000.0 + 0.5).floor() / 1000.0
    } else {
        (total * 100.0 + 0.5).floor() / 100.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SR: f64 = 48000.0;
    const LEN: usize = 14400; // 0.3 s

    /// A sine of `db` dB SPL (RMS re 20 uPa) at `f` Hz.
    fn tone(f: f64, db: f64) -> Vec<f64> {
        let a = 2f64.sqrt() * 2e-5 * 10f64.powf(db / 20.0);
        (0..LEN).map(|i| a * (2.0 * std::f64::consts::PI * f * i as f64 / SR).sin()).collect()
    }

    /// Scales `x` to `db` dB SPL RMS.
    fn at_level(mut x: Vec<f64>, db: f64) -> Vec<f64> {
        let rms = (x.iter().map(|v| v * v).sum::<f64>() / x.len() as f64).sqrt();
        let g = 2e-5 * 10f64.powf(db / 20.0) / rms;
        x.iter_mut().for_each(|v| *v *= g);
        x
    }

    /// Six tones, 100 Hz to 10 kHz, at 70 dB SPL in all.
    fn multi_tone() -> Vec<f64> {
        let parts = [(100.0, 1.0, 0.3), (250.0, 0.7, 1.1), (630.0, 0.5, 2.0), (1600.0, 0.4, 0.5), (4000.0, 0.3, 2.9), (10000.0, 0.2, 4.2)];
        let x = (0..LEN)
            .map(|i| {
                let t = i as f64 / SR;
                parts.iter().map(|&(f, a, ph)| a * (2.0 * std::f64::consts::PI * f * t + ph).sin()).sum()
            })
            .collect();
        at_level(x, 70.0)
    }

    /// 200 log-spaced tones from 30 Hz to 15 kHz with amplitudes in
    /// 1/sqrt(f) (a pink spectrum), at 65 dB SPL in all.
    fn pinkish() -> Vec<f64> {
        let parts: Vec<(f64, f64, f64)> = (0..200)
            .map(|k| {
                let f = 30.0 * 500f64.powf(k as f64 / 199.0);
                (f, 1.0 / f.sqrt(), (k * k) as f64 * 0.7)
            })
            .collect();
        let x = (0..LEN)
            .map(|i| {
                let t = i as f64 / SR;
                parts.iter().map(|&(f, a, ph)| a * (2.0 * std::f64::consts::PI * f * t + ph).sin()).sum()
            })
            .collect();
        at_level(x, 65.0)
    }

    /// A loud 63 Hz tone (90 dB) with a 1 kHz tone (60 dB): the low-frequency
    /// equal-loudness correction at work.
    fn low_and_mid() -> Vec<f64> {
        tone(63.0, 90.0).iter().zip(tone(1000.0, 60.0)).map(|(a, b)| a + b).collect()
    }

    fn assert_close(got: f64, want: f64, tol: f64, what: &str) {
        let rel = (got - want).abs() / want;
        assert!(rel <= tol, "{what}: {got} sones, expected {want} ({:.2} %)", rel * 100.0);
    }

    #[test]
    fn loudness_1khz_40db_is_one_sone() {
        assert_close(sones(&tone(1000.0, 40.0), SR), 1.0, 0.02, "1 kHz 40 dB");
    }

    /// Expected values from MoSQITo 1.2.1 `loudness_zwst_freq` on the same
    /// samples, fed the same RMS spectrum (|rfft| * sqrt(2) / n, DC / sqrt(2)).
    #[test]
    fn loudness_matches_mosqito() {
        assert_close(sones(&tone(1000.0, 60.0), SR), MOSQITO_1K_60, 0.01, "1 kHz 60 dB");
        assert_close(sones(&tone(1000.0, 80.0), SR), MOSQITO_1K_80, 0.01, "1 kHz 80 dB");
        assert_close(sones(&multi_tone(), SR), MOSQITO_MULTI, 0.01, "multi-tone");
        assert_close(sones(&pinkish(), SR), MOSQITO_PINK, 0.01, "pink-ish");
        assert_close(sones(&low_and_mid(), SR), MOSQITO_LOW, 0.01, "63 Hz + 1 kHz");
    }

    const MOSQITO_1K_60: f64 = 4.047;
    const MOSQITO_1K_80: f64 = 16.37;
    const MOSQITO_MULTI: f64 = 18.55;
    const MOSQITO_PINK: f64 = 10.677;
    const MOSQITO_LOW: f64 = 22.98;

    #[test]
    fn loudness_level() {
        assert!((phons(1.0) - 40.0).abs() < 1e-12);
        assert!((phons(4.0) - 60.0).abs() < 1e-12);
        assert!((phons(0.5) - 40.0 * 0.5005f64.powf(0.35)).abs() < 1e-12);
        assert_eq!(phons(0.0), 3.0);
    }

    #[test]
    fn an_undefined_loudness_stays_undefined() {
        assert!(sones(&tone(100.0, 126.0), SR).is_nan());
        assert!(phons(f64::NAN).is_nan());
    }

    /// A low tone tapered reads the same whatever its phase at the cut, and
    /// as loud as a steady tone cut where it is periodic.
    #[test]
    fn a_tapered_tone_does_not_depend_on_where_it_is_cut() {
        let at = |f: f64, ph: f64, cut: bool| {
            let a = 2f64.sqrt() * 2e-5 * 10f64.powf(80.0 / 20.0);
            let mut x: Vec<f64> = (0..LEN).map(|i| a * (2.0 * std::f64::consts::PI * f * i as f64 / SR + ph).sin()).collect();
            if cut {
                taper(&mut x, 240, 2400);
            }
            phons(sones(&x, SR))
        };
        for f in [55.0, 110.0, 440.0] {
            let bare: Vec<f64> = (0..8).map(|k| at(f, k as f64 * 0.785, false)).collect();
            let tapered: Vec<f64> = (0..8).map(|k| at(f, k as f64 * 0.785, true)).collect();
            let spread = |v: &[f64]| v.iter().copied().fold(f64::MIN, f64::max) - v.iter().copied().fold(f64::MAX, f64::min);
            eprintln!("{f} Hz: bare {:.2} ({:.2}..), tapered {:.2} ({:.2}..)", spread(&bare), bare[0], spread(&tapered), tapered[0]);
            assert!(spread(&tapered) < 0.5, "{f} Hz: {tapered:?}");
            // 110 and 440 Hz fit whole periods in 0.3 s: the bare cut is exact there.
            if f != 55.0 {
                assert!((tapered[0] - bare[0]).abs() < 0.5, "{f} Hz: {} against {}", tapered[0], bare[0]);
            }
        }
    }

    #[test]
    fn loudness_of_silence_is_zero() {
        assert_eq!(sones(&vec![0.0; LEN], SR), 0.0);
    }
}
