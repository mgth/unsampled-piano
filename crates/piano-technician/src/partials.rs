//! The partials of one note at the attack, as the compare tool measures
//! them (its `measure::analyse` calls the same code): each partial's peak
//! within a quarter of the fundamental of where the note's inharmonicity
//! puts it, 0.02 to 0.32 s after the onset, in dB re the strongest.

use piano_analysis::{inharm, spectrum::Spectrum};

/// Partials kept for the note's partial profile.
pub const PARTIALS: usize = 32;
/// Partials below this level (dB re the note's strongest) read at it: a
/// partial lost in the noise must not pull a mean by tens of dB.
pub const PARTIAL_FLOOR_DB: f32 = -80.0;
/// Above this the recordings hold mostly noise (the bench's exclusion).
pub const FMAX: f64 = 12_000.0;

/// The note's partials of one recording or render, `None` where not
/// measured. `channels` all have the same length.
pub type Partials = Vec<Option<f32>>;

pub fn f_et(midi: u8) -> f64 {
    440.0 * 2f64.powf((midi as f64 - 69.0) / 12.0)
}

/// The peak levels (dB, as the spectrum reads them) of partials 1 to
/// [`PARTIALS`] at the attack, and the spectrum they were read on; None
/// when the note is too short. `chs` start before the onset `on`; `fk`
/// gives partial k's frequency, `f1` the first's.
pub fn attack_levels(chs: &[&[f32]], sr: f64, on: usize, f1: f64, fk: impl Fn(usize) -> f64, fmax: f64) -> Option<(Spectrum, Vec<Option<f64>>)> {
    let at = |s: f64| (s * sr) as usize;
    if on + at(0.32) > chs[0].len() {
        return None;
    }
    let s = Spectrum::channel_power(chs, sr, on + at(0.02), at(0.3), 4);
    let mut lv: Vec<Option<f64>> = vec![None; PARTIALS];
    for (k, l) in lv.iter_mut().enumerate().map(|(i, l)| (i + 1, l)) {
        let f = fk(k);
        if f > fmax {
            break;
        }
        let half = 0.25 * f1;
        *l = s.peak_in(f - half, f + half).map(|p| p.1);
    }
    Some((s, lv))
}

/// Peak levels re the strongest, floored at [`PARTIAL_FLOOR_DB`]; None
/// without any.
pub fn relative(lv: &[Option<f64>]) -> Option<Partials> {
    let top = lv.iter().flatten().copied().reduce(f64::max)?;
    Some(lv.iter().map(|l| l.map(|l| ((l - top) as f32).max(PARTIAL_FLOOR_DB))).collect())
}

/// The partials of one note at the attack: the onset, the inharmonicity
/// fitted within 3.3 s of it, the partials read where the fit puts them.
pub fn measure(channels: &[Vec<f32>], sr: f64, midi: u8) -> Partials {
    let none = vec![None; PARTIALS];
    let refs: Vec<&[f32]> = channels.iter().map(|c| c.as_slice()).collect();
    if refs.is_empty() || refs[0].len() < (0.5 * sr) as usize {
        return none;
    }
    let on = inharm::onset_channels(&refs);
    let end = (on + (3.3 * sr) as usize).min(refs[0].len());
    let chs: Vec<&[f32]> = refs.iter().map(|c| &c[..end]).collect();
    let f0n = f_et(midi);
    let fit = inharm::estimate_channels(&chs, sr, f0n, inharm::Options::default());
    let f1 = fit.as_ref().map_or(f0n, |f| f.predict(1));
    let fk = |k: usize| fit.as_ref().map_or(k as f64 * f0n, |f| f.predict(k as u32));
    attack_levels(&chs, sr, on, f1, fk, FMAX.min(0.45 * sr)).and_then(|(_, lv)| relative(&lv)).unwrap_or(none)
}

/// Partials 2 and 3 against the first (dB), of one note.
/// A partial at the analysis's floor is not read: its true level lies
/// anywhere below, and two of them would read as an exact tie.
pub fn balance(p: &[Option<f32>]) -> [Option<f64>; 2] {
    let at = |k: usize| p.get(k).copied().flatten().filter(|&v| v > PARTIAL_FLOOR_DB).map(|v| v as f64);
    let p1 = at(0);
    [1, 2].map(|k| Some(at(k)? - p1?))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A partial at the analysis's floor gives no balance: two of them would
    /// read as an exact tie whatever their true levels.
    #[test]
    fn a_floored_partial_gives_no_balance() {
        let floor = PARTIAL_FLOOR_DB;
        assert_eq!(balance(&[Some(0.0), Some(-20.0), Some(floor)]), [Some(-20.0), None]);
        assert_eq!(balance(&[Some(0.0), Some(floor), Some(-30.0)]), [None, Some(-30.0)]);
    }
}
