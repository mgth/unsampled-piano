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
      [--offsets 0,3,6] [--jobs 4] [--threads 4] [--keep DIR] [--bin PATH] [--check]

The renderer is built first (cargo build --release -p piano-render) and the
executable Cargo reports is the one run, so the guard always measures the
current code; --bin PATH runs a given executable instead, without building.
The renders go to a scratch directory under out/output_level, removed at the
end even when a render or a measurement fails, or to --keep DIR, kept.

Loudness is measured here, as BS.1770 / EBU R128 (K-weighting, 400 ms blocks
every 100 ms, gates at −70 LUFS and −10 LU) with every channel weighted 1, as
the player's meter: a listening set-up that writes one channel per microphone
is not a surround layout, and ffmpeg's ebur128 would weight its channels as
one (it reads within 0.1 LU of ffmpeg on a stereo file).

With --check it is a guard: it fails (exit status 1) when a render has
non-finite samples, when the model's loudness strays from the recordings' by
more than 1.5 dB on average, or when the limiter would work on a piece more
than 1 % of the time or by more than 2 dB at the level as it is. Run it after a
change that may move the output level (gains, microphones, the board's
radiation): the shipped preset with its default listening set-up is what a
player hears first.

Needs cargo, numpy and scipy (docs/limiter.md, "The output level").
"""
import argparse, json, os, subprocess, sys, tempfile
from concurrent.futures import ThreadPoolExecutor
import numpy as np
from scipy.io import wavfile
from scipy.signal import lfilter

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
# From soft to loud: two quiet pieces, a nocturne-like one, three loud ones.
PIECES = ["grieg_butterfly", "mz_331_2", "chpn-p19", "schu_143_3", "liz_et6", "chpn-e01"]
CEILING_DB = -1.0
RELEASE_S = 0.1
# The machine's budget: jobs × threads per render (voices and the instrument's
# build, PIANO_BUILD_THREADS) stay within it; Cargo builds on as many.
MAX_THREADS = 16
# The guard's tolerances (--check).
MAX_MEAN_DB = 1.5
MAX_LIMITER_SHARE = 1.0
MAX_LIMITER_DB = 2.0


def build():
    """Build the renderer with Cargo and return the executable it reports."""
    r = subprocess.run(["nice", "-n", "19", "ionice", "-c3", "cargo", "build", "--release", "-j", str(MAX_THREADS), "-p", "piano-render",
                        "--message-format=json-render-diagnostics"],
                       cwd=ROOT, stdout=subprocess.PIPE, text=True)
    if r.returncode != 0:
        sys.exit("output level: the renderer does not build")
    exe = None
    for line in r.stdout.splitlines():
        try:
            m = json.loads(line)
        except ValueError:
            continue
        if m.get("reason") == "compiler-artifact" and m.get("target", {}).get("name") == "unsampled-piano-render" \
                and m.get("executable"):
            exe = m["executable"]
    if not exe:
        sys.exit("output level: Cargo reported no unsampled-piano-render executable")
    return exe


def to_float(x):
    """Samples as float64 in [−1, 1), whatever the WAV's sample format."""
    if x.dtype == np.uint8:
        return (x.astype(np.float64) - 128) / 128
    if np.issubdtype(x.dtype, np.integer):
        return x.astype(np.float64) / -float(np.iinfo(x.dtype).min)
    return x.astype(np.float64)


def k_weighting(sr):
    """The two BS.1770 K-weighting stages for any sample rate, as libebur128."""
    f0, g, q = 1681.974450955533, 3.999843853973347, 0.7071752369554196
    k = np.tan(np.pi * f0 / sr)
    vh = 10 ** (g / 20)
    vb = vh ** 0.4996667741545416
    a0 = 1 + k / q + k * k
    shelf = ([(vh + vb * k / q + k * k) / a0, 2 * (k * k - vh) / a0, (vh - vb * k / q + k * k) / a0],
             [1.0, 2 * (k * k - 1) / a0, (1 - k / q + k * k) / a0])
    f0, q = 38.13547087602444, 0.5003270373238773
    k = np.tan(np.pi * f0 / sr)
    a0 = 1 + k / q + k * k
    highpass = ([1.0, -2.0, 1.0], [1.0, 2 * (k * k - 1) / a0, (1 - k / q + k * k) / a0])
    return shelf, highpass


def loudness(x, sr):
    """Integrated loudness (LUFS), every channel weighted 1; −inf when all is gated out."""
    x = x.reshape(len(x), -1)
    shelf, highpass = k_weighting(sr)
    y = lfilter(*highpass, lfilter(*shelf, x, axis=0), axis=0)
    e = np.concatenate([[0.0], np.cumsum((y * y).sum(axis=1))])
    n, hop = int(round(0.4 * sr)), int(round(0.1 * sr))
    if len(x) < n:
        return float("-inf")
    starts = np.arange(0, len(x) - n + 1, hop)
    z = (e[starts + n] - e[starts]) / n
    lufs = lambda v: -0.691 + 10 * np.log10(v) if v > 0 else float("-inf")
    z = z[z > 10 ** ((-70 + 0.691) / 10)]
    if len(z) == 0:
        return float("-inf")
    z = z[z > 10 ** ((lufs(z.mean()) - 10 + 0.691) / 10)]
    return lufs(z.mean())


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


def non_finite(x):
    """Number of samples that are NaN or infinite."""
    return int(x.size - np.count_nonzero(np.isfinite(x)))


def analyse(a, offsets, wavs):
    """Print the table; return the guard's faults."""
    head = f"{'piece':16s} {'real LUFS/peak':>15s} {'model LUFS/peak':>16s} {'diff':>5s}"
    print(head + "".join(f" | {f'{o:+g} dB: LUFS, limiter':>26s}" for o in offsets))
    diffs, faults = [], []
    for name, wav in zip(PIECES, wavs):
        sr_r, xr = wavfile.read(os.path.join(a.mus, f"MAPS_MUS-{name}_ENSTDkCl.wav"))
        xr = to_float(xr)
        sr, x = wavfile.read(wav)
        x = to_float(x)
        bad = non_finite(x)
        if bad:
            faults.append(f"{name}: the render has {bad} non-finite samples of {x.size}")
            print(f"{name:16s} the render has {bad} non-finite samples", flush=True)
            continue
        lr, pr = loudness(xr, sr_r), peak_db(xr)
        lm, pm = loudness(x, sr), peak_db(x)
        if not all(np.isfinite([lr, pr, lm, pm])):
            faults.append(f"{name}: a measure is not finite (real {lr} LUFS, {pr} dBFS; model {lm} LUFS, {pm} dBFS)")
            print(f"{name:16s} {lr:7.1f} {pr:6.1f}  {lm:8.1f} {pm:6.1f}  not finite", flush=True)
            continue
        diffs.append(lm - lr)
        row = f"{name:16s} {lr:7.1f} {pr:6.1f}  {lm:8.1f} {pm:6.1f}  {lm - lr:+5.1f}"
        for o in offsets:
            share, most = limiter(x * 10 ** (o / 20), sr)
            if o == 0.0 and (share > MAX_LIMITER_SHARE or most > MAX_LIMITER_DB):
                faults.append(f"{name}: the limiter works {share:.2f} % of the time, up to {most:.1f} dB")
            lim = "idle" if most == 0 else f"{share:.2f} % ≤ {most:.1f} dB"
            row += f" | {lm + o:6.1f} {lim:>19s}"
        print(row, flush=True)
    if diffs:
        mean = float(np.mean(diffs))
        print(f"model − real: mean {mean:+.1f} dB, from {min(diffs):+.1f} to {max(diffs):+.1f}")
        if abs(mean) > MAX_MEAN_DB:
            faults.append(f"the model is {mean:+.1f} dB from the recordings on average (at most ±{MAX_MEAN_DB})")
    else:
        faults.append("no piece could be measured")
    return faults


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("mus", help="MAPS ENSTDkCl/MUS directory (MIDI and WAV of each piece)")
    ap.add_argument("--preset", default=os.path.join(ROOT, "presets", "instruments", "Concert grand", "concert_grand.toml"),
                    help="instrument preset (default: the shipped Concert grand)")
    ap.add_argument("--listening", action="append", default=[])
    ap.add_argument("--offsets", default="0,3,6", help="level offsets to try (dB), comma-separated")
    ap.add_argument("--jobs", type=int, default=4)
    ap.add_argument("--threads", type=int, default=4, help=f"threads per render (1 to {MAX_THREADS})")
    ap.add_argument("--keep", help="write the renders to this directory and keep them")
    ap.add_argument("--bin", help="run this renderer executable instead of building one")
    ap.add_argument("--check", action="store_true", help="fail when the level strays from the recordings' (a guard)")
    a = ap.parse_args()
    offsets = [float(v) for v in a.offsets.split(",")]
    if a.check and 0.0 not in offsets:
        offsets = [0.0] + offsets
    threads = min(max(a.threads, 1), MAX_THREADS)
    if threads != a.threads:
        print(f"output level: {a.threads} threads per render clamped to {threads}", file=sys.stderr)
    jobs = max(1, min(a.jobs, MAX_THREADS // threads))
    binary = os.path.abspath(a.bin) if a.bin else build()

    def render(out, name):
        cmd = ["nice", "-n", "19", "ionice", "-c3", binary, "--threads", str(threads)]
        if a.preset:
            cmd += ["--preset", a.preset]
        for l in a.listening:
            cmd += ["--listening", l]
        wav = os.path.join(out, f"{name}.wav")
        cmd += ["midi", os.path.join(a.mus, f"MAPS_MUS-{name}_ENSTDkCl.mid"), wav]
        # The instrument's build runs on threads of its own (half the
        # machine by default): held to the render's share as well.
        env = dict(os.environ, PIANO_BUILD_THREADS=str(threads), RAYON_NUM_THREADS=str(threads))
        r = subprocess.run(cmd, capture_output=True, text=True, env=env)
        if r.returncode != 0:
            raise RuntimeError(f"rendering {name} failed (status {r.returncode}):\n{r.stderr.strip()}")
        return wav

    def run(out):
        with ThreadPoolExecutor(jobs) as pool:
            wavs = list(pool.map(lambda n: render(out, n), PIECES))
        return analyse(a, offsets, wavs)

    try:
        if a.keep:
            os.makedirs(a.keep, exist_ok=True)
            faults = run(a.keep)
        else:
            scratch = os.path.join(ROOT, "out", "output_level")
            os.makedirs(scratch, exist_ok=True)
            try:
                with tempfile.TemporaryDirectory(dir=scratch) as out:
                    faults = run(out)
            finally:
                try:
                    os.rmdir(scratch)
                except OSError:
                    pass
    except RuntimeError as e:
        sys.exit(f"output level: {e}")
    if a.check:
        for f in faults:
            print(f"FAIL {f}")
        print("output level: " + ("FAIL" if faults else "ok"))
        return 1 if faults else 0


if __name__ == "__main__":
    sys.exit(main())
