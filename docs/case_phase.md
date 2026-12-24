# The case field's phases, and the level from key to key

Status as of 2026-12-23. `soundboard.case_field_in_power`, off by default, on in the Concert grand preset.

## Observation

Played by the user on 2026-12-23: G#5 does not sound, some notes sound too much, G5 and E7 for instance; the list was not meant to be complete. Measured on the 88 keys at ff with the microphones in use at the keyboard (the default four), 13 keys stood more than 4 dB from their neighbours' trend (median of nine keys, A-weighted, first 0.2 s): C4, C#5, E5, G5, G#5, C6, E6, G#6, B6, C#7, D#7, A7, C8. With the close pair, C6 was 12 dB down.

## Cause

The case's reverberant field (`case_field`, docs/real_board.md) is computed in power: how much each board mode puts into the box. Its phase at a microphone is not known, on this piano or on a real one. It was drawn once per mode and microphone, so that the field adds to the direct sound in power on average over many draws. But a key hears one draw: on some keys the two fields cancelled, on others they summed. As the draw went by the mode's number, any change to the board dealt the levels out again; it is probably part of why correcting one key moved its neighbours (docs/steinway_d_gaps.md, "The treble's hole and the board's edge").

Other rules were tried on paper, over 88 keys, three partials and three microphone set-ups: eight draws, each mode in quadrature with its own direct sound, opposite signs in the two ears. None comes nearer the sum in power than the draw: they move the luck elsewhere.

## Change

The phases are set instead of drawn (`piano_core::board::case_in_power`). Each partial of each key (the first eight, 100 Hz to 6 kHz) gives one equation per ear: what is heard has the power of the direct sound plus the field's. The unknowns are the modes' phases at each microphone, starting from the draw. They are solved in turn by the least move (Kaczmarz's method): twelve passes over every partial, then five over each key's lowest alone. No mode's level changes, neither does the direct sound, nor any damping.

- **The drive is the engine's own** (`KeyDrive`): at the key for the modes below `exact_below`, at the centres of its regions for the others.
- **With an output per microphone** (`outputs_per_mic`), each microphone gets its own equation instead of the ears, and the pan does not count. A stereo mix made of those outputs is then not set. This holds where the outputs are really apart: the host gives its number of channels (`EngineConfig::channels`), and with too few of them (a stereo card, the plugin's stereo layout) the instrument, rebuilt ones included, is made for the stereo mix it plays. Switched while playing, each instrument keeps the outputs it was made for to the end of its notes (`EngineSlot::process_channels`). A microphone alone has only its own phases to turn, where an ear mixes several: the fundamentals come less close, 1.5 to 2.0 dB rms against 1.0 to 1.1 in stereo, on the test's board (4.8 to 5.6 with the draw).
- **With `forced_radiation`** (off in every preset), the direct sound of the equations includes its correction (`Forced::delta`), as heard: on the test's board, 0.9 dB rms in stereo and 1.8 per microphone, where the bank's field alone in the equations left 3.8 and 4.4. The correction is then computed a second time, at the partials' own frequencies (kept on disk like the first).
- **Four microphones at most.** With more, the board has no slot left for the case's field apart: neither `case_field_builds` nor this switch has any effect.

**What stays.** In the low middle there are more partials than modes to turn, so not every equation can hold. On this preset the fundamentals come within 1.2 dB rms of the target per ear with the close pair (4.8 with the draw), 1.6 with the default microphones (5.0) and 0.9 at the player's seat (3.4); partials 2 to 4 within 1.6 to 2.3 (3.8 to 4.8). C4 is the worst, 3 dB short with the close pair and 6 with the default microphones: it shares its modes with stronger neighbours. The weakest partials are therefore taken last in each pass; taken in the keys' order, C4 fell 8 dB short with the close pair, lower than with the draw.

**What it is not.** It is a choice among phases that nobody has measured, not a measurement. A fixed microphone in a real piano does hear such sums and cancellations: real grands jump by 3 to 4 dB from key to key too (below). What is kept here is the direct sound's own unevenness, which the board's geometry gives; what is removed is the part that came from a random number.

Off, every preset renders bit for bit as before. On, it costs about 0.2 s each time the instrument is built (measured on 8 threads, for 0.8 s of board modes) and nothing while playing. It is solved for the microphones in place, so moving them solves it again.

## Result

ff, A-weighted, first 0.2 s. "Off trend": keys more than 4 dB from the median of the nine keys around them.

| | jump from key to key, C4–C8 (rms) | departure from the trend (rms) | keys off trend |
|---|---|---|---|
| Plath, BiVib, Liang, Helgesson | 3.0 to 3.9 dB | 1.3 to 2.1 dB | 1 to 7 |
| default microphones, before | 4.3 | 2.4 | 13 |
| **after** | 2.9 | 1.8 | 2 (A7, C8) |
| close pair, before | 4.7 | 2.6 | 8 |
| **after** | 2.4 | 1.7 | 3 (A7, B7, C8) |
| player's seat, before | 4.9 | 3.1 | 17 |
| after | 4.4 | 3.0 | 17 |

At velocities 56 and 120: 2 and 2 keys off trend at the default microphones (13 and 13 before), 2 and 3 with the close pair (10 and 9), 16 and 17 at the player's seat (15 and 19).

Comparison tool on the preset: 888 measures off to 858, mean gap 1.224 to 1.202.

## What remains

- **The player's seat** is hardly helped: outside the case the field is weak, and the direct sound's own dips stand (E5 −10 dB, C8 −11).
- **C8, and B7 with the close pair**, are 5 to 11 dB under their neighbours: the board's edge (docs/steinway_d_gaps.md, "B7 and C8"), not the phases.
- **G#7** holds 10 dB more than its neighbours after 0.2 s at the default microphones, 9 before.
- **C4's fundamental** is 8 dB (close pair) to 11 dB (default microphones) under its neighbours', 11 and 10 before; its level as a whole is within 4 dB of theirs.
- **C#5's upper partials** (over 2 kHz, at 1.2–1.8 s, re its attack) are 5 dB louder than with the drawn phases, at the default microphones. Played by the user on 2026-12-23: no buzz any more. An older build was sounding on the same keyboard at the same time, so the level from key to key is still to be judged alone (docs/breadth_and_hold.md). The phases have been set a little differently since (the order of the partials): C#5's upper partials are the same within 1 dB, C5's 2 to 3 dB louder than in the version played.

Tests: `the_case_field_adds_in_power`, `the_pan_leaves_separate_outputs_alone`, `the_instrument_is_built_for_the_hosts_outputs` (piano-core).
