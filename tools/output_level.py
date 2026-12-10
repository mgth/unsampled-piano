#!/usr/bin/env python3
"""The engine's output level against a real piano recorded at one fixed gain.

Renders pieces of MAPS ENSTDkCl (a Yamaha Disklavier upright, close
microphones, one recording gain for every piece: the loudest peak near
−3 dBFS) from their MIDI, and prints for each the model's integrated loudness
(EBU R128) and peak beside the recording's, then how hard the output limiter
(−1 dBFS, no look-ahead, 100 ms release, as piano_core::limiter) would work if
the level were raised by each of the given offsets. The offline renderer
writes the engine's output without the limiter, so the peaks can pass 0 dBFS.

  tools/output_level.py <MAPS ENSTDkCl/MUS dir> [--preset P] [--listening L]...
      [--offsets 0,3,6] [--jobs 4] [--threads 4] [--keep DIR] [--check]

With --check it is a guard: it fails (exit status 1) when the model's
loudness strays from the recordings' by more than 1.5 dB on average, or when
the limiter would work on a piece more than 1 % of the time or by more than
2 dB at the level as it is. Run it after a change that may move the output
level (gains, microphones, the board's radiation): the shipped preset with
its default listening set-up is what a player hears first.

Needs ffmpeg (loudness), numpy and scipy (docs/limiter.md, "The output level").
"""
import argparse, os, re, subprocess, sys, tempfile
from concurrent.futures import ThreadPoolExecutor
import numpy as np
from scipy.io import wavfile

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
# From soft to loud: two quiet pieces, a nocturne-like one, three loud ones.
PIECES = ["grieg_butterfly", "mz_331_2", "chpn-p19", "schu_143_3", "liz_et6", "chpn-e01"]
CEILING_DB = -1.0
RELEASE_S = 0.1
# The guard's tolerances (--check).
MAX_MEAN_DB = 1.5
MAX_LIMITER_SHARE = 1.0
MAX_LIMITER_DB = 2.0


def loudness(path):
    r = subprocess.run(["ffmpeg", "-nostats", "-hide_banner", "-i", path, "-af", "ebur128", "-f", "null", "-"],
                       capture_output=True, text=True, check=True)
    return float(re.findall(r"I:\s+(-?[\d.]+) LUFS", r.stderr)[-1])


def peak_db(x):
    return 20 * np.log10(max(float(np.abs(x).max()), 1e-12))


def limiter(x, sr):
    """Share of the time the limiter works and its largest reduction (dB)."""
    ceil = 10 ** (CEILING_DB / 20)
    rel = 1 - np.exp(-1 / (RELEASE_S * sr))
    pk = np.abs(x).max(axis=1) if x.ndim > 1 else np.abs(x)
    over = np.nonzero(pk > ceil)[0]
    if len(over) == 0:
        return 0.0, 0.0
    # The gain is back to unity within a second of the last over: only those
    # stretches are run sample by sample.
    segs = []
    for i in over:
        if segs and i <= segs[-1][1]:
            segs[-1][1] = min(len(pk), i + int(sr))
        else:
            segs.append([i, min(len(pk), i + int(sr))])
    working, lowest = 0, 1.0
    for a, b in segs:
        g = 1.0
        for p in pk[a:b].tolist():
            w = ceil / p if p > ceil else 1.0
            g = w if w < g else g + (w - g) * rel
            working += g < 0.999
            lowest = min(lowest, g)
    return 100.0 * working / len(pk), -20 * np.log10(lowest)


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("mus", help="MAPS ENSTDkCl/MUS directory (MIDI and WAV of each piece)")
    ap.add_argument("--preset", default=os.path.join(ROOT, "presets", "instruments", "Concert grand", "concert_grand.toml"),
                    help="instrument preset (default: the shipped Concert grand)")
    ap.add_argument("--listening", action="append", default=[])
    ap.add_argument("--offsets", default="0,3,6", help="level offsets to try (dB), comma-separated")
    ap.add_argument("--jobs", type=int, default=4)
    ap.add_argument("--threads", type=int, default=4)
    ap.add_argument("--keep", help="keep the renders in this directory")
    ap.add_argument("--check", action="store_true", help="fail when the level strays from the recordings' (a guard)")
    a = ap.parse_args()
    offsets = [float(v) for v in a.offsets.split(",")]
    if a.check and 0.0 not in offsets:
        offsets = [0.0] + offsets
    binary = os.path.join(ROOT, "target", "release", "unsampled-piano-render")
    out = a.keep or tempfile.mkdtemp(dir=os.path.join(ROOT, "out") if os.path.isdir(os.path.join(ROOT, "out")) else None)
    os.makedirs(out, exist_ok=True)

    def render(name):
        cmd = ["nice", "-n", "19", "ionice", "-c3", binary, "--threads", str(a.threads)]
        if a.preset:
            cmd += ["--preset", a.preset]
        for l in a.listening:
            cmd += ["--listening", l]
        wav = os.path.join(out, f"{name}.wav")
        cmd += ["midi", os.path.join(a.mus, f"MAPS_MUS-{name}_ENSTDkCl.mid"), wav]
        subprocess.run(cmd, check=True, capture_output=True)
        return wav

    with ThreadPoolExecutor(max(1, min(a.jobs, 16 // max(1, a.threads)))) as pool:
        wavs = list(pool.map(render, PIECES))

    head = f"{'piece':16s} {'real LUFS/peak':>15s} {'model LUFS/peak':>16s} {'diff':>5s}"
    print(head + "".join(f" | {f'{o:+g} dB: LUFS, limiter':>26s}" for o in offsets))
    diffs, faults = [], []
    for name, wav in zip(PIECES, wavs):
        real = os.path.join(a.mus, f"MAPS_MUS-{name}_ENSTDkCl.wav")
        _, xr = wavfile.read(real)
        sr, x = wavfile.read(wav)
        x = x.astype(np.float32)
        lr, lm = loudness(real), loudness(wav)
        pr = peak_db(xr.astype(np.float32) / (32768.0 if xr.dtype == np.int16 else 1.0))
        diffs.append(lm - lr)
        row = f"{name:16s} {lr:7.1f} {pr:6.1f}  {lm:8.1f} {peak_db(x):6.1f}  {lm - lr:+5.1f}"
        for o in offsets:
            share, most = limiter(x * 10 ** (o / 20), sr)
            if o == 0.0 and (share > MAX_LIMITER_SHARE or most > MAX_LIMITER_DB):
                faults.append(f"{name}: the limiter works {share:.2f} % of the time, up to {most:.1f} dB")
            lim = "idle" if most == 0 else f"{share:.2f} % ≤ {most:.1f} dB"
            row += f" | {lm + o:6.1f} {lim:>19s}"
        print(row, flush=True)
    mean = float(np.mean(diffs))
    print(f"model − real: mean {mean:+.1f} dB, from {min(diffs):+.1f} to {max(diffs):+.1f}")
    if abs(mean) > MAX_MEAN_DB:
        faults.append(f"the model is {mean:+.1f} dB from the recordings on average (at most ±{MAX_MEAN_DB})")
    if not a.keep:
        for w in wavs:
            os.remove(w)
        try:
            os.rmdir(out)
        except OSError:
            pass
    if a.check:
        for f in faults:
            print(f"FAIL {f}")
        print("output level: " + ("FAIL" if faults else "ok"))
        return 1 if faults else 0


if __name__ == "__main__":
    sys.exit(main())
