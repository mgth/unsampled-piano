//! Along the keyboard: a measure's trend, and one value chosen per key
//! with a price on the step from one key to the next.

use std::collections::BTreeMap;

/// Keys on each side of a key in its trend.
pub const SPAN: usize = 5;

pub fn median(mut v: Vec<f64>) -> Option<f64> {
    if v.is_empty() {
        return None;
    }
    v.sort_by(f64::total_cmp);
    let n = v.len();
    Some(if n % 2 == 1 { v[n / 2] } else { 0.5 * (v[n / 2 - 1] + v[n / 2]) })
}

/// A measure's smooth trend along the keyboard: at each key, the median of
/// the keys within [`SPAN`] that have the measure, the key itself left out
/// (a key's own oddity must not pull its trend); the value itself where no
/// neighbour has one, which leaves it no residual.
pub fn trend(series: &BTreeMap<u8, f64>) -> BTreeMap<u8, f64> {
    series
        .iter()
        .map(|(&m, &v)| {
            let near: Vec<f64> = series.range(m.saturating_sub(SPAN as u8)..=m.saturating_add(SPAN as u8)).filter(|&(&n, _)| n != m).map(|(_, &x)| x).collect();
            (m, median(near).unwrap_or(v))
        })
        .collect()
}

/// One choice per fitted key among (value, cost), minimising the costs plus
/// `smooth` · ((v_k − v_next) / scale)² / gap between consecutive fitted
/// keys `gap` keys apart (what a line through the keys between them would
/// pay): dynamic programming along the keyboard. Returns the chosen index
/// per entry of `keys`.
pub fn chain_choice(keys: &[(usize, Vec<(f64, f64)>)], smooth: f64, scale: f64) -> Vec<usize> {
    if keys.is_empty() {
        return Vec::new();
    }
    let mut best: Vec<f64> = keys[0].1.iter().map(|c| c.1).collect();
    let mut from: Vec<Vec<usize>> = vec![vec![0; keys[0].1.len()]];
    for w in 1..keys.len() {
        let gap = (keys[w].0 - keys[w - 1].0).max(1) as f64;
        let (prev, cur) = (&keys[w - 1].1, &keys[w].1);
        let mut next = Vec::with_capacity(cur.len());
        let mut arg = Vec::with_capacity(cur.len());
        for &(v, c) in cur {
            let (j, b) = prev
                .iter()
                .enumerate()
                .map(|(j, &(pv, _))| (j, best[j] + smooth * ((v - pv) / scale).powi(2) / gap))
                .min_by(|a, b| a.1.total_cmp(&b.1))
                .unwrap();
            next.push(c + b);
            arg.push(j);
        }
        best = next;
        from.push(arg);
    }
    let mut out = vec![0; keys.len()];
    out[keys.len() - 1] = best.iter().enumerate().min_by(|a, b| a.1.total_cmp(b.1)).unwrap().0;
    for w in (1..keys.len()).rev() {
        out[w - 1] = from[w][out[w]];
    }
    out
}
