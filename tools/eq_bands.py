#!/usr/bin/env python3
"""Third-octave band powers (25 Hz-16 kHz) of every note file of a set,
0-1.8 s after the onset, channels' powers averaged. -> npz {name: [29]}"""
import os, subprocess, sys, numpy as np
from multiprocessing import Pool
CEN = np.array([25 * 2 ** (i / 3) for i in range(29)])
def one(path):
    ch = int(subprocess.run(["soxi", "-c", path], capture_output=True, text=True).stdout or 1)
    raw = subprocess.run(["sox", path, "-t", "f32", "-r", "48000", "-"], check=True, capture_output=True).stdout
    x = np.frombuffer(raw, dtype=np.float32).astype(float).reshape(-1, ch)
    p = (x ** 2).sum(1)
    if p.max() <= 0: return None
    # onset: summed power first reaches 1 % of its peak (5 ms smoothing)
    k = 240; ps = np.convolve(p, np.ones(k) / k, mode="same")
    s0 = int(np.argmax(ps > 0.01 * ps.max()))
    seg = x[s0:s0 + int(1.8 * 48000)]
    if len(seg) < 48000: return None
    n = len(seg); w = np.hanning(2 * 2400)  # 50 ms fades only: keep the attack
    win = np.ones(n); win[:120] = np.linspace(0, 1, 120); win[-2400:] = w[2400:]
    S = (np.abs(np.fft.rfft(seg * win[:, None], axis=0)) ** 2).mean(1)
    f = np.fft.rfftfreq(n, 1 / 48000)
    return np.array([S[(f >= c * 2 ** (-1 / 6)) & (f < c * 2 ** (1 / 6))].sum() for c in CEN])
if __name__ == "__main__":
    d, out = sys.argv[1], sys.argv[2]
    files = sorted(f for f in os.listdir(d) if f.endswith((".wav", ".flac")))
    with Pool(4) as pool: res = pool.map(one, [os.path.join(d, f) for f in files])
    np.savez(out, **{os.path.splitext(f)[0]: r for f, r in zip(files, res) if r is not None})
    print(d, len(files), sum(r is not None for r in res))
