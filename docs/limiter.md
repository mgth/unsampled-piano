# Output stage: level, meters, limiter, compressor

Status as of 2026-12-10.

## Why

A piano's attack is peaky: the treble's above all reaches full scale long before the music sounds loud. With close microphones and `output_gain_db` +3 dB, a single C6 or F#6 at velocity 110 peaked at +2 to +3 dBFS (+6.7 at 127), and dense fortissimo treble chords at +12 to +14 dBFS. The player and the plugin send floating-point samples as they are, so these overs clip further down the chain (a host's bus, a sound card, a Bluetooth encoder): a harsh crack on the loudest notes.

## The output level

The engine's level was raised by 9 dB (`OUTPUT_LEVEL_DB` in the engine; `output_gain_db` 0 means this level). Before, with the close microphones, performances sat at −30 to −37 LUFS and peaked at −8 to −19 dBFS, far under the system's other sounds. Unprocessed recordings of real grands (SMD, the same pieces) sit at −20 to −23 LUFS and peak near −2 dBFS. The ratio of peak to loudness was already the same for both (about 20 dB): the attacks were not too peaky, the whole was too low. Commercial piano records are louder still (−14 to −18 LUFS), after a limiter.

At the new level the limiter, on by default, catches the loudest treble chords. Over a Chopin nocturne it works on 0.01 % of the time, at most 1.4 dB.

### 2026-12-10: 3 dB more, and why not 9

The microphone set-ups of 2026-11-17 were levelled to the concert set-up's loudness, which took the close set-up down 7.4 dB and the mixed one (the default) 9.8 dB. The output had fallen to −21 to −29 LUFS again. `OUTPUT_LEVEL_DB` is now 12 dB.

The reference is a real piano recorded at one fixed gain: MAPS ENSTDkCl (a Disklavier upright, close microphones), whose pieces sit at −19 to −27 LUFS with the loudest peak at −2.8 dBFS. `tools/output_level.py` renders the same MIDI and simulates the limiter. With the mixed set-up and `output_gain_db` 0:

| piece | real LUFS / peak | 9 dB | 12 dB (now) | 16.4 dB (the October level) |
|---|---|---|---|---|
| Grieg, Butterfly | −25.9 / −11.4 | −29.4 | −26.4, limiter idle | −22.0, idle |
| Mozart K. 331/2 | −27.0 / −7.9 | −29.2 | −26.2, idle | −21.8, idle |
| Chopin op. 28/19 | −24.2 / −4.1 | −27.0 | −24.0, idle | −19.6, 0.8 % of the time, ≤ 2.9 dB |
| Schumann op. 143/3 | −22.2 / −2.9 | −25.2 | −22.2, idle | −17.8, 4.3 %, ≤ 4.3 dB |
| Liszt, étude 6 | −21.1 / −2.8 | −22.2 | −19.2, 0.3 %, ≤ 1.0 dB | −14.8, 7.4 %, ≤ 5.4 dB |
| Chopin op. 10/1 | −19.1 / −5.8 | −20.9 | −17.9, idle | −13.5, 9.2 %, ≤ 3.2 dB |

At 12 dB the model is within −0.5 to +1.9 dB of the recordings and the loudest playing reaches the ceiling. Restoring the full October level would put soft pieces near −20 LUFS, but the loud ones would spend several percent of their time several dB into the limiter. Without a look-ahead the limiter changes the gain from one sample to the next, and a few dB of it on an attack sound like a crack. This is the saturation heard when `output_gain_db` was raised.

The distance to the system's other sounds that remains is the instrument's dynamics. Mastered music and system sounds sit at −14 LUFS or above because they are compressed and limited. A piano recorded at a fixed gain is 20 dB from its peaks to its loudness, and a soft piece lies 8 dB under a loud one, as on a real piano.

### The guard

`tools/output_level.py <MAPS ENSTDkCl/MUS> --check` renders the six pieces with the shipped preset (Concert grand, its default microphones) and fails when the model strays from the recordings by more than 1.5 dB on average, or when the limiter would work on a piece more than 1 % of the time or by more than 2 dB. Run it after a change that may move the level: gains, microphone set-ups, the board's radiation. The level fell unseen once already, when the set-ups were levelled to one another.

## The indicators

The last stage of the audio path (`EngineSlot`, after the engines finishing their notes are added) counts the samples above full scale and keeps the output's peak. The controller's status carries them (`Status::clipped`, `peak`, since the last status), with the limiter's and the compressor's largest gain reductions (`limiting_db`, `compression_db`) and the loudness (`short_term_lufs`, `integrated_lufs`).

- In the interface, the status bar shows the loudness, a red **CLIP** for three seconds after samples went over (their count and the peak on hover), and **Compressor −x dB** and **Limiter −x dB** while they work.
- The player without a window adds them to its load report.

### The loudness meter

`piano_core::loudness`, after ITU-R BS.1770-4 / EBU R128, on the output as it leaves (after the limiter): the K-weighting on each channel, the channels' mean squares summed with a weight of 1, 100 ms steps. The status bar shows the **short-term** loudness (the last 3 s); its tooltip gives the **integrated** loudness since the start (400 ms blocks every 100 ms, gated at −70 LUFS, then 10 LU under the loudness of the blocks above), and a click starts it again. To set a level by ear and number: click, play a whole piece, read the integrated loudness.

The gating keeps the blocks in a histogram of 0.1 LU bins, so the integrated value is within 0.05 LU of the exact gating, with no allocation on the audio thread. With one output per microphone every output counts with a weight of 1.

Tests: `loudness` in piano-core (the K-weighting's published coefficients at 48 kHz; a 1 kHz sine at −20 dBFS on both channels reads −20 LUFS at 44.1, 48 and 96 kHz; quiet passages are gated out).

## The limiter

`limiter` (on by default) and `limiter_ceiling_db` (−1 dBFS by default, at most 0) are live parameters, on the interface's Player page (a switch and a slider).

It works on the sum of the engines, every channel alike (the stereo image stays). Without look-ahead (`limiter_lookahead_ms` 0, the default) it has no latency: the gain falls at once to what a sample above the ceiling needs, so nothing leaves above the ceiling, and comes back with a 100 ms time constant. A fall of a few dB from one sample to the next is a step in the waveform, heard as a crack.

With `limiter_lookahead_ms` (up to 5 ms) the output is delayed by L samples and the gain falls along a ramp before the peak: the smallest gain the next L + 1 samples need (a sliding minimum), averaged over L + 1 samples (a box filter). Each value averaged comes from a window that holds the peak, so the ramp reaches the peak's need at the peak; the delayed sample's own need is applied on top, so the ceiling holds whatever rounding does. At 2 ms the gain moves by at most 1/97 of its fall per sample. A change of the look-ahead while playing starts the delay line again from silence (a 1–5 ms gap), and switching the limiter off or on with a look-ahead changes the delay. The plugin does not report the delay to its host: for a played instrument 1–2 ms is less than the sound card's buffer.

Tests: `limiter` in piano-core (the ceiling holds, the gain comes back, below the ceiling nothing changes; with look-ahead the output is the input delayed, under the ceiling, and the gain falls along its ramp) and `tests/limiter.rs` in piano-control (a chord 20 dB hot clips and is counted without the limiter, stays under the ceiling with it, and the limiter switches live).

## Mastering: the compressor

`compressor.*` (`piano_core::dynamics`), off by default, on the Player page. It is not a part of the piano. A piano heard in a room, or recorded at one fixed gain, keeps its whole dynamics. Records and the system's sounds are louder because a compressor and a limiter squeeze them at mastering; this stage does the same, when asked.

It sits on the engines' sum, before the limiter, every channel alike: the largest sample's level in dB through a static curve (`threshold_db`, `ratio`, a 6 dB soft knee), the gain reduction smoothed in dB with `attack_ms` while it grows and `release_ms` while it falls (the "smooth branching" detector of Giannoulis, Massberg and Reiss, JAES 2012), then `makeup_db`. On, off and the make-up move over 20 ms; off, once that ramp has run out, the output is the input bit for bit. Its defaults, once on: −24 dBFS, 3:1, 10 ms / 200 ms, +8 dB.

Measured with `unsampled-piano-render --output-stage` (the Concert grand, its default microphones, the limiter at −1 dBFS with 2 ms of look-ahead), integrated loudness in LUFS and the largest reductions (compressor / limiter, dB). The meter reads within 0.1 LU of ffmpeg's `ebur128` on the same files.

| piece | off | defaults (−24 dBFS, 3:1, 10 / 200 ms, +8 dB) | loud (−30 dBFS, 4:1, 10 / 80 ms, +16 dB) |
|---|---|---|---|
| Grieg, Butterfly | −26.2 | −20.0 (5.0 / 0) | −14.7 (9.8 / 0) |
| Mozart K. 331/2 | −26.2 | −20.3 (7.2 / 0) | −15.0 (12.0 / 1.2) |
| Chopin op. 28/19 | −23.8 | −18.5 (9.6 / 0) | −13.8 (14.8 / 5.5) |
| Schumann op. 143/3 | −22.0 | −19.2 (10.2 / 0.5) | −14.6 (15.5 / 6.0) |
| Liszt, étude 6 | −19.0 (0 / 1.6) | −17.6 (11.8 / 3.3) | −13.6 (17.1 / 10.9) |
| Chopin op. 10/1 | −17.6 | −15.7 (10.2 / 0) | −11.8 (15.4 / 6.7) |

The defaults bring the pieces 2–6 dB up and halve the spread between soft and loud (from 8.6 to 4.6 LU). Reaching the system's sounds (−14 LUFS) takes the loud setting: the limiter then takes up to 6–11 dB off the loudest attacks, smoothly thanks to the look-ahead, but the attacks lose their weight. Neither setting has been judged by ear yet.

Tests: `dynamics` in piano-core (the static curve, its knee; a steady tone settles on the curve; off is transparent, switching does not jump) and `tests/output_stage.rs` in piano-control (the compressor and the look-ahead through the slot, the loudness in the status and its reset).

## Limits

- The player's own `--gain-db` (`gain_db` in play.toml) applies after the meter and the limiter.
- Offline renders (`unsampled-piano-render`) write the engine's output without this stage: floating-point files, nothing clipped. With `--output-stage` they go through the compressor and the limiter as the preset sets them, and print the integrated loudness.
- The compressor and the limiter work on the slot's sum, after the engines; the engine's own equaliser comes before them.
