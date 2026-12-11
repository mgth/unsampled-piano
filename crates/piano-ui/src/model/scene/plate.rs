//! A grand's cast-iron plate as most are made, drawn rather than modelled:
//! the model's frame is a plate of some mass and stiffness over the
//! frame's outline at the frame's height, without a shape of its own.
//! Drawn over the strings as they lie: low, from where the strings' rear
//! lengths end at their hitch pins out to the walls, the plate that holds
//! them, its weight cut by round holes where it is broad, in a row along
//! the curve; a bar across the front, in front of the hammers over the
//! strings (the capo bar where the strings end under it; an upright's
//! between the hammers and the dampers); struts standing on edge, deep and
//! narrow, from the bar along the strings: either side of the bass strings, at their slant; beside the
//! tenor's lowest strings (under the bass strings crossing them), twice
//! among the treble's in the gaps between unisons (or in the gap between
//! two sections of strings, where the model has them), and past the last;
//! crossing where they will, each sloping gently down to its bridge and,
//! past it, down onto the plate; in front of the bar each goes on as a
//! ridge across the pin block to the plate's front edge (the tuning pins
//! giving way to it, see [`over_pins`]), but for the one past the
//! treble's last string: there the plate's rim runs along the treble wall
//! instead.
//! The bar is an S seen from above, thinner over the strings with
//! agraffes than over the capo bar's, its top flush with the struts' that
//! leave it, higher over the bass strings and down in a gentle curve to
//! the capo bar. The struts run on at its height: beside the dampers in
//! the gap between two sections of strings; beside the bass strings, 1 cm
//! over them, the two at the bass's break leaving the bar as one stem
//! through the gap between the dampers and parting behind them; among the
//! treble's, where no gap leaves room beside the dampers, rising over
//! them.

use super::*;

/// The hitch pins' plate: its top (under the hitch pins of the lowest
/// strings), how far it reaches in front of them, clear of the bridge and
/// its pins, and short of the walls.
pub(super) const RAIL_TOP: f64 = 0.017;
const RAIL_FRONT: f64 = 0.03;
const BRIDGE_CLEAR: f64 = 0.025;
const WALL: f64 = 0.004;
/// The bar's and struts' depth, the same all along; the underside of
/// those among the treble's strings over the dampers' heads lifted (8.9
/// cm on the default grand: the bass's, the highest) and, where they
/// cross their bridge, over the strings (the bass's 5.5 cm, their motion
/// shown in the live view); where the dampers' zone ends (along the
/// strings, from the board's front edge) and the struts start down.
const DEPTH: f64 = 0.045;
pub(super) const CLEAR: f64 = 0.093;
const LOW: f64 = 0.068;
const DAMPERS_END: f64 = 0.08;
/// The struts' underside over the highest strings at their bridge, at
/// least (the default's: [`LOW`] over the bass's 5.5 cm).
const OVER_STRINGS: f64 = 0.013;
/// An upright's: low over the strings all along (its dampers and hammers
/// between them), in front of the bass strings crossing the others; their
/// depth.
pub(super) const U_CLEAR: f64 = STRING_Z + BASS_RISE + 0.01;
pub(super) const U_DEPTH: f64 = 0.025;
/// A strut's web (thickness), its flange along the top (width, depth),
/// how wide it flares to where it leaves the bar and over how long; how
/// far past its bridge it goes down, and how far onto the plate it lands.
const WEB: f64 = 0.011;
const FLANGE: (f64, f64) = (0.019, 0.005);
const FLARE_W: f64 = 0.05;
const FLARE_L: f64 = 0.09;
const PAST_BRIDGE: f64 = 0.015;
const LAND: f64 = 0.03;
/// The bar across the front: its back short of the dampers' heads, its
/// thickness along the strings (the hammers strike in front of it).
pub(super) const BAR_BACK: f64 = -0.003;
const BAR_W: f64 = 0.024;
/// A grand's bar, as a concert grand's lies (read off a photograph of one
/// from above, within 1 cm): in front of the hammers, over the strings
/// between their agraffes and their strike points; straight from the bass
/// wall, where it stands [`BAR_BASS`] in front of the hammers' line, to the
/// lowest key under the capo bar, which it is from there to the treble
/// wall, the strings ending under it [`CAPO_IN`] inside its back edge on a
/// nose [`CAPO_NOSE`] wide. Without a capo bar, straight to [`BAR_TREBLE`]
/// in front of the hammers at the treble wall. Its underside at least
/// [`BAR_OVER`] over the strings it crosses, on them under the capo bar;
/// its top flush with the struts' (see [`BAR_THIN`]).
const BAR_BASS: f64 = 0.115;
const BAR_TREBLE: f64 = 0.03;
const CAPO_IN: f64 = 0.005;
const CAPO_NOSE: f64 = 0.005;
const BAR_OVER: f64 = 0.01;
/// The bar's line seen from above on a D (photographs from above: the
/// user's reading, then a crop at 2.7 mm a pixel): nearly square to the
/// strings in the bass, swinging back through the tenor and square again
/// along the capo bar, an S, its two ends where [`BAR_BASS`] has them. Its
/// slope at the bass wall as a share of its mean slope (some 0.6 on the
/// photograph, read to 0.2: 2 cm back over the bass's 33 cm, 6 cm over
/// the next 52 cm), the curve between a cubic tangent to the capo bar at
/// its first key; drawn every so far across.
const BAR_S: f64 = 0.6;
const BAR_STEP: f64 = 0.01;
/// Over the strings with agraffes (the first three sections, up to C♯5 on
/// the D) the bar is thinner than over the capo bar's: two thirds as deep,
/// by eye on photographs of a D (the user's reading); without a capo bar,
/// from D5 up as deep.
const BAR_THIN: f64 = 2.0 / 3.0;
const THICK_FROM: u8 = 74;
/// At the bass's break the D's two struts leave the bar as one stem, in
/// the gap between the two sections' dampers (some 3.3 cm wide there on a
/// photograph from above, ± 0.5 cm), and part in a V past them: the
/// stem's node this far behind the dampers' backs either side.
const NODE_PAST: f64 = 0.01;
/// A strut's least room beside a damper's head lifted that it passes, and
/// over one it passes over: the struts beside the bass strings run level
/// over those they cross (where the bass's break leaves no room between
/// them), and the bar's top with them.
const HEAD_SIDE: f64 = 0.001;
const HEAD_OVER: f64 = 0.003;
/// Where a grand's struts that rise over the dampers have risen from the
/// bar's height, behind the hammers' line (a damper set forward may rest
/// right behind its hammer); the ridges that carry the
/// struts on in front of the bar across the pin block: their thickness,
/// their height at the plate's front edge, and the length of the short
/// one in a gap the bass strings cross (no strut behind the bar there).
const HUMP_END: f64 = 0.0;
const RIDGE_W: f64 = 0.006;
const RIDGE_FRONT: f64 = 0.012;
const RIDGE_SHORT: f64 = 0.09;
/// Past the treble's last string no ridge: on a Steinway D and a Bechstein
/// D 280 (photographs from above; the D 280's at 0.6 mm a pixel, read off
/// its keyboard) the plate's raised rim runs along the treble wall from the
/// capo bar to the front edge, some 7 mm wide (± 3), C8's strings 4.5 cm
/// inside its outer side. Drawn as wide as a ridge, [`WALL`] off the case's
/// wall over the pin block (the outer rim's face, the inner rim's
/// thickness outside the board's outline), the plate carried out to it
/// over the inner rim and the bar's treble end with it: C8's strings 6.3
/// cm inside it on the Concert grand. Both given up to the room C8's pins
/// leave, where a case leaves little (their bushings and strings
/// [`RIM_CLEAR`] clear): nearer the wall, down to [`RIM_GAP`], then
/// narrower, down to [`RIM_MIN`], under which it is left out (the plate
/// and the bar then carried out to [`WALL`] off the wall, or nearer: see
/// [`STRING_COVER`]).
const RIM_GAP: f64 = 0.001;
/// How far past C8's outer string the bar's end reaches at least, where
/// there is no rim and the wall leaves little room (the capo bar's nose
/// under it, the string borne all across).
const STRING_COVER: f64 = 0.001;
/// How far short of the plate's edge the bar's end turns square onto it (see
/// [`out_to_edge`]).
const RIM_SQUARE: f64 = 0.001;
const RIM_CLEAR: f64 = 0.001;
const RIM_MIN: f64 = 0.003;
/// The holes in the plate under the hitch pins: their largest radius,
/// their spacing along the curve, the plate they leave round them, and the
/// row's distance from the wall past their rims.
const HOLE_R: f64 = 0.045;
const HOLE_GAP: f64 = 0.14;
const HOLE_N: usize = 20;
const HOLE_MARGIN: f64 = 0.015;
const HOLE_IN: f64 = 0.04;
/// How far a strut beside a group of strings stands from its outermost
/// string; how far clear of the bass strings, across, the tenor and
/// treble's own struts begin.
const BESIDE: f64 = 0.012;
const PAST_BASS: f64 = 0.03;

/// Where a strut runs along the strings: beside a key's unison, on its
/// bass side or its treble side, or in the gap below it.
#[derive(Clone, Copy)]
enum Rise {
    /// On at the bar's height to its bridge.
    Level,
    /// On at the bar's height over the dampers, then to the bass strings'
    /// height at its bridge.
    Bass,
    /// Up over the dampers' heads, lifted ([`CLEAR`]).
    Over,
}

#[derive(Clone, Copy)]
enum Strut {
    Beside(u8, bool),
    Below(u8),
}

/// The point at `t` from `p` along `u`.
fn along(p: (f64, f64), u: (f64, f64), t: f64) -> (f64, f64) {
    (p.0 + u.0 * t, p.1 + u.1 * t)
}

/// How far from `p` along `u` the polygon `outline` is.
fn reach(outline: &[(f64, f64)], p: (f64, f64), u: (f64, f64)) -> f64 {
    let n = outline.len();
    (0..n)
        .filter_map(|i| {
            let (a, b) = (outline[i], outline[(i + 1) % n]);
            let e = (b.0 - a.0, b.1 - a.1);
            let denom = u.0 * e.1 - u.1 * e.0;
            if denom.abs() < 1e-12 {
                return None;
            }
            let w = (a.0 - p.0, a.1 - p.1);
            let (t, s) = ((w.0 * e.1 - w.1 * e.0) / denom, (w.0 * u.1 - w.1 * u.0) / denom);
            (t > 0.0 && (0.0..=1.0).contains(&s)).then_some(t)
        })
        .fold(f64::MAX, f64::min)
}

/// A grand's bar's middle `bar` (across, along; from the bass) taken out to
/// the plate's edge along the treble wall (the rim's outer side, or the
/// wall's clearance: through `o`, `n` square to it, in), and no further: its last stretch carried on straight (or cut
/// back where it runs past), to [`RIM_SQUARE`] short of it, then square
/// onto it, so that its end's face lies along the rim's side. (Its points
/// on the strings' ends under a capo bar are kept, or dropped, never
/// moved.)
fn out_to_edge(bar: &mut Vec<(f64, f64)>, o: (f64, f64), n: (f64, f64)) {
    // How far in from the rim's outer side a point (across, along) lies.
    let d = |p: (f64, f64)| (p.1 - o.0) * n.0 + (p.0 - o.1) * n.1;
    while bar.len() > 2 && d(bar[bar.len() - 2]) <= RIM_SQUARE {
        bar.pop();
    }
    let (p, q) = (bar[bar.len() - 2], bar[bar.len() - 1]);
    if d(p) - d(q) < 1e-9 {
        return;
    }
    let s = (d(p) - RIM_SQUARE) / (d(p) - d(q));
    let e = (p.0 + (q.0 - p.0) * s, p.1 + (q.1 - p.1) * s);
    if s <= 1.0 {
        *bar.last_mut().unwrap() = e;
    } else {
        bar.push(e);
    }
    bar.push((e.0 - n.1 * RIM_SQUARE, e.1 - n.0 * RIM_SQUARE));
}

/// Distance from `q` to the polyline `line`.
fn distance(q: (f64, f64), line: &[(f64, f64)]) -> f64 {
    line.windows(2)
        .map(|s| {
            let (a, b) = (s[0], s[1]);
            let (ex, ey) = (b.0 - a.0, b.1 - a.1);
            let t = (((q.0 - a.0) * ex + (q.1 - a.1) * ey) / (ex * ex + ey * ey).max(1e-18)).clamp(0.0, 1.0);
            (q.0 - a.0 - t * ex).hypot(q.1 - a.1 - t * ey)
        })
        .fold(f64::MAX, f64::min)
}

fn inside(q: (f64, f64), p: &[(f64, f64)]) -> bool {
    let mut c = false;
    for i in 0..p.len() {
        let (a, b) = (p[i], p[(i + 1) % p.len()]);
        if (a.1 > q.1) != (b.1 > q.1) && q.0 < (b.0 - a.0) * (q.1 - a.1) / (b.1 - a.1) + a.0 {
            c = !c;
        }
    }
    c
}

/// A ridge in front of a grand's bar: where it leaves the bar, its
/// direction (away from the keyboard), whether it is the short one.
type Ridge = ((f64, f64), (f64, f64), bool);

/// A strut's course: where it starts, its direction and its length.
type Path = ((f64, f64), (f64, f64), f64);

/// Points, triangles over them and loops, as [`Builder::prism`] takes them.
type Mesh = (Vec<(f64, f64)>, Vec<[usize; 3]>, Vec<(usize, usize)>);

/// The polygon `p` without the points where it runs straight on (turning
/// by less than a milliradian).
fn trimmed(p: &[(f64, f64)]) -> Vec<(f64, f64)> {
    let n = p.len();
    let d = |a: (f64, f64), b: (f64, f64)| (a.0 - b.0).hypot(a.1 - b.1);
    (0..n)
        .filter(|&i| {
            let (a, b, c) = (p[(i + n - 1) % n], p[i], p[(i + 1) % n]);
            cross2(a, b, c).abs() > 1e-3 * d(a, b) * d(b, c)
        })
        .map(|i| p[i])
        .collect()
}

/// A ring from radius `r0` to `r1` about `c`, `n` points round.
fn annulus(c: (f64, f64), r0: f64, r1: f64, n: usize) -> Mesh {
    let at = |r: f64, k: usize| {
        let a = std::f64::consts::TAU * k as f64 / n as f64;
        (c.0 + r * a.cos(), c.1 + r * a.sin())
    };
    // Outside counter-clockwise, inside clockwise (its kth point at −k).
    let mut pts: Vec<(f64, f64)> = (0..n).map(|k| at(r1, k)).collect();
    pts.extend((0..n).map(|k| at(r0, (n - k) % n)));
    let inner = |k: usize| n + (n - k % n) % n;
    let tris = (0..n).flat_map(|k| [[k, (k + 1) % n, inner(k + 1)], [k, inner(k + 1), inner(k)]]).collect();
    (pts, tris, vec![(0, n), (n, n)])
}

/// The polygon `outer` (counter-clockwise) with its `holes` (clockwise)
/// as one simple polygon, each hole joined to it by a cut there and back,
/// the shortest it sees to a point of the outline not cut to yet; and its
/// loops (the outline's and each hole's, as [`Builder::prism`] takes
/// them) over the same points.
fn bridged(outer: &[(f64, f64)], holes: &[Vec<(f64, f64)>]) -> Mesh {
    let mut pts: Vec<(f64, f64)> = outer.to_vec();
    let mut loops = vec![(0, outer.len())];
    let mut hole_idx = Vec::new();
    for h in holes {
        loops.push((pts.len(), h.len()));
        hole_idx.push((pts.len()..pts.len() + h.len()).collect::<Vec<_>>());
        pts.extend(h);
    }
    let crosses = |a: (f64, f64), b: (f64, f64), c: (f64, f64), d: (f64, f64)| cross2(c, d, a) * cross2(c, d, b) < 0.0 && cross2(a, b, c) * cross2(a, b, d) < 0.0;
    let mut poly: Vec<usize> = (0..outer.len()).collect();
    let mut used = vec![false; outer.len()];
    let d = |p: (f64, f64), q: (f64, f64)| (p.0 - q.0).hypot(p.1 - q.1);
    for h in &hole_idx {
        let edges: Vec<(usize, usize)> = (0..poly.len()).map(|i| (poly[i], poly[(i + 1) % poly.len()])).chain(hole_idx.iter().flat_map(|g| (0..g.len()).map(move |j| (g[j], g[(j + 1) % g.len()])))).collect();
        // The shortest cut it sees, to an outline point not cut to yet.
        let mut pairs: Vec<(usize, usize)> = (0..h.len()).flat_map(|k| (0..poly.len()).filter(|&i| poly[i] < outer.len() && !used[poly[i]]).map(move |i| (k, i))).collect();
        pairs.sort_by(|&(k, i), &(l, j)| d(pts[h[k]], pts[poly[i]]).total_cmp(&d(pts[h[l]], pts[poly[j]])));
        let seen = pairs.into_iter().find(|&(k, i)| {
            let (v, hk) = (poly[i], h[k]);
            edges.iter().all(|&(a, b)| a == v || b == v || a == hk || b == hk || !crosses(pts[hk], pts[v], pts[a], pts[b]))
        });
        let Some((k, i)) = seen else { continue };
        used[poly[i]] = true;
        let ring: Vec<usize> = h[k..].iter().chain(&h[..k]).copied().chain([h[k], poly[i]]).collect();
        poly.splice(i + 1..i + 1, ring);
    }
    let shape: Vec<(f64, f64)> = poly.iter().map(|&i| pts[i]).collect();
    let tris = triangulate(&shape).into_iter().map(|t| t.map(|i| poly[i])).collect();
    (pts, tris, loops)
}

/// The case's inside, carried forward over the pin block to `case_front`:
/// a grand's whose board's front edge is its case's has the sides carried
/// straight forward from its corners to the case's front, as the case is
/// drawn, whether or not the engine's frame goes that far.
fn case_inside(model: &PianoModel, sb: &SoundboardParams, board: &[(f64, f64)], case_front: f64) -> Vec<(f64, f64)> {
    let case = frame_outline(model, sb);
    match front_edge(board, sb) {
        Some(k) if !sb.vertical => {
            let n = board.len();
            let (p, q) = (board[k], board[(k + 1) % n]);
            let mut sides = vec![(case_front, q.1)];
            sides.extend((1..=n).map(|i| board[(k + i) % n]).filter(|e| e.0 > case_front + 1e-6));
            sides.push((case_front, p.1));
            if signed_area(&sides) < 0.0 {
                sides.reverse();
            }
            sides
        }
        _ => case,
    }
}

/// Key `m`'s strings' line: its agraffe, its bridge point, its direction,
/// its length between them.
fn string_line(ends: &[StringEnds], m: u8) -> ((f64, f64), (f64, f64), (f64, f64), f64) {
    let ((ax, ay), (bx, by), _) = ends[(m - 21) as usize];
    let l = (bx - ax).hypot(by - ay).max(1e-9);
    ((ax, ay), (bx, by), ((bx - ax) / l, (by - ay) / l), l)
}

/// Where the struts stand, seen from the keyboard: the bass strings with
/// one on their left and one on their right; the tenor and treble's with
/// one on their left (under the bass strings crossing them), two among
/// them clear of the bass strings, a third and two thirds of the way on
/// (or, where the strings stand in sections, `soundboard.string_sections`,
/// in the gap each leaves below its lowest key), and one past the last.
/// With the first key whose strings are clear of the bass strings.
fn strut_places(sb: &SoundboardParams, ends: &[StringEnds]) -> (Vec<Strut>, u8) {
    let line = |m: u8| string_line(ends, m);
    let main = sb.main_bridge_from.clamp(22, 107);
    let bass_reach = (21..main).map(|m| line(m).1 .1.min(line(m).0 .1)).fold(f64::MAX, f64::min);
    let clear = (main..=108).find(|&m| line(m).0 .1.max(line(m).1 .1) < bass_reach - PAST_BASS).unwrap_or(main);
    let third = |k: u8| clear + ((108 - clear) as u32 * k as u32 / 3) as u8;
    let mut places = vec![Strut::Beside(21, true), Strut::Beside(main - 1, false), Strut::Beside(main, true)];
    let breaks: Vec<u8> = (main + 1..=108).filter(|&m| sb.section_gap(m) > 0.0).collect();
    let among = if breaks.is_empty() { vec![third(1), third(2)] } else { breaks };
    places.extend(among.into_iter().filter(|&m| m > main && m < 108).map(Strut::Below));
    places.push(Strut::Beside(108, false));
    (places, clear)
}

/// A strut's line: a point on it level with its key's agraffe, its
/// direction (its key's strings').
fn strut_line(model: &PianoModel, ends: &[StringEnds], place: Strut) -> ((f64, f64), (f64, f64)) {
    let m = match place {
        Strut::Beside(m, _) | Strut::Below(m) => m,
    };
    let (a, _, u, _) = string_line(ends, m);
    // Across (towards the bass, plate y up on a grand).
    let nrm = (-u.1, u.0);
    let off = match place {
        Strut::Below(m) => {
            let ((px, py), _, _) = ends[(m - 22) as usize];
            ((px - a.0) * nrm.0 + (py - a.1) * nrm.1) / 2.0
        }
        Strut::Beside(m, bass) => {
            let half = (model.note(m).strings.max(1) - 1) as f64 * unison_gap(model, m) / 2.0 + BESIDE;
            if bass { half } else { -half }
        }
    };
    ((a.0 + nrm.0 * off, a.1 + nrm.1 * off), u)
}

/// A grand's bar's middle seen from above (see [`BAR_BASS`]): its line
/// from the bass wall to the treble wall (across, along); without a capo
/// bar, to `far` across if given (the plate's edge along the treble wall:
/// see [`out_to_edge`]).
fn bar_middle(model: &PianoModel, sb: &SoundboardParams, ends: &[StringEnds], board: &[(f64, f64)], far: Option<f64>) -> Vec<(f64, f64)> {
    let strike = hammers(model, sb);
    let (y_lo, y_hi) = board.iter().fold((f64::MAX, f64::MIN), |(a, z), p| (a.min(p.1), z.max(p.1)));
    let (wall_lo, wall_hi) = (y_lo + WALL, y_hi - WALL);
    let d0 = BAR_BASS.min(0.5 * (strike.at(ends[0].0 .1) - ends[0].0 .0)).max(BAR_TREBLE);
    let p0 = (wall_hi, strike.at(wall_hi) - d0);
    let mut nose: Vec<(f64, f64)> = Vec::new();
    for m in (21..=108u8).filter(|&m| model.frame.capo(m)) {
        let (ax, ay) = ends[(m - 21) as usize].0;
        if ay < nose.last().map_or(wall_hi, |p: &(f64, f64)| p.0) - 1e-4 && ay > wall_lo {
            nose.push((ay, ax - BAR_W / 2.0 + CAPO_IN));
        }
    }
    // To the capo bar an S (see [`BAR_S`]), along it with the strings'
    // ends; without one, straight to the treble wall.
    let (end, m1) = match nose.as_slice() {
        [] => {
            let far = far.unwrap_or(wall_lo);
            ((far, strike.at(far) - BAR_TREBLE), f64::NAN)
        }
        [c] => (*c, 0.0),
        [c, d, ..] => (*c, (d.1 - c.1) / (d.0 - c.0)),
    };
    let dy = end.0 - p0.0;
    let mean = (end.1 - p0.1) / dy;
    let (m0, m1) = if m1.is_nan() { (mean, mean) } else { (BAR_S * mean, m1) };
    let n = (-dy / BAR_STEP).ceil().max(2.0) as usize;
    let mut pts: Vec<(f64, f64)> = (0..n)
        .map(|k| {
            let s = k as f64 / n as f64;
            let (s2, s3) = (s * s, s * s * s);
            let x = (2.0 * s3 - 3.0 * s2 + 1.0) * p0.1 + (s3 - 2.0 * s2 + s) * dy * m0 + (3.0 * s2 - 2.0 * s3) * end.1 + (s3 - s2) * dy * m1;
            (p0.0 + dy * s, x)
        })
        .collect();
    pts.push(end);
    pts.extend(nose.iter().skip(1));
    if pts[pts.len() - 1].0 > wall_lo + 1e-4 {
        pts.push((wall_lo, pts[pts.len() - 1].1));
    }
    pts
}

/// The bar's middle along at `y` across, on its line `bar` ([`bar_middle`]).
fn bar_x_at(bar: &[(f64, f64)], y: f64) -> f64 {
    let i = bar.windows(2).position(|w| y <= w[0].0 && y >= w[1].0).unwrap_or(if y > bar[0].0 { 0 } else { bar.len() - 2 });
    let (p, q) = (bar[i], bar[i + 1]);
    p.1 + (q.1 - p.1) * (p.0 - y) / (p.0 - q.0).max(1e-9)
}

/// Where a line from `p` along `u` meets the bar's middle `bar`.
fn meet_bar(bar: &[(f64, f64)], p: (f64, f64), u: (f64, f64)) -> (f64, f64) {
    let mut t = (bar_x_at(bar, p.1) - p.0) / u.0;
    for _ in 0..4 {
        let q = along(p, u, t);
        t += (bar_x_at(bar, q.1) - q.0) / u.0;
    }
    along(p, u, t)
}

/// A grand's ridges in front of its bar `bar` ([`bar_middle`]), inside
/// `case`: each strut carried on across the pin block from the bar's
/// middle on its own line (those either side of the bass's break too, as
/// on a D: two buttresses, not one; beside the bass's outermost strings
/// too, as far as the wall lets it), but for the one past the treble's
/// last string, where the plate's rim runs instead (see [`RIM_GAP`]); the
/// short one in a gap the bass strings cross.
fn ridges(model: &PianoModel, sb: &SoundboardParams, ends: &[StringEnds], bar: &[(f64, f64)], case: &[(f64, f64)]) -> Vec<Ridge> {
    let mut walls = case.to_vec();
    walls.push(case[0]);
    let (places, clear) = strut_places(sb, ends);
    places
        .into_iter()
        .filter_map(|place| {
            let m = match place {
                Strut::Beside(108, false) => return None,
                Strut::Beside(m, _) | Strut::Below(m) => m,
            };
            let (p, u) = strut_line(model, ends, place);
            let at_bar = meet_bar(bar, p, u);
            let gap = matches!(place, Strut::Below(m) if sb.section_gap(m) > 0.0);
            (inside(at_bar, case) && distance(at_bar, &walls) >= WALL + 0.002).then_some((at_bar, u, gap && m < clear))
        })
        .collect()
}

/// What of a grand's plate lies over its pin block, which the tuning pins
/// keep clear of ([`PIN_PLATE_CLEAR`]): the bar's front edge (across,
/// along), and the ridges (where each leaves the bar's middle, its
/// direction away from the keyboard, how far forward it runs at most: to
/// the plate's front edge, or [`RIDGE_SHORT`]), as wide as [`RIDGE_W`].
pub(super) struct OverPins {
    pub bar_front: Vec<(f64, f64)>,
    pub ridges: Vec<((f64, f64), (f64, f64), f64)>,
    pub ridge_w: f64,
}

impl OverPins {
    /// The bar's front edge along at `y` across.
    pub fn bar_front_at(&self, y: f64) -> f64 {
        bar_x_at(&self.bar_front, y)
    }
}

pub(super) fn over_pins(model: &PianoModel, sb: &SoundboardParams, ends: &[StringEnds]) -> OverPins {
    let board = board_outline(sb);
    let bar = bar_middle(model, sb, ends, &board, None);
    // (The plate's front edge follows the pins: as far forward as they may go.)
    let front = ends.iter().map(|e| e.0 .0).fold(f64::MAX, f64::min) - 1.0;
    let case = case_inside(model, sb, &board, front);
    let ridges = ridges(model, sb, ends, &bar, &case).into_iter().map(|(s, u, short)| (s, u, if short { RIDGE_SHORT } else { f64::MAX })).collect();
    OverPins { bar_front: bar.iter().map(|&(y, x)| (y, x - BAR_W / 2.0)).collect(), ridges, ridge_w: RIDGE_W }
}

/// The plate over a grand's strings with their `ends`, in `c`.
/// `pins` are its tuning pins ([`tuning_pins`]), `wall_in` how far outside
/// the board's outline the case's wall stands over the pin block
/// ([`rim_inner`]).
#[allow(clippy::too_many_arguments)]
pub(super) fn plate(b: &mut Builder, model: &PianoModel, sb: &SoundboardParams, ends: &[StringEnds], pins: &[TuningPin], case_front: f64, wall_in: f64, c: Color32) {
    let place = b.place;
    let at = |x: f64, y: f64, z: f64| place.at(x, y, z);
    // (Over a built board's bridges, as high as its strings are on them.)
    let highest = (21..=108u8).map(|m| bridge_z(sb, m)).fold(0.0, f64::max);
    let (over, low, depth) = if place.vertical { (U_CLEAR.max(highest + 0.01), U_CLEAR.max(highest + 0.01), U_DEPTH) } else { (CLEAR.max(highest + OVER_STRINGS), LOW.max(highest + OVER_STRINGS), DEPTH) };
    let board = board_outline(sb);
    let case = case_inside(model, sb, &board, case_front);
    let mut walls = case.clone();
    walls.push(case[0]);
    let line = |m: u8| string_line(ends, m);

    // The struts (see [`strut_places`]).
    let main = sb.main_bridge_from.clamp(22, 107);
    let (places, clear) = strut_places(sb, ends);
    let strut_line = |place: Strut| strut_line(model, ends, place);
    // The dampers' heads, lifted (where, across, along, top; their
    // strings' direction; their key); those a strut from `start` along `u`
    // for `reach` passes over: the height its underside clears them all
    // at, and how far along it the last ends.
    let heads: Vec<_> = (21..=108u8).filter_map(|k| action::damper_extent(model, sb, ends[(k - 21) as usize], k).map(|(c, half, pad, top)| (c, half, pad, top, line(k).2, k))).collect();
    let over_heads = |start: (f64, f64), u: (f64, f64), reach: f64| {
        let path = [start, along(start, u, reach.max(0.0))];
        heads
            .iter()
            .filter(|&&(c, half, pad, _, v, _)| distance(c, &path) < WEB / 2.0 + half + pad * (u.0 * v.1 - u.1 * v.0).abs() + HEAD_SIDE)
            .fold((f64::MIN, 0.0f64), |(z, s), &(c, _, pad, top, _, _)| (z.max(top + HEAD_OVER), s.max((c.0 - start.0) * u.0 + (c.1 - start.1) * u.1 + pad)))
    };
    let to_bridge = |start: (f64, f64), u: (f64, f64), m: u8| (line(m).1 .0 - start.0) * u.0 + (line(m).1 .1 - start.1) * u.1;

    // A grand's bar across the front: its middle's line (see [`bar_middle`]).
    let grand = !place.vertical;
    let strike = hammers(model, sb);
    let hx = strike.x;
    let (y_lo, y_hi) = board.iter().fold((f64::MAX, f64::MIN), |(a, z), p| (a.min(p.1), z.max(p.1)));
    let (wall_lo, wall_hi) = (y_lo + WALL, y_hi - WALL);
    let capo: Vec<u8> = (21..=108u8).filter(|&m| model.frame.capo(m)).collect();
    // The plate's rim along the treble wall (see [`RIM_GAP`]): the case's
    // wall over the pin block, `wall_in` outside the board's outline (the
    // outer rim's face), from the plate's front edge back to C8's strings'
    // end, and the way in; the room the tuning pins beside it leave (their
    // bushings, and their strings from the pins to their holes); the rim's
    // middle line (a point on it, its direction, the way in), its width,
    // and how far in from the wall's face its outer side stands.
    // (The case's treble side met from outside it, whichever side of it
    // C8's strings stand: an outline drawn in past them leaves the wall
    // where it is, `wall_in` further out.)
    let c8 = line(108).0;
    let below = case.iter().map(|p| p.1).fold(f64::MAX, f64::min) - 1.0;
    let wall_at = |x: f64| {
        let p = (x, below);
        let r = reach(&case, p, (0.0, 1.0));
        (r < 2.0 + c8.1 - below).then(|| along(p, (0.0, 1.0), r))
    };
    let face = match (grand, wall_at(case_front + 0.006), wall_at(c8.0)) {
        (true, Some(e0), Some(e1)) => {
            let l = (e1.0 - e0.0).hypot(e1.1 - e0.1).max(1e-9);
            let u = ((e1.0 - e0.0) / l, (e1.1 - e0.1) / l);
            // (In: towards the bass, the case's inside.)
            let n = if u.0 >= 0.0 { (-u.1, u.0) } else { (u.1, -u.0) };
            Some(((e0.0 - n.0 * wall_in, e0.1 - n.1 * wall_in), u, n, l))
        }
        _ => None,
    };
    let rim = face.and_then(|(f0, u, n, l)| {
        let (on, depth) = (|q: (f64, f64)| (q.0 - f0.0) * u.0 + (q.1 - f0.1) * u.1, |q: (f64, f64)| (q.0 - f0.0) * n.0 + (q.1 - f0.1) * n.1);
        let room = pins
            .iter()
            .filter(|p| (-0.01..=l + 0.01).contains(&on(p.at)) || (-0.01..=l + 0.01).contains(&on(p.hole)))
            .map(|p| (depth(p.at) - PIN_BUSH_R).min(depth(p.hole)))
            .fold(f64::MAX, f64::min)
            - RIM_CLEAR;
        let w = RIDGE_W.min(room - RIM_GAP);
        (w >= RIM_MIN).then(|| {
            let out = (room - w).min(WALL);
            let mid = out + w / 2.0;
            ((f0.0 + n.0 * mid, f0.1 + n.1 * mid), u, n, w, out)
        })
    });
    // The plate's edge along the treble wall, which it is carried out to
    // over the inner rim and the bar's treble end with it: the rim's outer
    // side, or without one (C8's pins too near the wall) [`WALL`] off the
    // wall's face, nearer where the bar must still reach [`STRING_COVER`]
    // past C8's outer string, down to [`RIM_GAP`] (a point on it, its
    // direction, the way in, how far in).
    let edge = face.map(|(f0, u, n, _)| {
        let outer = (c8.0 - f0.0) * n.0 + (c8.1 - f0.1) * n.1 - (model.note(108).strings.max(1) - 1) as f64 * unison_gap(model, 108) / 2.0;
        let d = rim.map_or((outer - STRING_COVER).clamp(RIM_GAP, WALL), |r| r.4);
        ((f0.0 + n.0 * d, f0.1 + n.1 * d), u, n, d)
    });
    let under = |m: u8| ends[(m - 21) as usize].2 + BAR_OVER;
    // (Straight to the plate's edge along the treble wall without a capo
    // bar, `far` across where it passes C8; out to it and no further.)
    let far = edge.map(|(o, u, _, _)| o.1 + u.1 * (c8.0 - o.0) / u.0);
    let mut bar_xy: Vec<(f64, f64)> = if grand { bar_middle(model, sb, ends, &board, far) } else { Vec::new() };
    if let (true, Some((o, _, n, _))) = (bar_xy.len() >= 2, edge) {
        out_to_edge(&mut bar_xy, o, n);
    }
    // Where a line from `p` along `u` meets the bar.
    let meet = |p: (f64, f64), u: (f64, f64)| meet_bar(&bar_xy, p, u);

    // The bass's break (see [`NODE_PAST`]): one stem from the bar, between
    // the two sections' strings (their bisector) and their dampers, to a
    // node past them, where the struts either side of it part along their
    // strings. None where the strings cross before.
    let node = if grand {
        let (ab, _, ub, _) = line(main - 1);
        let (at_, _, ut, _) = line(main);
        let den = ub.0 * ut.1 - ub.1 * ut.0;
        let w = (ub.0 + ut.0, ub.1 + ut.1);
        let w = (w.0 / w.0.hypot(w.1), w.1 / w.0.hypot(w.1));
        (den.abs() > 1e-6)
            .then(|| {
                let d = (at_.0 - ab.0, at_.1 - ab.1);
                along(ab, ub, (d.0 * ut.1 - d.1 * ut.0) / den)
            })
            .and_then(|cross| {
                let start = meet(cross, w);
                let reach = (cross.0 - start.0) * w.0 + (cross.1 - start.1) * w.1;
                let past = heads.iter().filter(|h| h.5 + 2 >= main && h.5 <= main + 1).map(|&(c, _, pad, _, _, _)| (c.0 - start.0) * w.0 + (c.1 - start.1) * w.1 + pad).fold(0.0, f64::max) + NODE_PAST;
                let at = past.min(reach - 0.01);
                (at > 0.03).then_some((start, w, at))
            })
    } else {
        None
    };
    // Where a strut beside its key's strings comes down onto the plate,
    // past their bridge (see [`LAND`]): the two from the node aim at it,
    // so that they land beside their unisons, clear of their rear strings
    // and hitch pins, as from the bar (the node lies nearly on the strings
    // where they cross).
    let landing = |place: Strut| {
        let m = match place {
            Strut::Beside(m, _) | Strut::Below(m) => m,
        };
        let (_, bp, u, l) = line(m);
        let (p0, _) = strut_line(place);
        let rear = (hitch_length(&board, bp, u, rear_wanted(sb, m, l)) - RAIL_FRONT).max(BRIDGE_CLEAR) + LAND;
        along(p0, u, (bp.0 - p0.0) * u.0 + (bp.1 - p0.1) * u.1 + rear)
    };
    let aim = |from: (f64, f64), to: (f64, f64)| {
        let d = (to.0 - from.0).hypot(to.1 - from.1).max(1e-9);
        ((to.0 - from.0) / d, (to.1 - from.1) / d)
    };
    let arms = [Strut::Beside(main - 1, false), Strut::Beside(main, true)];
    // The struts that leave the bar over the bass strings, as far as their
    // bridges: beside the lowest; the stem and the two parting from its
    // node, or without one the two either side of the break from the bar.
    let bass_paths: Vec<Path> = if grand {
        let from_bar = |place: Strut, m: u8| {
            let (p, u) = strut_line(place);
            let start = meet(p, u);
            (start, u, to_bridge(start, u, m))
        };
        let mut v = vec![from_bar(Strut::Beside(21, true), 21)];
        match node {
            Some((start, w, at)) => {
                let n = along(start, w, at);
                v.push((start, w, at));
                for (place, m) in arms.into_iter().zip([main - 1, main]) {
                    let u = aim(n, landing(place));
                    v.push((n, u, to_bridge(n, u, m)));
                }
            }
            None => v.extend(arms.into_iter().zip([main - 1, main]).map(|(place, m)| from_bar(place, m))),
        }
        v
    } else {
        Vec::new()
    };
    // The bar's top over the bass strings: the struts', which run on as
    // high as the bass strings and the dampers' heads they cross ask; the
    // capo bar's over its strings; between, from where the struts at the
    // bass's break leave it to the capo bar, down in a gentle curve.
    let bass_lo = bass_paths.iter().fold((21..main).map(under).fold(under(main), f64::max), |z, &(s, u, r)| z.max(over_heads(s, u, r).0));
    let top_bass = bass_lo + depth;
    let treble_top = (main..=108).map(under).fold(f64::MIN, f64::max) + depth;
    let raised_to = match node {
        Some((start, _, _)) => start.1 - FLARE_W / 2.0,
        None if grand => {
            let crossed = (21..main).map(|m| meet(line(m).0, line(m).2).1).fold(f64::MAX, f64::min) - BESIDE;
            crossed.min(meet(strut_line(Strut::Beside(main, true)).0, line(main).2).1 - FLARE_W / 2.0)
        }
        None => 0.0,
    };
    // As deep as the struts over the strings with the capo bar, thinner
    // over those with agraffes (see [`BAR_THIN`]).
    let thick = capo.first().copied().unwrap_or(THICK_FROM).clamp(22, 108);
    let (thin_y, thick_y) = (ends[(thick - 22) as usize].0 .1, ends[(thick - 21) as usize].0 .1);
    // (A capo bar from a key on the bass side of where the bass's struts
    // leave the bar, which no piano has: down from the bass wall, on its
    // nose all along.)
    let raised_from = if raised_to > thick_y + 0.01 { raised_to } else { bar_xy.first().map_or(raised_to, |p| p.0) };
    let bar_line: Vec<(f64, f64, f64, f64)> = bar_xy
        .iter()
        .map(|&(y, x)| {
            let d = depth * (BAR_THIN + (1.0 - BAR_THIN) * ((thin_y - y) / (thin_y - thick_y).max(1e-6)).clamp(0.0, 1.0));
            // (Under the capo bar, on its strings' ends.)
            let low = capo.iter().find(|&&m| (ends[(m - 21) as usize].0 .1 - y).abs() < 1e-9).map_or(treble_top, |&m| under(m) + depth);
            let f = ((raised_from - y) / (raised_from - thick_y).max(1e-6)).clamp(0.0, 1.0);
            let top = low + (top_bass - low).max(0.0) * (1.0 + (std::f64::consts::PI * f).cos()) / 2.0;
            (y, x, top, d)
        })
        .collect();
    // The bar's middle along, its top and its depth at `y` across.
    let bar_at = |y: f64| {
        let i = bar_line.windows(2).position(|w| y <= w[0].0 && y >= w[1].0).unwrap_or(if y > bar_line[0].0 { 0 } else { bar_line.len() - 2 });
        let (p, q) = (bar_line[i], bar_line[i + 1]);
        let f = ((p.0 - y) / (p.0 - q.0).max(1e-9)).clamp(0.0, 1.0);
        (p.1 + (q.1 - p.1) * f, p.2 + (q.2 - p.2) * f, p.3 + (q.3 - p.3) * f)
    };
    let bar_x = |y: f64| bar_at(y).0;
    // (A grand's: in front of the bar, each carried on across the pin block
    // as a ridge, see [`ridges`].)
    let ridges = if grand { ridges(model, sb, ends, &bar_xy, &case) } else { Vec::new() };
    let struts: Vec<_> = places
        .into_iter()
        .filter_map(|place| {
            let m = match place {
                Strut::Beside(m, _) | Strut::Below(m) => m,
            };
            // In the gap between two sections of strings the struts run
            // low, beside the dampers; one the bass strings cross stops at
            // the bar. Those beside the bass strings and the tenor's lowest
            // run on at the bar's height there, which clears the dampers'
            // heads they cross; the others among the strings (a gap between
            // two unisons is no room for the dampers' heads) rise over the
            // dampers.
            let gap = grand && matches!(place, Strut::Below(m) if sb.section_gap(m) > 0.0);
            let rise = match place {
                _ if !grand => Rise::Over,
                Strut::Beside(k, _) if k <= main => Rise::Bass,
                Strut::Below(_) if !gap => Rise::Over,
                _ => Rise::Level,
            };
            let (_, bp, u, l) = line(m);
            let (p0, _) = strut_line(place);
            // From the bar's middle (or where it is first inside the case,
            // the bass's outermost), on until it meets the walls; those
            // either side of the bass's break from the stem's node.
            let ok = |q: (f64, f64)| inside(q, &case) && distance(q, &walls) >= WALL + 0.002;
            let arm = node.filter(|_| matches!(place, Strut::Beside(k, bass) if (k == main - 1 && !bass) || (k == main && bass)));
            let at_bar = if grand {
                let mut t = (bar_x(p0.1) - p0.0) / u.0;
                for _ in 0..4 {
                    let q = along(p0, u, t);
                    t += (bar_x(q.1) - q.0) / u.0;
                }
                along(p0, u, t)
            } else {
                along(p0, u, (BAR_BACK - BAR_W / 2.0 - p0.0) / u.0)
            };
            // (Those from the node begin at it, their ends and the stem's
            // hidden in each other.)
            let mut start = match arm {
                Some((s0, w, at)) => along(s0, w, at),
                None => at_bar,
            };
            // Its way: along its strings, or from the node to its landing.
            let way = if arm.is_some() { aim(start, landing(place)) } else { u };
            // Its underside where it starts: the bar's top less its depth
            // (their tops flush), at the stem's start for those from its node.
            let lo0 = match arm {
                Some((s0, _, _)) => bar_at(s0.1).1 - depth,
                None if grand => bar_at(start.1).1 - depth,
                None => over,
            };
            if gap && m < clear {
                return None;
            }
            let mut skip = 0.0;
            while !ok(start) && skip < 1.0 {
                start = along(start, way, 0.005);
                skip += 0.005;
            }
            let mut t = 0.0;
            while t < 4.0 && ok(along(start, way, t + 0.005)) {
                t += 0.005;
            }
            // Over its bridge, then down onto the plate just behind it.
            let on = |p: (f64, f64)| (p.0 - start.0) * way.0 + (p.1 - start.1) * way.1;
            let bridge = on(bp);
            // Level over the dampers' heads it crosses until past the last.
            let past = if matches!(rise, Rise::Bass) { over_heads(start, way, bridge).1 } else { 0.0 };
            let land = on(along(bp, u, (hitch_length(&board, bp, u, rear_wanted(sb, m, l)) - RAIL_FRONT).max(BRIDGE_CLEAR) + LAND)).min(t);
            // (Flaring where it leaves the bar, not where it leaves the node.)
            (land >= 0.06 && land > bridge + PAST_BRIDGE + 0.01).then_some((start, way, land, bridge, skip == 0.0 && arm.is_none(), rise, past, lo0))
        })
        .collect();
    let mut struts = struts;
    // The stem at the bass's break, level from the bar to its node.
    if let Some((start, w, at)) = node {
        struts.push((start, w, at, at + 1.0, true, Rise::Level, 0.0, bar_at(start.1).1 - depth));
    }

    // Under each bridge's hitch pins, from a little in front of them out
    // to the walls (every other key's); where it is broad, along the curve,
    // round holes with raised rims.
    let circle = |(c, r): ((f64, f64), f64)| (0..HOLE_N).map(|k| -std::f64::consts::TAU * k as f64 / HOLE_N as f64).map(|a| (c.0 + r * a.cos(), c.1 + r * a.sin())).collect::<Vec<_>>();
    for bass in [true, false] {
        let mut front = Vec::new();
        let mut back = Vec::new();
        for m in (21..=108u8).filter(|&m| (m < sb.main_bridge_from) == bass).step_by(3) {
            let (_, bp, u, l) = line(m);
            let rear = hitch_length(&board, bp, u, rear_wanted(sb, m, l));
            let wall = reach(&board, bp, u);
            if wall == f64::MAX || wall < rear || model.note(m).strings == 0 {
                continue;
            }
            front.push(along(bp, u, (rear - RAIL_FRONT).max(BRIDGE_CLEAR)));
            back.push(along(bp, u, wall - WALL));
        }
        if front.len() < 2 {
            continue;
        }
        let mut rest = vec![front[0]];
        rest.extend(&back);
        rest.push(front[front.len() - 1]);
        let pairs: Vec<_> = front.iter().copied().zip(back.iter().copied()).collect();
        let back_line = back.clone();
        let mut poly = front.clone();
        poly.extend(back.into_iter().rev());
        if signed_area(&poly) < 0.0 {
            poly.reverse();
        }
        let poly = trimmed(&poly);
        let mut edge = poly.clone();
        edge.push(poly[0]);
        // In a row along the curve, as large as the plate leaves room for
        // with its rim (the hitch pins in front), clear of the edges, of
        // the struts (which would hide them) and of each other, one every
        // so far along.
        let mut kept: Vec<((f64, f64), f64)> = Vec::new();
        for (f, w) in pairs {
            // Back from the wall along the string until the wall is far
            // enough, square to it.
            let depth = (w.0 - f.0).hypot(w.1 - f.1);
            let want = HOLE_MARGIN + 1.25 * HOLE_R + HOLE_IN;
            let point = |d: f64| (w.0 + (f.0 - w.0) * d / depth, w.1 + (f.1 - w.1) * d / depth);
            let mut d = want;
            while d < depth && distance(point(d), &back_line) < want {
                d += 0.01;
            }
            let centre = point(d);
            let r = HOLE_R.min((distance(centre, &front) - RAIL_FRONT - HOLE_MARGIN) / 1.25).min((distance(centre, &rest) - HOLE_MARGIN) / 1.25);
            let clear = r > 0.015 && inside(centre, &poly) && distance(centre, &edge) > 1.25 * r + HOLE_MARGIN;
            let free = struts.iter().all(|&(s, u, t, _, _, _, _, _)| distance(centre, &[s, along(s, u, t)]) > FLANGE.0 / 2.0 + 1.25 * r + HOLE_MARGIN);
            let apart = kept.iter().all(|&(c2, r2)| (c2.0 - centre.0).hypot(c2.1 - centre.1) > (1.25 * (r + r2) + HOLE_MARGIN).max(HOLE_GAP));
            if clear && free && apart {
                kept.push((centre, r));
            }
        }
        // The cut checked by its area (a fan whose ends cross the outline's
        // corners can fold over): without the holes if they fail it, none
        // if it fails without.
        let cut = |holes: &[((f64, f64), f64)]| {
            let circles: Vec<_> = holes.iter().copied().map(circle).collect();
            let (pts, tris, loops) = bridged(&poly, &circles);
            let area: f64 = tris.iter().map(|t| cross2(pts[t[0]], pts[t[1]], pts[t[2]]) / 2.0).sum();
            let want = signed_area(&poly) + circles.iter().map(|h| signed_area(h)).sum::<f64>();
            ((area - want).abs() < 1e-6).then_some((pts, tris, loops))
        };
        let (mesh, holes) = match cut(&kept) {
            Some(m) => (Some(m), kept),
            None => (cut(&[]), Vec::new()),
        };
        if let Some((pts, tris, loops)) = mesh {
            b.prism(&pts, &loops, &tris, (0.0, RAIL_TOP), &at, c);
            for &(centre, r) in &holes {
                let (pts, tris, loops) = annulus(centre, r, 1.25 * r, HOLE_N);
                b.prism(&pts, &loops, &tris, (RAIL_TOP - 0.002, RAIL_TOP + 0.004), &at, c);
            }
        }
    }

    // The bar across the front, between the hammers and the dampers, on
    // edge as the struts, from wall to wall.
    let side = place.dir(0.0, 0.0, 1.0);
    if grand {
        // In front of the hammers, over the strings; the capo bar where
        // the strings end under it, on its nose.
        let rings: Vec<_> = bar_line.iter().map(|&(y, x, top, d)| (at(x, y, top - d / 2.0), (d / 2.0) as f32, (BAR_W / 2.0) as f32, 0.004f32)).collect();
        b.sweep(&rings, side, c);
        let mut m = 0;
        while m < capo.len() {
            // One nose to each section of strings under the bar.
            let n = (m + 1..capo.len()).find(|&k| sb.section_gap(capo[k]) > 0.0).unwrap_or(capo.len());
            let mut nose: Vec<(f64, f64)> = capo[m..n].iter().map(|&k| ends[(k - 21) as usize].0).collect();
            if nose.len() > 1 {
                let k = nose.len();
                let (a, z) = ((nose[0].0 - nose[1].0, nose[0].1 - nose[1].1), (nose[k - 1].0 - nose[k - 2].0, nose[k - 1].1 - nose[k - 2].1));
                nose[0] = (nose[0].0 + a.0 / 2.0, nose[0].1 + a.1 / 2.0);
                // (Half a key on past the last, but no further than the
                // bar's end: it is cast with it.)
                let end = bar_xy.last().map_or(f64::MIN, |p| p.0);
                let f = if z.1 < -1e-12 { 0.5f64.min(((nose[k - 1].1 - end) / -z.1).max(0.0)) } else { 0.5 };
                nose[k - 1] = (nose[k - 1].0 + z.0 * f, nose[k - 1].1 + z.1 * f);
                let z = ends[(capo[m] - 21) as usize].2;
                b.wall(&nose, false, -CAPO_NOSE / 2.0, CAPO_NOSE / 2.0, z + 0.0005, &|_| z + BAR_OVER + 0.002, c);
            }
            m = n;
        }
        // The ridges across the pin block, from the bar down to the
        // plate's front edge, `w` wide, rounded right across (an ellipse
        // in section: the rim, narrower where it must be, keeps the
        // ridges' profile).
        let mut ridge = |start: (f64, f64), u: (f64, f64), len: f64, w: f64| {
            let lo = PIN_BLOCK_TOP - 0.001;
            let bar_top = bar_at(start.1).1;
            let rings: Vec<_> = (0..=4)
                .map(|k| {
                    let t = k as f64 / 4.0;
                    let (x, y) = along(start, u, -len * t);
                    let top = bar_top + (PIN_BLOCK_TOP + RIDGE_FRONT - bar_top) * t * (2.0 - t);
                    (at(x, y, (lo + top) / 2.0), ((top - lo) / 2.0) as f32, (w / 2.0) as f32, (w / 2.0) as f32)
                })
                .collect();
            b.sweep(&rings, side, c);
        };
        for &(start, u, short) in &ridges {
            let mut reach = ((start.0 - case_front - 0.006) / u.0).max(0.0);
            while reach > 0.0 && { let q = along(start, u, -reach); !inside(q, &case) || distance(q, &walls) < WALL + RIDGE_W / 2.0 } {
                reach -= 0.005;
            }
            let len = if short { reach.min(RIDGE_SHORT) } else { reach };
            if len >= 0.02 {
                ridge(start, u, len, RIDGE_W);
            }
        }
        // The plate's rim along the treble wall (see [`RIM_GAP`]), from
        // the bar to the plate's front edge, on the plate carried out from
        // the pin block over the inner rim to the rim's outer side, from
        // the plate's front edge to the bar's back.
        if let Some((m0, u, _, w, _)) = rim {
            let start = meet(m0, u);
            let len = ((start.0 - case_front) / u.0).max(0.0);
            if len >= 0.02 {
                ridge(start, u, len, w);
            }
        }
        if let Some((o, u, n, out)) = edge {
            let f0 = (o.0 - n.0 * out, o.1 - n.1 * out);
            let (s0, s1) = ((case_front - f0.0) / u.0, (bar_x(meet(o, u).1) + BAR_W / 2.0 - f0.0) / u.0);
            // (Onto the pin block by 2 mm, over it by half a millimetre.)
            let (d0, d1) = (out, wall_in + 0.002);
            if d1 > d0 + 1e-4 && s1 > s0 {
                let p = |s: f64, d: f64| (f0.0 + u.0 * s + n.0 * d, f0.1 + u.1 * s + n.1 * d);
                let mut strip = vec![p(s0, d0), p(s1, d0), p(s1, d1), p(s0, d1)];
                if signed_area(&strip) < 0.0 {
                    strip.reverse();
                }
                let tris = triangulate(&strip);
                b.prism(&strip, &[(0, 4)], &tris, (PIN_BLOCK_TOP - 0.001, PIN_BLOCK_TOP + 0.0005), &at, c);
            }
        }
    } else {
        let x = BAR_BACK - BAR_W / 2.0;
        let ring = |y: f64, z: (f64, f64), w: f64, r: f64| (at(x, y, (z.0 + z.1) / 2.0), ((z.1 - z.0) / 2.0) as f32, (w / 2.0) as f32, r as f32);
        b.sweep(&[ring(wall_lo, (over, over + depth), BAR_W, 0.004), ring(wall_hi, (over, over + depth), BAR_W, 0.004)], side, c);
    }

    // The struts: on edge, as deep all along, flaring where they leave the
    // bar, over the dampers, sloping gently down to their bridge, past
    // which they go down onto the plate; a flange along the top.
    let up = place.dir(0.0, 0.0, 1.0);
    for &(start, u, t, bridge, from_bar, rise, past, bar_lo) in &struts {
        // A grand's leave the bar at its height there, their tops flush:
        // those in the gaps run on level, those beside the bass strings on
        // at the bar's height over them, sloping only past the dampers to
        // their bridge's height (down where the dampers held them higher),
        // the others rise over the dampers behind the hammers.
        let (over, low) = match rise {
            Rise::Level => (bar_lo, bar_lo),
            Rise::Bass => (bar_lo, low),
            Rise::Over => (over, low),
        };
        let hump = grand && matches!(rise, Rise::Over);
        // Past the dampers, the slope beginning.
        let at_x = |x: f64| ((x - start.0) / u.0).clamp(0.0, t);
        let level = at_x(DAMPERS_END).max(past).min(bridge);
        // Its sections where its shape bends, straight between.
        // (A grand's that stay low beside the dampers flare no further
        // than its hammers' line: the dampers' heads stand behind it.)
        let flare = if grand && !hump { FLARE_L.min(((strike.at(start.1) - start.0) / u.0).max(0.02)) } else { FLARE_L };
        let mut cuts: Vec<f64> = (0..=6).map(|k| flare * k as f64 / 6.0).collect();
        cuts.extend([level, bridge]);
        let risen = if grand && hump { ((hx + HUMP_END - start.0) / u.0).max(0.04) } else { 0.0 };
        cuts.extend((1..=6).map(|k| risen * k as f64 / 6.0));
        cuts.extend((0..=6).map(|k| bridge + PAST_BRIDGE + (t - bridge - PAST_BRIDGE) * k as f64 / 6.0));
        // (Its end exactly where it ends: the stem's at its node, whose
        // other cuts all lie past it.)
        cuts.retain(|&s| (0.0..t).contains(&s));
        cuts.push(t);
        cuts.sort_by(f64::total_cmp);
        cuts.dedup_by(|a, b| (*a - *b).abs() < 0.003);
        if let Some(last) = cuts.last_mut() {
            *last = t;
        }
        let mut web = Vec::with_capacity(cuts.len());
        let mut flange = Vec::with_capacity(cuts.len());
        let smooth = |v: f64| {
            let v = v.clamp(0.0, 1.0);
            v * v * (3.0 - 2.0 * v)
        };
        for &s in &cuts {
            let (x, y) = along(start, u, s);
            // Its underside over the dampers, sloping down to just over
            // the strings at its bridge, then down onto the plate; as deep
            // all along.
            let slope = over + (low - over) * ((s - level) / (bridge - level).max(1e-6)).clamp(0.0, 1.0);
            let slope = if risen > 0.0 { bar_lo + (slope - bar_lo) * smooth(s / risen) } else { slope };
            let lo = slope + (RAIL_TOP - 0.001 - slope) * smooth((s - bridge - PAST_BRIDGE) / (t - bridge - PAST_BRIDGE).max(1e-6));
            let hi = lo + depth;
            let f = if from_bar { (1.0 - s / flare).max(0.0) } else { 0.0 };
            let w = WEB + (FLARE_W - WEB) * f * f;
            let mid = |z: f64| add(at(x, y, 0.0), scale(up, z as f32));
            web.push((mid((lo + hi) / 2.0), ((hi - lo) / 2.0) as f32, (w / 2.0) as f32, 0.004f32));
            let fw = FLANGE.0.max(w);
            flange.push((mid(hi - FLANGE.1 / 2.0), (FLANGE.1 / 2.0) as f32, (fw / 2.0) as f32, (FLANGE.1 / 2.0 - 0.0005) as f32));
        }
        b.sweep(&web, up, c);
        b.sweep(&flange, up, c);
    }
}
