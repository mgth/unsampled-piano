# Output equaliser

Status as of 2026-11-29.

## What it is

The equaliser of the recording chain: the desk after the microphones, not a part of the piano. It stands for nothing in the instrument. Its settings are a matter of taste, or fitted to a recording, and are never measured on a piano. It must not hide a fault of the instrument's model: a tone that is wrong is fixed where it comes from (the felt, the strings, the board, the microphones), and the equaliser stays for what a sound engineer would do to a good recording.

It is flat by default (every gain 0 dB), and a preset or saved state from before it reads flat.

## The bands

Six bands in series, in this order, each with a frequency (Hz), a gain (dB) and a Q:

| Path | Shape | Default frequency | Default Q |
|---|---|---|---|
| `eq.low` | low shelf | 100 Hz | 0.707 |
| `eq.b1` | peaking bell | 250 Hz | 1 |
| `eq.b2` | peaking bell | 800 Hz | 1 |
| `eq.b3` | peaking bell | 2.5 kHz | 1 |
| `eq.b4` | peaking bell | 6 kHz | 1 |
| `eq.high` | high shelf | 10 kHz | 0.707 |

Each band is `eq.<band>.freq`, `eq.<band>.gain_db` and `eq.<band>.q`, and `eq.enabled` (0 off, 1 on, on by default) switches the whole stage. The interface's ranges are 20 Hz–20 kHz, −18 to +18 dB and Q 0.2–10. A shelf's frequency is its midpoint (half its gain); a bell's Q of 1 spans about 1.4 octaves between its half-gain points.

The filters are the biquads of R. Bristow-Johnson's Audio EQ Cookbook (peaking, low shelf and high shelf with a Q), in transposed direct form II with f64 state, one state per output channel and band. Frequencies are kept under 0.45 × the sample rate.

All 19 parameters are live: they change while playing without rebuilding the instrument, through the same `Event::Param` path as the output gain and the limiter, applied from the sub-block (64 samples) of their event. A band's coefficients are recomputed only when one of its values changed; nothing is allocated on the audio thread. The interface shows them on their own page, **Equaliser**, next to the Player page (output gain, limiter). Its response is not plotted: the interface's curves are drawn against keys or velocities, not frequencies; `Eq::response_db` gives it for any frequency.

## Where it sits

In the engine (`Engine::process_into`), on every output channel, the stereo mix and the per-microphone outputs alike: the very last thing the engine does to its output, after the output gain, the noises, the body's halo, the room and the strings' forced response. Offline renders (`unsampled-piano-render`, piano-compare) therefore have it, and the output limiter (docs/limiter.md, in piano-control's slot) still comes after it.

The equaliser belongs to the preset: a listening set-up laid over an instrument (microphones, room) does not touch it, and loading an instrument brings its own. The bench and the compare tool render the equaliser as the preset says.

## Cost

A band at exactly 0 dB is not computed at all, nor is the stage when `eq.enabled` is below 0.5: flat, the output is the same, bit for bit, as without the equaliser (checked with tools/bitexact on five scenarios: notes, chords, glissando, a 30-note cluster, the soft pedals). A band switched on starts from rest. Each active band costs one biquad per output channel.

Tests: `eq` in piano-core (flat or off leaves the samples bit-identical; a +6 dB bell at 1 kHz raises a 1 kHz sine by 6 dB and leaves 100 Hz and 10 kHz within 0.3 dB; the shelves reach their gain beyond their corner; `response_db` agrees with the measured gain), `tests/eq.rs` in piano-control (a band set live filters the output exactly as the stage does, switched off the output is flat again bit for bit, a band at 0 dB changes nothing), and piano-host (old and partial presets load).

## Fitted against the reference pianos

Tried on 2026-11-29 (Concert grand, bench listening): can one fixed curve bring the model nearer to the real pianos, and to Splendid first? **Hardly, and the shipped preset stays flat.**

**The spectra.** Third-octave powers of every note, 0–1.8 s after the onset, mf and ff, the model minus each piano, each note's own level taken off, from the fundamental's band up (`tools/eq_bands.py <set dir> <out.npz>` for each set, then `tools/eq_curve.py <dir of the npz> model <sets>`). The best fixed curve by frequency (one free value per third octave, more than six bands can do) leaves most of the distance:

| Piano | rms before (dB) | after the best fixed curve | variance removed |
|---|---|---|---|
| Splendid | 5.2 | 4.8 | 17 % |
| Helgesson | 5.5 | 5.1 | 17 % |
| BiVib grand | 5.6 | 5.0 | 21 % |
| Liang | 6.3 | 5.4 | 28 % |
| Salamander | 5.6 | 4.7 | 29 % |
| Iowa | 5.7 | 4.8 | 30 % |
| Headroom | 6.6 | 5.3 | 35 % |
| Plath | 6.3 | 4.9 | 38 % |

Above 250 Hz the curves of the eight pianos disagree by 2–4.6 dB (sd) and average to within ±2 dB of flat, with one exception (500–630 Hz, the model 2–3 dB under, sd 1.5–1.9): what a curve would correct there is each recording's own colour. Below, they agree: the model is 5–6 dB weak at 100–160 Hz and 3 dB at 80 and 200 Hz against every piano (sd 1.3–1.9 dB). Those bands are read on the bass keys only (from the fundamental up): it is the bass's fundamental region against its overtones, a matter of the instrument (docs/bass_radiation.md), not of the desk.

**The tool's score** (`--score`, measures version 9, band of the eight real pianos; against Splendid alone, the mean distance |model − Splendid| on its 184 notes):

| Equaliser | off | mean | Brightness, sustain (Splendid) | Partials 2–4 (Splendid, dB) | Lines 2.5–4 kHz, 1.2–2.2 s (Splendid, dB) |
|---|---|---|---|---|---|
| flat | 775 | 1.113 | 0.47 | 10.6 | 13.2 |
| one bell, 120 Hz, +5.5 dB, Q 1 | 789 | 1.125 | 0.38 | 10.0 | 14.0 |
| six bands fitted to Splendid's curve | 826 | 1.145 | 0.40 | 10.2 | 15.7 |
| six bands fitted to the mean curve | 776 | 1.113 | 0.38 | 9.9 | 13.9 |

The fitted curves (values fitted, with no physical reading) help the sustain's balance (Brightness, sustain; Partials 2–4: 72 off → 52 with the mean curve) and cost as much elsewhere: the attack's brightness, the rise time, and the late partial lines above 1.2 kHz, already 12–29 dB under Splendid, which go further down. The model's distance to the real pianos moves with time within the note (bright enough at the attack, too dark after a second: docs/sustain.md) and with the key; a fixed filter can only trade one for the other.

So the equaliser is there for the listener's taste and for matching a given recording, and it is not used to tune the Concert grand. The one thing the pianos agree on, the weak 100–200 Hz of the bass, is left to be fixed in the board.
