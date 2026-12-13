# Output stage: level, meters, limiter, compressor

Status as of 2026-12-11.

## Why

A piano's attack is peaky: the treble's above all reaches full scale long before the music sounds loud. With close microphones and `output_gain_db` +3 dB, a single C6 or F#6 at velocity 110 peaked at +2 to +3 dBFS (+6.7 at 127), and dense fortissimo treble chords at +12 to +14 dBFS. The player and the plugin send floating-point samples as they are, so these overs clip further down the chain (a host's bus, a sound card, a Bluetooth encoder): a harsh crack on the loudest notes.

## The output level

The engine's level was raised by 9 dB (`OUTPUT_LEVEL_DB` in the engine; `output_gain_db` 0 means this level). Before, with the close microphones, performances sat at −30 to −37 LUFS and peaked at −8 to −19 dBFS, far under the system's other sounds. Unprocessed recordings of real grands (SMD, the same pieces) sit at −20 to −23 LUFS and peak near −2 dBFS. The ratio of peak to loudness was already the same for both (about 20 dB): the attacks were not too peaky, the whole was too low. Commercial piano records are louder still (−14 to −18 LUFS), after a limiter.

At the new level the limiter, on by default, catches the loudest treble chords. Over a Chopin nocturne it works on 0.01 % of the time, at most 1.4 dB.

### 2026-12-10: 3 dB more, and why not 9

The microphone set-ups of 2026-11-17 were levelled to the concert set-up's loudness, which took the close set-up down 7.4 dB and the mixed one (the default) 9.8 dB. The output had fallen to −21 to −29 LUFS again. `OUTPUT_LEVEL_DB` is now 12 dB.

The reference is a real piano recorded at one fixed gain: MAPS ENSTDkCl (a Disklavier upright, close microphones), whose pieces sit at −19 to −27 LUFS with the loudest peak at −2.8 dBFS. `tools/output_level.py` renders the same MIDI and simulates the limiter. The table below was measured with the sound the player had then (`last.toml`: the Concert grand in the middle of a strike-point pass), the mixed set-up and `output_gain_db` 0:

| piece | real LUFS / peak | 9 dB | 12 dB (now) | 16.4 dB (the October level) |
|---|---|---|---|---|
| Grieg, Butterfly | −25.9 / −11.4 | −29.4 | −26.4, limiter idle | −22.0, idle |
| Mozart K. 331/2 | −27.0 / −7.9 | −29.2 | −26.2, idle | −21.8, idle |
| Chopin op. 28/19 | −24.2 / −4.1 | −27.0 | −24.0, idle | −19.6, 0.8 % of the time, ≤ 2.9 dB |
| Schumann op. 143/3 | −22.2 / −2.9 | −25.2 | −22.2, idle | −17.8, 4.3 %, ≤ 4.3 dB |
| Liszt, étude 6 | −21.1 / −2.8 | −22.2 | −19.2, 0.3 %, ≤ 1.0 dB | −14.8, 7.4 %, ≤ 5.4 dB |
| Chopin op. 10/1 | −19.1 / −5.8 | −20.9 | −17.9, idle | −13.5, 9.2 %, ≤ 3.2 dB |

At 12 dB that sound is within −0.5 to +1.9 dB of the recordings and the loudest playing reaches the ceiling. The shipped Concert grand, as the guard below measures it, is within −0.3 to +2.1 dB (+0.8 on average), the limiter working only on Liszt's étude, 0.46 % of the time and at most 1.6 dB. Restoring the full October level would put soft pieces near −20 LUFS, but the loud ones would spend several percent of their time several dB into the limiter. Without a look-ahead the limiter changes the gain from one sample to the next, and a few dB of it on an attack sound like a crack. This is the saturation heard when `output_gain_db` was raised.

The distance to the system's other sounds that remains is the instrument's dynamics. Mastered music and system sounds sit at −14 LUFS or above because they are compressed and limited. A piano recorded at a fixed gain is 20 dB from its peaks to its loudness, and a soft piece lies 8 dB under a loud one, as on a real piano.

### The guard

`tools/output_level.py <MAPS ENSTDkCl/MUS> --check` builds the renderer with Cargo (so it measures the code as it is), renders the six pieces with the shipped preset (Concert grand, its default microphones) and fails when a render has samples that are not finite, when the model strays from the recordings by more than 1.5 dB on average, or when the limiter would work on a piece more than 1 % of the time or by more than 2 dB. It measures the loudness itself, as the player's meter does (every channel weighted 1: ffmpeg would read one output per microphone as a surround layout), within 0.06 LU of ffmpeg on the stereo recordings. The renders go to a scratch folder under `out/`, removed even when a render fails; at most 16 threads in all: Cargo builds on 16, and each renderer's voices and instrument build stay within its share (`PIANO_BUILD_THREADS`, read by `piano_core::par`; MIDI files are parsed without rayon's pool). Run it after a change that may move the level: gains, microphone set-ups, the board's radiation. The level fell unseen once already, when the set-ups were levelled to one another.

## The indicators

The last stage of the audio path (`EngineSlot`, after the engines finishing their notes are added) counts the samples above full scale and keeps the output's peak. The controller's status carries them (`Status::clipped`, `peak`, since the last status), with the limiter's and the compressor's largest gain reductions (`limiting_db`, `compression_db`; the compressor's as heard, through its on/off mix, make-up apart) and the loudness (`short_term_lufs`, `integrated_lufs`).

- In the interface, the status bar shows the loudness on its first row; below it, on a row of their own, a red **CLIP** for three seconds after samples went over (their count and the peak on hover), **Compressor −x dB** and **Limiter −x dB** while they work, and the warnings. That row is always there, one line high even when empty, so the panels above never move when an indicator comes or goes: a key held in the 3D view stays under the pointer instead of being released and struck again. An error too long for the width left is cut; hovering over it shows it whole.
- The player without a window adds them to its load report. A status read takes the counters and peaks since the last one, for the one reader that shows them (the status bar, the report); queries that only look (a rebuild under way, a build's time, the MCP server's `status`) use `status_peek`, which leaves them.

### The loudness meter

`piano_core::loudness`, after ITU-R BS.1770-4 / EBU R128, on the output as it leaves (after the limiter): the K-weighting on each channel, the channels' mean squares summed with a weight of 1, 100 ms steps. The status bar shows the **short-term** loudness (the last 3 s); its tooltip gives the **integrated** loudness since the start (400 ms blocks every 100 ms, gated at −70 LUFS, then 10 LU under the loudness of the blocks above), and a click starts it again (in the plugin's editor too). To set a level by ear and number: click, play a whole piece, read the integrated loudness. The integrated loudness has its own filters and 100 ms steps: a click starts them from rest at that sample, so nothing heard before it counts (not even the filters' ringing) and an attack just after it counts whole; the short-term loudness keeps its history.

The gating keeps the blocks in a histogram of 0.01 LU bins, a block counting when its bin's centre passes the gate: only blocks within 0.005 LU of the relative gate can fall on the wrong side of it. No allocation on the audio thread; the filters run under the denormal guard. With one output per microphone every output counts with a weight of 1, and an output that comes back starts its filters from rest.

Tests: `loudness` in piano-core (the K-weighting's published coefficients at 48 kHz; a 1 kHz sine at −20 dBFS on both channels reads −20 LUFS at 44.1, 48 and 96 kHz; quiet passages are gated out; blocks just above the gate count; a reset forgets what came before, the filters' ringing included, and measures an attack just after it as a fresh meter does).

## The limiter

`limiter` (on by default) and `limiter_ceiling_db` (−1 dBFS by default, at most 0) are live parameters, on the interface's Player page (a switch and a slider).

It works on the sum of the engines, every channel alike (the stereo image stays). Without look-ahead (`limiter_lookahead_ms` 0, the default) it has no latency: the gain falls at once to what a sample above the ceiling needs, so nothing leaves above the ceiling, and comes back with a 100 ms time constant. A fall of a few dB from one sample to the next is a step in the waveform, heard as a crack.

With `limiter_lookahead_ms` (up to 5 ms) the output is delayed by L samples and the gain falls along a ramp before the peak: the smallest gain the next L + 1 samples need (a sliding minimum), averaged over L + 1 samples (a box filter). Each value averaged comes from a window that holds the peak, so the ramp reaches the peak's need at the peak. The ceiling is kept per sample with the levels: each sample's need is its level under the ceiling asked at its own frame. The window sees a ceiling change coming as it sees a peak coming: a ceiling lowered at frame f brings the gain down along the ramp over the L frames before f, as a look-ahead limiter whose threshold is automated does, and nothing earlier changes. While on, every sample that leaves is also held to its own need under its frame's ceiling: the ceiling holds whatever rounding does. Switched on with a look-ahead, the new delay replays samples that came in while off: they are held to the ceiling asked now, the crossfade included (with a fixed delay the switch reaches the output with its own frame, so none of them leaves while on). At 2 ms the gain moves by at most 1/97 of its fall per sample.

The delay lines and the levels' history run all the time, the limiter off included. A change of the look-ahead, or the limiter switched on or off (a look-ahead of 0, no ceiling), rebuilds the window from that history and crossfades from the old delay to the new one over 5 ms: automation sweeping the look-ahead never mutes the sound. A change that comes during a crossfade waits for it to end and then goes to the latest value asked, so the output never jumps from one tap to another. Switched off, the gain goes back to exactly 1 along a 5 ms ramp, after which the samples pass as they are. An output that comes back (one per microphone again) starts from silence. The plugin reports the delay to its host when it is activated: the look-ahead the settings ask for then, so a DAW keeps the track aligned. It does not report a change while playing: a CLAP host would restart the plugin for it, and a restart builds a fresh instrument, dropping held notes, pedals and ringing strings (keeping the instrument across that restart proved unreliable: the plugin cannot tell it from another reactivation). A look-ahead changed while playing takes effect at once; the host's compensation, off by at most 5 ms meanwhile, follows at the next activation. An offline render (an export) holds the delay at the longest look-ahead, 5 ms, and reports that: the look-ahead then sets only the limiter's window, which runs on the levels the difference behind, so automation of the look-ahead or of the switch during the export never moves the audio against the host's compensation. The switch and the look-ahead then travel with the delayed sound (the ceiling does already, per sample): a change asked at a frame applies when that frame leaves the delay line, so in the compensated export it lands at its own frame and spares what came before; the queue holds one change per sample of the delay, so even automation at every sample never applies early. This holds in CLAP only: nice-plug 0.4.2's VST3 wrapper gives the activation the process mode it is leaving, not the one it enters, so in VST3 the plugin reports the settings' delay in every mode (an export stays aligned unless the limiter's look-ahead or switch is automated during it).

A host that resets the processing without reactivating the plugin (playback restarted) empties the output stage (`Plugin::reset` → `EngineSlot::reset_output_stage`) and starts it as made afresh with the settings in force: the limiter's delay lines, pending changes and window, the compressor's detector, mix and make-up, no ramp under way carried over. The delay stays as it was, so the host's compensation still holds; the delay's length of output after the reset is silent, never sound buffered before it.

Changes of the limiter's and the compressor's settings apply at their event's frame: the slot runs the output stage span by span between them, from the settings in force at the block's start (those a rebuilt instrument brings, in the block it comes in). In the plugin, the host's automation of these, as of every live parameter, applies at the start of the host's block.

Tests: `limiter` in piano-core (the ceiling holds, the gain comes back, below the ceiling nothing changes; with look-ahead the output is the input delayed, under the ceiling, the gain falls along its ramp; switched on during a loud passage with a look-ahead, nothing leaves above the ceiling; a lowered ceiling holds from its frame, the delayed samples meeting it along the ramp; a ceiling change is seen coming like a peak, nothing before f − L changing; a look-ahead swept every callback never mutes; one creeping by a sample every 64 frames crossfades smoothly; switched off, the gain comes back to exactly 1; at 5 ms the sliding window matches a direct computation; an output that comes back starts from silence), `tests/limiter.rs` in piano-control (a chord 20 dB hot clips and is counted without the limiter, stays under the ceiling with it, and the limiter switches live), `tests/output_stage.rs` (a change applies at its frame, the block a rebuilt instrument comes in included; a peek leaves the counters; a reset empties the output stage and keeps its delay, held or not; in piano-core, a limiter and a compressor reset with changes pending or mid-ramp then match fresh ones sample for sample) and the plugin's `tests/clap_host.rs` (a chord held while the look-ahead changes rings on; after a reactivation the first block is silent) and its unit test (the latency reported at activation follows the settings, changed while inactive included; offline, 5 ms whatever the setting). In piano-core, `limiter` also checks that a fixed delay holds while the look-ahead is swept and the limiter switched, with the ramp still before the peak; that under it the settings land at their frames (the compensated output equals the undelayed one sample for sample) and a look-ahead change spares what came before; that dense automation (a look-ahead change at every sample, a ceiling step every two) waits for its frames; and that a shorter fixed delay clamps the look-ahead.

## Mastering: the compressor

`compressor.*` (`piano_core::dynamics`), off by default, on the Player page. It is not a part of the piano. A piano heard in a room, or recorded at one fixed gain, keeps its whole dynamics. Records and the system's sounds are louder because a compressor and a limiter squeeze them at mastering; this stage does the same, when asked.

It sits on the engines' sum, before the limiter, every channel alike: the largest sample's level in dB through a static curve (`threshold_db`, `ratio`, a 6 dB soft knee), the gain reduction smoothed in dB with `attack_ms` while it grows and `release_ms` while it falls (the "smooth branching" detector of Giannoulis, Massberg and Reiss, JAES 2012), then `makeup_db`. On, off and the make-up move over 20 ms; while it fades out it keeps the settings it had when on, so the gain only moves between the compressed one and unity, never above both. Off, once that ramp has run out, the output is the input bit for bit, and from that very sample the detector and the make-up are back to rest: switched on again later, it starts from the same state whatever the block sizes. A preset that has it on starts with it on, at its make-up gain (the first note is treated like the next ones). Its defaults, once on: −24 dBFS, 3:1, 10 ms / 200 ms, +8 dB. Values that are not finite in a preset are an error naming them (`compressor.*`, `limiter_lookahead_ms`), as the equaliser's are. A value that is not finite typed in the interface (the player's or the plugin's) or sent by MCP is refused, before it reaches a plugin host too (which would clamp it to an end of the range and record it), the setting kept as it was, whatever the parameter, and a MIDI controller range that is not finite is refused when edited, dropped when read and never routed: no preset saved from the player can hold one.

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

Tests: `dynamics` in piano-core (the static curve, its knee; a steady tone settles on the curve; off is transparent, switching does not jump; switching off a heavy setting does not overshoot; switched off then on again, the audio does not depend on the block size; the reduction reported goes through the mix, either way it is switched; a preset that has it on starts on), `tests/output_stage.rs` in piano-control (the compressor and the look-ahead through the slot, the loudness in the status and its reset) and the plugin's restore test (an old project reads the compressor off and no look-ahead).

## Limits

- The player's own `--gain-db` (`gain_db` in play.toml) applies after the meter and the limiter.
- Offline renders (`unsampled-piano-render`) write the engine's output without this stage: floating-point files, nothing clipped. With `--output-stage` they go through the compressor and the limiter as the preset sets them, and print the integrated loudness of the frames the file keeps.
- The compressor and the limiter work on the slot's sum, after the engines; the engine's own equaliser comes before them.
