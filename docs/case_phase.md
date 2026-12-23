# The case field's phases, and the level from key to key

Status as of 2026-12-23. `soundboard.case_field_in_power`, off by default, on in the Concert grand preset.

## Observation

Played by the user on 2026-12-23: G#5 does not sound, some notes sound too much, G5 and E7 for instance; the list was not meant to be complete. Measured on the 88 keys at ff with the microphones in use at the keyboard (the default four), 13 keys stood more than 4 dB from their neighbours' trend (median of nine keys, A-weighted, first 0.2 s): C4, C#5, E5, G5, G#5, C6, E6, G#6, B6, C#7, D#7, A7, C8. With the close pair, C6 was 12 dB down.

## Cause

The case's reverberant field (`case_field`, docs/real_board.md) is computed in power: how much each board mode puts into the box. Its phase at a microphone is not known, on this piano or on a real one. It was drawn once per mode and microphone, so that the field adds to the direct sound in power on average over many draws. But a key hears one draw: on some keys the two fields cancelled, on others they summed. As the draw went by the mode's number, any change to the board dealt the levels out again; it is probably part of why correcting one key moved its neighbours (docs/steinway_d_gaps.md, "The treble's hole and the board's edge").

Other rules were tried on paper, over 88 keys, three partials and three microphone set-ups: eight draws, each mode in quadrature with its own direct sound, opposite signs in the two ears. None comes nearer the sum in power than the draw: they move the luck elsewhere.

## Change

The phases are set instead of drawn (`piano_core::board::case_in_power`). Each partial of each key (the first eight, 100 Hz to 6 kHz) gives one equation per ear: what is heard has the power of the direct sound plus the field's. The unknowns are the modes' phases at each microphone, starting from the draw. They are solved in turn by the least move (Kaczmarz's method), twelve passes, the fundamentals last. No mode's level changes, neither does the direct sound, nor any damping.

**What it is not.** It is a choice among phases that nobody has measured, not a measurement. A fixed microphone in a real piano does hear such sums and cancellations: real grands jump by 3 to 4 dB from key to key too (below). What is kept here is the direct sound's own unevenness, which the board's geometry gives; what is removed is the part that came from a random number.

Off, every preset renders bit for bit as before. On, it costs about 0.2 s each time the instrument is built (0.17 s measured on 8 threads, for 0.8 s of board modes) and nothing while playing. It is solved for the microphones in place, so moving them solves it again.

## Result

ff, A-weighted, first 0.2 s. "Off trend": keys more than 4 dB from the median of the nine keys around them.

| | jump from key to key, C4–C8 (rms) | departure from the trend (rms) | keys off trend |
|---|---|---|---|
| Plath, BiVib, Liang, Helgesson | 3.0 to 3.9 dB | 1.3 to 2.1 dB | 1 to 7 |
| default microphones, before | 4.3 | 2.4 | 13 |
| **after** | 2.8 | 1.8 | 1 (C8) |
| close pair, before | 4.7 | 2.6 | 8 |
| **after** | 2.6 | 1.8 | 3 (A#4, B7, C8) |
| player's seat, before | 4.9 | 3.1 | 17 |
| after | 4.5 | 3.0 | 18 |

At velocities 56 and 120: 3 and 1 keys off trend at the default microphones (13 and 13 before), 2 and 3 with the close pair (10 and 9), 17 and 18 at the player's seat (15 and 19).

Comparison tool on the preset: 888 measures off to 865, mean gap 1.224 to 1.210.

## What remains

- **The player's seat** is hardly helped: outside the case the field is weak, and the direct sound's own dips stand (E5 −9 dB, C8 −11).
- **C8, and B7 with the close pair**, are 6 to 11 dB under their neighbours with every set-up: the board's edge (docs/steinway_d_gaps.md, "B7 and C8"), not the phases.
- **G#7** holds 9 dB more than its neighbours after 0.2 s, before and after.
- **C#5's upper partials** (over 2 kHz, at 1.2–1.8 s, re its attack) are 5 dB louder than with the drawn phases, at the default microphones. Played by the user on 2026-12-23: no buzz any more. An older build was sounding on the same keyboard at the same time, so the level from key to key is still to be judged alone (docs/breadth_and_hold.md).

Test: `the_case_field_adds_in_power` (piano-core).
