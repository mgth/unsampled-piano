#!/usr/bin/env python3
"""Six bands of the output equaliser (docs/eq.md) fitted to the opposite of a
curve of tools/eq_curve.py: one set's, or the mean of several sets' curves.
The values are fitted, with no physical reading. Each band keeps its place
(low shelf under 300 Hz, the bells in turn, high shelf above 3 kHz; shelves
at Q 0.707), least squares on the third octaves from 63 Hz up, the level free.
Prints the [eq] section to append to a preset.
  tools/eq_fit.py <npz dir>/curves_<model>.npz <set>[,<set>...] [max gain dB, default 9]"""
import sys, warnings, numpy as np
from scipy.optimize import least_squares
SR = 48000; CEN = np.array([25 * 2 ** (i / 3) for i in range(29)])
C = np.load(sys.argv[1]); sets = sys.argv[2].split(","); GMAX = float(sys.argv[3]) if len(sys.argv) > 3 else 9.0
missing = [s for s in sets if s not in C.files]
if missing: sys.exit(f"no curve for {', '.join(missing)} (there: {', '.join(C.files)})")
with warnings.catch_warnings():
    warnings.simplefilter("ignore"); target = -np.nanmean(np.array([C[s] for s in sets]), 0)
ok = ~np.isnan(target) & (CEN >= 60)
def biquad(kind, f, g, q):  # RBJ Audio EQ Cookbook, as crates/piano-core/src/eq.rs
    A = 10 ** (g / 40); w = 2 * np.pi * f / SR; c, s = np.cos(w), np.sin(w); al = s / (2 * q)
    if kind == "bell": return [1 + al * A, -2 * c, 1 - al * A], [1 + al / A, -2 * c, 1 - al / A]
    sg = 1 if kind == "low" else -1; r = 2 * np.sqrt(A) * al
    return ([A * ((A + 1) - sg * (A - 1) * c + r), sg * 2 * A * ((A - 1) - sg * (A + 1) * c), A * ((A + 1) - sg * (A - 1) * c - r)],
            [(A + 1) + sg * (A - 1) * c + r, -sg * 2 * ((A - 1) + sg * (A + 1) * c), (A + 1) + sg * (A - 1) * c - r])
#        name    kind    freq: start, low, high   q: start, low, high
BANDS = [("low", "low", 100, 40, 300, .707, .707, .708), ("b1", "bell", 150, 60, 400, 1, .4, 4), ("b2", "bell", 500, 250, 1200, 1, .4, 4),
         ("b3", "bell", 2000, 1000, 4000, 1, .4, 4), ("b4", "bell", 6000, 3000, 12000, 1, .4, 4), ("high", "high", 8000, 3000, 14000, .707, .707, .708)]
def bands(p): return [(b[0], b[1], np.exp(p[3 * i]), p[3 * i + 1], np.exp(p[3 * i + 2])) for i, b in enumerate(BANDS)]
def resp(p):
    z = np.exp(-2j * np.pi * CEN / SR); h = np.zeros(len(CEN))
    for _, kind, f, g, q in bands(p):
        b, a = biquad(kind, f, g, q); h += 20 * np.log10(np.abs((b[0] + b[1] * z + b[2] * z * z) / (a[0] + a[1] * z + a[2] * z * z)))
    return h
def err(p): e = resp(p) - target; return (e - e[ok].mean())[ok]
x0 = np.array([v for b in BANDS for v in (np.log(b[2]), 0.0, np.log(b[5]))])
lo = np.array([v for b in BANDS for v in (np.log(b[3]), -GMAX, np.log(b[6]))]); hi = np.array([v for b in BANDS for v in (np.log(b[4]), GMAX, np.log(b[7]))])
rng = np.random.default_rng(1); best = None
for t in range(40):
    r = least_squares(err, x0 if t == 0 else rng.uniform(lo, hi), bounds=(lo, hi))
    if best is None or r.cost < best.cost: best = r
h = resp(best.x)
print(f"# fitted to {'+'.join(sets)} (tools/eq_fit.py): the curve asked for is {np.std(target[ok]):.2f} dB rms, "
      f"{np.std((h - target)[ok]):.2f} dB left by the six bands; the level moves by {(h - target)[ok].mean():+.1f} dB")
for nm, _, f, g, q in bands(best.x): print(f"[eq.{nm}]\nfreq = {f:.0f}.0\ngain_db = {g:.1f}\nq = {q:.2f}")
