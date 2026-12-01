# Output equaliser

Status as of 2026-12-01.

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

The responses are those of R. Bristow-Johnson's Audio EQ Cookbook (peaking, low shelf and high shelf with a Q), computed with the trapezoidal state-variable filter (Zavalishin's topology-preserving transform, in A. Simper's "Linear Trapezoidal Integrated SVF" form), with f64 state and coefficients, one state per output channel and band. Static, it has the Cookbook's transfer functions exactly: `Eq::response_db` computes them from the Cookbook's biquads, and the SVFs measured on sines agree with it within 3·10⁻⁵ dB (each shape, cut and boost, Q 0.5–4). With A = 10^(gain/40) and t = tan(π f/fs): a bell has g = t, k = 1/(Q A), m0 = 1, m1 = k (A² − 1), m2 = 0; a low shelf g = t/√A, k = 1/Q, m0 = 1, m1 = k (A − 1), m2 = A² − 1; a high shelf g = t √A, k = 1/Q, m0 = A², m1 = k (1 − A) A, m2 = 1 − A². Frequencies are kept within 1 Hz–0.45 × the sample rate, Q within 0.01–1000, and the gain the filters are computed with within ±60 dB (far beyond the interface's ±18 dB, only so that a wild value cannot give coefficients that are not finite).

**Why this structure.** The equaliser is automated while it plays. The first version swapped the biquads' coefficients under their state, and moving a band could blow up: an impulse of 0.01, then silence, through a +12 dB, Q 10 bell moved between 20 and 150 Hz every 1024 samples passed full scale in 0.77 s and went non-finite in 6.3 s; +6 dB, Q 10, 20/400 Hz every 512 samples, an impulse of 0.1, non-finite in 1.1 s. In the trapezoidal SVF, with no input, the state (ic1eq, ic2eq) is mapped at each sample by the Cayley transform (I − A)⁻¹(I + A) of A = g·[[−k, −1], [1, 0]], whose symmetric part −g k diag(1, 0) is ≤ 0 for any g > 0, k ≥ 0: its Euclidean norm never grows, whatever g and k do from one sample to the next (the tests draw the coefficients at random at every sample: the largest ratio of the norm from one sample to the next is 1 − 6·10⁻¹³). Through the same two runs the output now stays under the bound this gives (after the impulse, 2 |x0| max |m1|): 3.5·10⁻⁶ and 1.0·10⁻⁵.

All 19 parameters are live: they change while playing without rebuilding the instrument, through the same `Event::Param` path as the output gain and the limiter, applied from their event's own frame: the engine filters each sub-block span by span between the frames of its equaliser events, each span with the settings in force from its frame on, the state carried across (up to 16 changes at distinct frames per 64-sample sub-block; several at one frame make one, and beyond 16 the later ones replace the last recorded settings at its frame). The output does not depend on the caller's block size. A change does not jump: each band's coefficients (g, k, m0, m1, m2) move linearly to their new values over 20 ms (`eq::RAMP_S`), from the event's frame; a change mid-ramp starts a new ramp from where the coefficients are. g and k stay positive along a ramp, so the state's norm still never grows in silence. A band's targets (tan, pow) are recomputed only when one of its values changed, its per-sample coefficients only while it ramps; nothing is allocated on the audio thread. The interface shows them on their own page, **Equaliser**, next to the Player page (output gain, limiter). Its response is not plotted: the interface's curves are drawn against keys or velocities, not frequencies; `Eq::response_db` gives it for any frequency.

## Where it sits

In the engine (`Engine::process_into`), on every output channel, the stereo mix and the per-microphone outputs alike: the very last thing the engine does to its output, after the output gain, the noises, the body's halo, the room and the strings' forced response. Offline renders (`unsampled-piano-render`, piano-compare) therefore have it, and the output limiter (docs/limiter.md, in piano-control's slot) still comes after it.

The equaliser belongs to the preset: a listening set-up laid over an instrument (microphones, room) does not touch it, and loading an instrument brings its own. The bench and the compare tool render the equaliser as the preset says.

## Cost

A band at exactly 0 dB is not computed at all, nor is the stage when `eq.enabled` is below 0.5: flat, the output is the same, bit for bit, as without the equaliser (checked with tools/bitexact on five scenarios: notes, chords, glissando, a 30-note cluster, the soft pedals). A band brought back to 0 dB, or the stage switched off, first ramps to its flat coefficients (m0 = 1, m1 = m2 = 0: the output is the input exactly) and is skipped from the ramp's end. A band switched on starts from rest at its flat coefficients and ramps to its gain. An engine built with an equaliser in its preset has it from its first sample, with no ramp (`EqStage::settled`). A band with a value that is not finite counts as 0 dB, and a state that ever becomes non-finite (a non-finite input) goes back to rest at the end of its span; a preset with an equaliser value that is not finite does not load (the error names it). Each active band costs one SVF per output channel, and while it ramps one division per sample for its coefficients.

Tests: `eq` in piano-core (flat or off leaves the samples bit-identical, and so does a band brought back to flat once its ramp has run out; the flat coefficients are m0 = 1, m1 = m2 = 0 exactly; a +6 dB bell at 1 kHz raises a 1 kHz sine by 6 dB and leaves 100 Hz and 10 kHz within 0.3 dB; the shelves reach their gain beyond their corner; `response_db` agrees with the measured gain, and the SVFs with the Cookbook's responses; in silence the state's norm never grows under coefficients drawn at random at every sample; the two runs above stay finite and under their bound; a +12 dB step on a sine at its crest makes no sample-to-sample step larger than the steady states' (without the ramp it jumps by 1.47 against 0.26); non-finite values are skipped and the state recovers), `tests/eq.rs` in piano-control (a band set live filters the output exactly as the stage does; switched off, the output is flat again bit for bit once the ramp has run out; a band at 0 dB changes nothing; a change at frame 63 leaves frames 0–62 untouched; +12 dB at frame 8 then 0 dB at frame 48 is heard; the output is the same in blocks of 64 and 256; an equaliser in the preset applies from the first sample), piano-host (old and partial presets load; a non-finite value is an error naming the field) and piano-plugin (a project saved before the equaliser, restored on an instance whose equaliser is set, comes back flat).

In the plugin, a host restores only the parameters a saved state holds: a project saved before the equaliser would keep the instance's current equaliser. The plugin's `filter_state` adds each missing `eq.*` parameter with its flat value, so that the controls and the engine read flat, as the saved model does.

## Fitted against the reference pianos

Tried on 2026-11-29 and measured again on 2026-12-01 (Concert grand, bench listening): can one fixed curve bring the model nearer to the real pianos, and to Splendid first? **Hardly, and the shipped preset stays flat.**

**The spectra.** Third-octave powers of every note over the 1.8 s after the onset, mf and ff, the model minus each piano, each note's own level taken off, from the fundamental's band up. A file that ends before the 1.8 s are over is left out and counted (Splendid's A#7 ff, Helgesson's C8 pp and mf), so that both sides of a pair are read on the same duration; the sets are joined on the note and layer, whatever the spelling of the file names.

    tools/eq_bands.py <set dir> <dir>/<set>.npz        # each reference set, and the model's renders as model.npz
    tools/eq_curve.py <dir> model splendid,iowa,salamander,headroom,helgesson,liang,plath,bivib_grand

The best fixed curve by frequency (one free value per third octave, more than six bands can do) leaves most of the distance:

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

Above 250 Hz the curves of the eight pianos disagree by 1.6–4.6 dB (sd) and their mean stays within ±2 dB of flat, with one exception (500–630 Hz, the model 2–3 dB under, sd 1.6–2.0): what a curve would correct there is each recording's own colour. Below, they agree better: the model is 5–6 dB weak at 100–125 Hz (sd 3.6 and 2.0) and 3 dB at 160–200 Hz (sd 1.4). Those bands are read on the bass keys only (from the fundamental up): it is the bass's fundamental region against its overtones, a matter of the instrument (docs/bass_radiation.md), not of the desk.

**The six bands.** `tools/eq_fit.py <dir>/curves_model.npz <set>[,<set>…]` fits the six bands to the opposite of one set's curve, or of the mean of several, and prints the `[eq]` section. The values are fitted, with no physical reading. Those scored below (frequency Hz / gain dB / Q):

| Band | Fitted to Splendid | Fitted to the mean of the eight |
|---|---|---|
| `eq.low` | 202 / +8.8 / 0.71 | 225 / +9.0 / 0.71 |
| `eq.b1` | 60 / −8.9 / 4.00 | 65 / −9.0 / 3.11 |
| `eq.b2` | 567 / +6.4 / 4.00 | 557 / +8.0 / 4.00 |
| `eq.b3` | 2261 / −4.4 / 4.00 | 2241 / −5.2 / 4.00 |
| `eq.b4` | 6419 / +9.0 / 0.45 | 3000 / +5.1 / 0.40 |
| `eq.high` | 3000 / −6.8 / 0.71 | 7108 / −1.6 / 0.71 |

They leave 0.7 dB rms of curves of 2.5 and 2.3 dB rms. The third trial is a single bell at the pianos' common trait: `eq.b1` 120 Hz, +5.5 dB, Q 1.

**The tool's score** (`unsampled-piano-compare --preset <the Concert grand with the [eq] section appended> --score out.json --score-notes`, measures version 9, band of the eight real pianos; against Splendid alone, the mean distance |model − Splendid| over its notes, from the `notes` of the report):

| Equaliser | off | mean | Brightness, sustain (Splendid) | Partials 2–4 (Splendid, dB) | Lines 2.5–4 kHz, 1.2–2.2 s (Splendid, dB) |
|---|---|---|---|---|---|
| flat | 775 | 1.113 | 0.47 | 10.6 | 13.2 |
| one bell, 120 Hz, +5.5 dB, Q 1 | 789 | 1.125 | 0.38 | 10.0 | 14.0 |
| six bands fitted to Splendid | 815 | 1.144 | 0.38 | 10.4 | 15.1 |
| six bands fitted to the mean | 779 | 1.120 | 0.36 | 10.7 | 13.6 |

The fitted curves help the sustain's brightness (22 off → 13 or 14) and cost more elsewhere: the attack's brightness, the rise time, the spectral tilt, and the late partial lines above 1.2 kHz, already 12–29 dB under Splendid, which go further down. The model's distance to the real pianos moves with time within the note (bright enough at the attack, too dark after a second: docs/sustain.md) and with the key; a fixed filter can only trade one for the other.

So the equaliser is there for the listener's taste and for matching a given recording, and it is not used to tune the Concert grand. The one thing the pianos agree on, the weak 100–200 Hz of the bass, is left to be fixed in the board.
