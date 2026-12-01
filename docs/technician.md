# The technician's hand, key by key

Status as of 2026-11-29: in the engine and in presets; values all at 0 (no key is touched yet).

## Why

The model's laws run smoothly along the keyboard, and what varies from key to key is drawn once (strike point spread, the unison's pattern). A real piano is not even as built either: its board favours some notes and starves others (docs/evenness.md, docs/steinway_d_gaps.md). A technician evens it out by ear, key by key, with four gestures. These are now four tables.

## The tables

`[technician]` in a preset. Each value is a deviation from the law of the whole keyboard at that key: 0 is the law, +0.1 ten per cent more. Relative, so that a value keeps its meaning when the law itself is moved (another hardness, another velocity curve, the musician's controls) and reads as what the technician did to that key.

| table | on a real piano | in the model | a technician's range |
|---|---|---|---|
| `voicing` | needling a hammer softer, filing or hardening it | felt stiffness Q0 × (1 + v) | −0.5 to +1 |
| `unison` | how close the key's strings are tuned | the unison's width × (1 + v), never under the law's least spread | −1 to +2 |
| `strike` | the hammer's place on its shank, the strike line | strike point's share of the length × (1 + v) | ±0.05, ±0.15 in the top octave |
| `blow` | let-off, blow distance, the key's friction | hammer speed × (1 + v) | ±0.05 |

In the file, only the keys that are set, as pairs of MIDI note and value:

```toml
[technician]
voicing = [[81, 0.2], [83, 0.15]]
blow = [[84, 0.05]]
```

A table left out, or empty, leaves every key on its law: presets from before render bit for bit as they did.

## What each does

On A5 of the Concert grand, velocity 85 (dB re the key untouched):

| | attack | 0.5–1.5 s | partial 1 | partial 2 | partial 3 |
|---|---|---|---|---|---|
| `voicing` +0.5 | +0.2 | +0.2 | +0.3 | +1.5 | +1.2 |
| `voicing` −0.4 | −0.3 | −0.2 | −0.4 | −2.5 | −1.7 |
| `unison` −1 | 0.0 | +4.7 | +1.2 | −3.1 | −2.3 |
| `unison` +1 | −0.1 | +2.8 | −3.0 | +0.3 | +1.0 |
| `strike` +0.1 | −0.1 | −0.1 | 0.0 | +0.9 | +0.9 |
| `blow` +0.15 | +1.5 | +1.6 | +1.5 | +2.2 | +2.7 |
| `blow` −0.15 | −1.9 | −1.9 | −1.9 | −2.6 | −3.5 |

(The blow's rows are at ±0.15, three times its range, to show the shape of its effect: within ±0.05 it moves the level by about half a decibel.)

So, as on a real piano: voicing sets the note's brightness and hardly its fundamental; the unison sets how the note holds; the blow sets its level, by half a decibel at most within what a regulated action allows. None of them lifts a fundamental by 5 dB: a note the board starves can be made to stand level with its neighbours by ear, not made equal to them on a spectrum.

`voicing`, `unison` and `strike` shape the instrument as it is built; `blow` is read when the key is struck.

**The blow's range** is an estimate, not a measurement. No published study gives how much a hammer's speed differs from key to key at the same touch, and those that compared keys of one grand found no difference in the action's behaviour (Goebl, Bresin & Galembo 2005, after Askenfelt & Jansson). A technician regulates an action to be even and evens the tone by voicing, not by the blow. From the tolerances of a regulation (blow distance 47 ± 0.5 mm and key dip 10 ± 0.1 mm, about ±1 % each), the let-off (2 to 3 mm: a millimetre more costs a hammer at 0.5 m/s about 4 % of its speed in its free flight against gravity, nothing at ff) and the friction (a few grams out of some 50 g of down weight, felt at pp only), a regulated action is even within a few per cent: ±0.05. The range was ±0.15 until 2026-11-29, and the retouch then used the blow at +0.135 as a lever on brightness (F4).

## Fitting them

`unsampled-piano-compare --retouch <reference>` searches the four tables so that the model is uneven along the keyboard where a recorded piano is, or flattens the model's own unevenness (`--retouch-target even`). It writes the `[technician]` section and the preset with it (docs/compare_tool.md, "Retouching key by key"). Its values are fitted on measures and must be judged by ear. As the recordings are normalised, each key's loudness at the player (ISO 532-1, pp, mf and ff) is held to the model's own trend: without it the blow, which sets the level, was used to buy brightness and made the keyboard less even.
