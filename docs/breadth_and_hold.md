# The bass's breadth and the treble's hold

Status as of 2026-12-23, Concert grand preset.

## Observation

At the keyboard the bass lacked breadth and the treble did not hold. All 88 keys were rendered at ff (velocity 100 on the playback scale) and compared with the three real grands recorded at a fixed gain (Plath, BiVib, Liang), the only ones that say how loud one register is against another. Levels are relative to each piano's own C4–B4; the figures are the model minus the median of the three, at the player's ears, close microphones in brackets.

- **The bass has its level, too low in the spectrum.** A0–B2 is within 1.3 dB in all, but its partials are +7.4 (+10.2) dB at 50–85 Hz and −5.5 (−3.0) at 90–210 Hz. Against Plath's bridge, at 160–250 Hz the model's bridge moves 5 to 7 dB too much and the board radiates 8 to 10 dB too little for that motion: two errors that partly cancel.
- **The treble is weak from the attack and fades too soon.** Fundamentals: C5–B5 −3.1 dB at the attack and −9.6 after 2.5 s, C6–G6 −7.5 and −6.9. `losses.b2_top`, raised to 3.9e-7 by the comparison tool's search, accounts for 3 to 5 dB of the loss at 2.5 s.

The comparison tool did not show it: it does not judge one register's level against another's. Its best score of these trials (716 measures off) goes to `b2_top` 2.0e-7 alone, refused twice at the keyboard as a buzz (docs/compare_search.md, "Third run").

## Changes

| Parameter | Before | Now | What it is |
|---|---|---|---|
| `soundboard.back_depth` | 0.6 m | 1.0 m | How far the underside's sound comes from. The board is 1.46 m wide, in a case open below: down and round the rim is of that order. **Estimated**, not measured |
| `soundboard.back_gain` | 0.6 | 0.9 | How little the rim and the keybed shield it. **Estimated** |
| `losses.b2_top` | 3.9e-7 s | 3.0e-7 s | The strings' own loss at high frequency, C4 to F#5. **Fitted** |
| `losses.b2_high`, `b2_high_from` | 1.0e-7 s from C7 | 1.5e-7 s from F#6 | The same at the top, in over the octave below. **Fitted** |
| `soundboard.bridge_yield` | off | on, 2e-3 s/kg from 3 kHz | The bridge gives way more at high frequency. **A fitted law** (docs/sustain.md, "The options"): it damps the strings and radiates nothing |
| `unison.b_spread` | 0 | 0.02 | The strings of a key differ a little in stiffness. **Estimated** from the wire's tolerance and the lengths |

`b2_top` and `bridge_yield` go together: the loss that keeps the upper partials from buzzing moves from the strings, where it also shortened the fundamentals, to the bridge.

## Result

First version, with `b2_top` 2.0e-7 and `b2_high` 1.0e-7 from C7 (what followed is in "At the keyboard").

| Model − real grands (dB) | before | now |
|---|---|---|
| Partials at 50–85 Hz, attack | +7.4 (+10.2) | +8.8 (+11.9) |
| Partials at 90–210 Hz, attack | −5.5 (−3.0) | −3.8 (−1.1) |
| Fundamentals of C3–G#3, attack | −3.8 (−3.7) | −1.1 (−1.6) |
| Fundamentals of C5–B5, attack | −3.1 (−3.7) | −4.6 (−1.8) |
| the same, 2–3 s | −9.6 (−9.1) | −8.5 (−4.9) |
| Fundamentals of C6–G6, attack | −7.5 (−8.3) | −6.1 (−8.3) |
| the same, 2–3 s | −6.9 (−7.2) | +1.1 (−2.3) |
| Partials at 2.5–4 kHz, 1–1.8 s | −35.1 (−31.8) | −24.8 (−22.1) |

Comparison tool (`--score`, band without bivib_grand, iowa, liang): 848 measures off to 833, mean gap 1.191 to 1.195.

**By ear.** Of four versions of one phrase (close microphones, one gain), the user preferred this one to the preset before, to the bass's change alone and to a version with `b2_top` 3.0e-7. The version heard had `loss_low_corner` at 130 Hz. That puts the board's first modes at about 9 % of loss at 81 Hz where 4.7 % was measured (docs/real_board.md), so it was not kept. At 80 Hz, as before, the table's figures are within 0.3 dB of the version heard in the treble and 0.8 dB nearer the real grands at 90–210 Hz, for 1 dB more at 50–85 Hz.

The upper partials ring 10 dB louder after a second than before, against 18 to 19 dB with `b2_top` alone. The buzz was always judged at the keyboard, and it came back there.

## At the keyboard

Played by the user on 2026-12-23: C5 and C#5 buzz, G#5 does not sound, some notes sound too much, G5 and E7 for instance.

**C5 and C#5: the string's loss.** Their partials 4 to 6 (2 to 3.3 kHz) stood 5 to 14 dB higher at 1.2–1.8 s than in the preset before: the yield, in x⁴ above 3 kHz, hardly acts there. `b2_top` 3.0e-7, falling to 1.5e-7 between F#5 and F#6, brings them back (over 2 kHz at 1.2–1.8 s, re the attack):

| dB | before | first version | now | real grands (median) |
|---|---|---|---|---|
| C5 | −52 | −47 | −53 | −43 |
| C#5 | −60 | −52 | −59 | −42 |
| Fundamentals of C5–B5 at 2–3 s, model − real, close microphones | −9.1 | −4.9 | −5.9 | |
| the same, C6–G6 | −7.2 | −2.3 | −2.3 | |

From G4 to A7 no key's upper partials ring louder than in the first version. C7–A7's fundamentals lose 3 to 7 dB more by 1–1.8 s, towards the real grands'. Comparison tool: 888 measures off, mean gap 1.224 (833 and 1.195 for the first version, 848 and 1.191 before), most of the rise in the partial lines at 2.5–7 kHz, which reward the buzz. Played by the user on 2026-12-23: no buzz any more. An older build was sounding on the same keyboard at the same time, so the level from key to key is still to be judged alone.

**G#5, G5, E7: the case field's phase.** Mended the same day in the engine (docs/case_phase.md); what follows is what led there. All three were there before these changes: at the attack G#5 stands 6 dB under G5, and E7 9 to 12 dB over its neighbours. `case_field` gives each mode a fixed phase at each microphone, drawn once (docs/real_board.md): nothing measured sets it. Whether the field adds to the direct sound or cancels it is then a matter of luck, key by key. Fundamentals at the default microphones, from `examples/key_levels`:

| dB | G5 | G#5 | A5 | D#7 | E7 | F7 | jump from key to key, C5–C6 (rms) |
|---|---|---|---|---|---|---|---|
| engine | −12.3 | −23.8 | −15.9 | −16.3 | −8.3 | −13.2 | 5.4 |
| direct and case fields added in power | −13.2 | −17.0 | −17.0 | −17.8 | −9.9 | −8.1 | 2.6 |

Real grands jump by 1.9 to 4.2 dB over C4–C7 (docs/steinway_d_gaps.md). Tried without success: G#5's bridge point moved by 5 mm, within the source's rounding (−34.8 dB for −33.6, before the listening gain); the whole treble bridge by 5 mm along the board, which fills G#5 and digs a hole at C#6; E7's hammer moved by 2 mm or softened by half (0.6 dB at ff).

## What remains

- **The attack of C5–G6** is still weak. The felt, the hammer's mass, the plate's thickness and the bridge's mass do not mend it. Above 1.2 kHz the model's bridge moves 6 to 15 dB less than Plath's, which points to a bridge too stiff there; not proven.
- **The excess at 50–85 Hz** is still there, a little larger.
- **C7–A7 hold too long**, less so with the last change.
- **The comparison tool** should judge the levels between registers and the fundamentals' hold up to 3 s, on the fixed-gain pianos. Until it does, its search pulls away from this.
