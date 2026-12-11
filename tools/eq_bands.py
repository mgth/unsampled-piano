#!/usr/bin/env python3
"""Third-octave band powers (25 Hz-16 kHz) of every note file of a set
(<note>v<layer>.wav|flac, sharps or flats), over the 1.8 s after the onset,
channels' powers averaged. A file that ends before the 1.8 s are over is left
out and counted: every note is read on the same duration, so that a shorter
reference is not compared with more of the model's decay.
  tools/eq_bands.py <set dir> <out.npz>     -> {"<midi>v<layer>": [29]}"""
import os, re, subprocess, sys, numpy as np
from multiprocessing import Pool
CEN = np.array([25 * 2 ** (i / 3) for i in range(29)])
WINDOW = 1.8  # s after the onset
STEPS = {"C": 0, "D": 2, "E": 4, "F": 5, "G": 7, "A": 9, "B": 11}
def key(stem):
    """'A#3v13' or 'Bb3v13' -> '58v13'; None when the name is not a note's."""
    m = re.fullmatch(r"([A-Ga-g])([#b]?)(-?\d+)v(\d+)", stem)
    if not m: return None
    midi = STEPS[m[1].upper()] + {"#": 1, "b": -1, "": 0}[m[2]] + 12 * (int(m[3]) + 1)
    return f"{midi}v{int(m[4])}"
def one(path):
    ch = int(subprocess.run(["soxi", "-c", path], capture_output=True, text=True).stdout or 1)
    raw = subprocess.run(["sox", path, "-t", "f32", "-r", "48000", "-"], check=True, capture_output=True).stdout
    x = np.frombuffer(raw, dtype=np.float32).astype(float).reshape(-1, ch)
    p = (x ** 2).sum(1)
    if p.max() <= 0: return "silent"
    # onset: summed power first reaches 1 % of its peak (5 ms smoothing)
    k = 240; ps = np.convolve(p, np.ones(k) / k, mode="same")
    s0 = int(np.argmax(ps > 0.01 * ps.max()))
    n = int(WINDOW * 48000)
    if len(x) - s0 < n: return "short"
    seg = x[s0:s0 + n]
    w = np.hanning(2 * 2400)  # 50 ms fades only: keep the attack
    win = np.ones(n); win[:120] = np.linspace(0, 1, 120); win[-2400:] = w[2400:]
    S = (np.abs(np.fft.rfft(seg * win[:, None], axis=0)) ** 2).mean(1)
    f = np.fft.rfftfreq(n, 1 / 48000)
    return np.array([S[(f >= c * 2 ** (-1 / 6)) & (f < c * 2 ** (1 / 6))].sum() for c in CEN])
if __name__ == "__main__":
    d, out = sys.argv[1], sys.argv[2]
    files = sorted(f for f in os.listdir(d) if f.endswith((".wav", ".flac")) and key(os.path.splitext(f)[0]))
    with Pool(4) as pool: res = pool.map(one, [os.path.join(d, f) for f in files])
    kept = {key(os.path.splitext(f)[0]): r for f, r in zip(files, res) if not isinstance(r, str)}
    np.savez(out, **kept)
    short = [os.path.splitext(f)[0] for f, r in zip(files, res) if isinstance(r, str) and r == "short"]
    print(f"{d}: {len(files)} notes, {len(kept)} measured, {len(short)} shorter than {WINDOW} s left out"
          + (f" ({' '.join(short[:12])}{' ...' if len(short) > 12 else ''})" if short else "")
          + (f", {sum(isinstance(r, str) and r == 'silent' for r in res)} silent" if any(isinstance(r, str) and r == "silent" for r in res) else ""))
