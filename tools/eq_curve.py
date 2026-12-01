#!/usr/bin/env python3
"""Can one fixed curve bring the model nearer to the real pianos? (docs/eq.md)
From the third-octave powers of tools/eq_bands.py (one <set>.npz per note set in a
folder): the model minus each set, per note and band from the fundamental up, fitted
as a level per note + a curve by frequency (and, to compare, by partial rank).
The curves (model minus set, dB, mean 0) are saved in <npz dir>/curves_<model set>.npz
for tools/eq_fit.py.
  tools/eq_curve.py <npz dir> <model set> <set,set,...> [layers, default 8,13]"""
import sys, numpy as np
S = sys.argv[1]; MODEL = sys.argv[2] if len(sys.argv) > 2 else "model"
CEN = np.array([25 * 2 ** (i / 3) for i in range(29)])
def rows(ref, layers):
    """The npz of tools/eq_bands.py are keyed "<midi>v<layer>", whatever the
    spelling of the file names: the sets are joined on the note and layer."""
    M = np.load(f"{S}/{MODEL}.npz"); R = np.load(f"{S}/{ref}.npz"); out = []
    for k in R.files:
        note, lay = k.split("v")
        if lay not in layers or k not in M.files: continue
        m = int(note); f1 = 440 * 2 ** ((m - 69) / 12)
        a = 10 * np.log10(M[k] + 1e-30); b = 10 * np.log10(R[k] + 1e-30)
        ok = (CEN >= f1 * 2 ** (-1 / 6)) & (a > a.max() - 50) & (b > b.max() - 50)
        for j in np.flatnonzero(ok): out.append((m, lay, j, a[j] - b[j], int(round(3 * np.log2(CEN[j] / f1)))))
    return out
def als(keys, cols, d, ncol):
    """d ~ a[key] + e[col]; returns e (mean 0 over the cols seen), residual"""
    ku, ki = np.unique(keys, return_inverse=True); a = np.zeros(len(ku)); e = np.zeros(ncol)
    for _ in range(60):
        a = np.bincount(ki, d - e[cols], len(ku)) / np.bincount(ki, minlength=len(ku))
        cnt = np.bincount(cols, minlength=ncol); e = np.where(cnt > 0, np.bincount(cols, d - a[ki], ncol) / np.maximum(cnt, 1), 0)
    seen = cnt > 0; e[seen] -= e[seen].mean()
    a = np.bincount(ki, d - e[cols], len(ku)) / np.bincount(ki, minlength=len(ku))
    return e, cnt, d - a[ki] - e[cols], d - np.bincount(ki, d, len(ku))[ki] / np.bincount(ki, minlength=len(ku))[ki]
sets = sys.argv[3].split(","); layers = sys.argv[4].split(",") if len(sys.argv) > 4 else ["8", "13"]
print("band Hz  " + "".join(f"{c:6.0f}" if c < 1000 else f"{c/1000:5.1f}k" for c in CEN))
allr = {}
for ref in sets:
    r = rows(ref, layers)
    if not r:
        print(f"{ref:11}no note in common with {MODEL} at layers {','.join(layers)}: not compared"); continue
    m, lay, j, d, rel = (np.array(c) for c in zip(*r)); key = m * 100 + np.array([int(l) for l in lay])
    e, cnt, res, res0 = als(key, j, d, 29)
    relc = rel - rel.min(); e2, _, res2, _ = als(key, relc, d, relc.max() + 1)
    # register consistency: the curve fitted on each half of the keyboard
    print(f"{ref:11}" + "".join(f"{v:6.1f}" if c > 5 else "     ." for v, c in zip(e, cnt)))
    lo = m < 60
    if lo.sum() < 30 or (~lo).sum() < 30:
        print(f"   rms before {res0.std():.2f} dB, after a fixed curve by frequency {res.std():.2f} (-{100*(1-res.var()/res0.var()):.0f} % var); n={len(d)}, {len(np.unique(key))} notes"); allr[ref] = (e, cnt); continue
    elo = als(key[lo], j[lo], d[lo], 29); ehi = als(key[~lo], j[~lo], d[~lo], 29)
    both = (elo[1] > 5) & (ehi[1] > 5)
    print(f"   rms before {res0.std():.2f} dB, after a fixed curve by frequency {res.std():.2f} (-{100*(1-res.var()/res0.var()):.0f} % var), by partial rank instead {res2.std():.2f} (-{100*(1-res2.var()/res0.var()):.0f} %); "
          f"bass-half vs treble-half curves differ by {np.sqrt(np.mean((elo[0][both]-ehi[0][both]-(elo[0][both]-ehi[0][both]).mean())**2)):.1f} dB rms; n={len(d)}, {len(np.unique(key))} notes")
    allr[ref] = (e, cnt)
if len(allr) > 1:
    E = np.array([np.where(c > 5, e, np.nan) for e, c in allr.values()]); some = ~np.isnan(E).all(0)
    for nm, fn in (("mean", np.nanmean), ("sd", np.nanstd)):
        print(f"{nm:11}" + "".join(f"{fn(E[:, j]):6.1f}" if some[j] else "     ." for j in range(29)))
if allr:
    np.savez(f"{S}/curves_{MODEL}.npz", **{k: np.where(c > 5, e, np.nan) for k, (e, c) in allr.items()})
