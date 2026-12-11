# The technician's hand, key by key

Status as of 2026-12-10: in the engine and in presets. The Concert grand's `strike` table is set from C6 to C8 by the strike point's pass (`even`, heard and kept); `voicing`, `unison` and `blow` are all at 0.

## Why

The model's laws run smoothly along the keyboard, and what varies from key to key is drawn once (strike point spread, the unison's pattern). A real piano is not even as built either: its board favours some notes and starves others (docs/evenness.md, docs/steinway_d_gaps.md). A technician evens it out by ear, key by key, with four gestures. These are now four tables.

## The tables

`[technician]` in a preset. Each value is a deviation from the law of the whole keyboard at that key, 0 being the law, so that a value keeps its meaning when the law itself is moved (another hardness, another velocity curve, the musician's controls) and reads as what the technician did to that key. `voicing`, `unison` and `blow` are relative, +0.1 ten per cent more. `strike` is in millimetres, since a hammer is moved on its shank by millimetres: a share of the length would be ±4 mm at C4 for ±0.05 and ±0.3 mm at C8 for ±0.15, the reverse of what a technician does (relative until 2026-12-10; no preset had set it).

| table | on a real piano | in the model | a technician's range |
|---|---|---|---|
| `voicing` | needling a hammer softer, filing or hardening it | felt stiffness Q0 × (1 + v) | −0.5 to +1 |
| `unison` | how close the key's strings are tuned | the unison's width × (1 + v), never under the law's least spread | −1 to +2 |
| `strike` | the hammer's place on its shank, the strike line | the law's strike point + v mm, the felt clear of the agraffe on each of the key's strings; the damper and the strings stay where they are | ±2 mm |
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
| `strike` +2.6 mm (+0.1 of the former relative table) | −0.1 | −0.1 | 0.0 | +0.9 | +0.9 |
| `blow` +0.15 | +1.5 | +1.6 | +1.5 | +2.2 | +2.7 |
| `blow` −0.15 | −1.9 | −1.9 | −1.9 | −2.6 | −3.5 |

(The blow's rows are at ±0.15, three times its range, to show the shape of its effect: within ±0.05 it moves the level by about half a decibel.)

So, as on a real piano: voicing sets the note's brightness and hardly its fundamental; the unison sets how the note holds; the blow sets its level, by half a decibel at most within what a regulated action allows. None of them lifts a fundamental by 5 dB: a note the board starves can be made to stand level with its neighbours by ear, not made equal to them on a spectrum.

`voicing`, `unison` and `strike` shape the instrument as it is built; `blow` is read when the key is struck.

**The blow's range** is an estimate, not a measurement. No published study gives how much a hammer's speed differs from key to key at the same touch, and those that compared keys of one grand found no difference in the action's behaviour (Goebl, Bresin & Galembo 2005, after Askenfelt & Jansson). A technician regulates an action to be even and evens the tone by voicing, not by the blow. From the tolerances of a regulation (blow distance 47 ± 0.5 mm and key dip 10 ± 0.1 mm, about ±1 % each), the let-off (2 to 3 mm: a millimetre more costs a hammer at 0.5 m/s about 4 % of its speed in its free flight against gravity, nothing at ff) and the friction (a few grams out of some 50 g of down weight, felt at pp only), a regulated action is even within a few per cent: ±0.05. The range was ±0.15 until 2026-11-29, and the retouch then used the blow at +0.135 as a lever on brightness (F4).

## The strike point

**On a real grand.** The strike line is set for the whole action: the technician slides the action in or out against its stops while playing the top notes and keeps the place where they sound fullest. Key by key, hammers are placed on their shanks when they are hung, by ear in the last octaves, to about a millimetre; once glued, a hammer is moved only by taking it off and gluing it again, to save a dead note in the treble. In the middle and the bass nobody voices a key by its strike point: there it is how the hammer was hung, which a real concert grand shows as 0.5–2 mm about its line from A0 to C#3 (`strike_ratio_spread`). ±2 mm is an estimate from that practice, not a measured spread.

**What it does in the model** (2026-12-10, Concert grand, the excitation of each partial by the hammer's force at the strike point, string side, not at the microphones). The fundamental moves by 0.3 dB at most for ±1 mm. In the middle the strike point is a comb: its node at 1/8 of the string falls on the 8th partial, and ±4 mm at C4 moves partials 8–9 by +7 and −6 dB, partials 2–4 by under 1 dB. From A5 up it changes the contact itself: the wave returns from the agraffe while the felt is on the string and strikes it again (two to four contacts at A5–C6), and ±1 mm at C6 moves the second partial by ±6 dB at velocity 64 and by under 1 dB at 110. The answer is not monotonic (at A5, ff, both directions raise the second partial by 6 to 9 dB) and changes sign from one velocity to the next. That is the place a technician looks for by ear in the treble.

**Why it has its own pass.** The retouch saw little of it. In the middle the comb lies around partial 8 (2.1–2.4 kHz at C4), outside the measures it fits (partials 2–4, the bands from 2.5 kHz): it saw a small change of brightness, the same as `voicing`'s, and the two could stand in for each other. In the treble it saw the second partial, but its one finite step per key assumes an answer that is linear and the same at every velocity, which the strike point's is not. And a technician places the hammers before voicing them. So `--strike` (docs/compare_tool.md, "Placing the hammers") runs first and the retouch no longer touches `strike`.

**What the pass can read** (2026-12-10, Concert grand). The comb, read on the model's own renders against the strike points it has, finds its key departures within 0.57 mm rms in C3–B3 (the model's spread there 0.96): the one octave that passes this check. Whether it is used against a reference is decided again on the layers and keys that reference gives (docs/compare_tool.md): on the keys Splendid and the commercial D give in C3–B3, the departures the fit would use err by 0.64 and 0.72 mm rms, and the comb sets no key for either. C2–B2 misses the threshold by little (0.64 against 1.24), A0–B1 reads nothing beyond the spread (1.35 against 1.34), and from C4 the reading fails (1.8 to 2.9 mm, the spread 0.2–0.4): too few notches under 12 kHz against the board's own ripple. On the real pianos, C2–B3 read apart on each layer agree within 0.4–0.9 mm, and their keys depart from their trend by 1.0–1.7 mm rms, the scale RT-425 gives the D's bass. Against the model's law their lines lie 0.5 to 2.5 mm nearer the agraffe per octave (not consistently from one set to the next): nothing yet that asks the law to move.

In the treble the pass lowers the cost of the balance of partials 2 and 3 by a third to a half (Splendid 607 → 349, the commercial D 484 → 320, `even` 476 → 245; the matches as of the review's last round, the trends taken on the keys both sides read). The places found for the two references agree only weakly (correlation 0.36 over C6–C8). From C6 to B6 about half the keys end at ±2 mm (6 of 12 for Splendid, 5 for the commercial D): there the model's unevenness is more than a hammer's place can mend, and what is left belongs to another cause (the board's modes at each bridge point, docs/compare_search.md), which the strike point must not be pushed to hide.

**Heard** on 2026-12-10, four presets side by side at the keyboard: the law, `even`, and the places matched to the commercial D and to Splendid. `even` was preferred and is in the Concert grand's preset: 21 keys from C6 to C8, between −2 and +2 mm (C#6–D#6 at +2, F#6–G6 at −2, the last octave within ±1 mm). Matching a recorded piano copies its quirks too; evening the model's own treble is what a technician does.

## Fitting them

`unsampled-piano-compare --strike <reference>` places the hammers first (the `strike` table, docs/compare_tool.md, "Placing the hammers"). `unsampled-piano-compare --retouch <reference>` then searches the other three tables so that the model is uneven along the keyboard where a recorded piano is, or flattens the model's own unevenness (`--retouch-target even`). It writes the `[technician]` section and the preset with it (docs/compare_tool.md, "Retouching key by key"). Its values are fitted on measures and must be judged by ear. Each key's loudness at the player (ISO 532-1, pp, mf and ff) is held to the model's own trend, whatever the reference: most recordings are normalised and give no level to aim at, and without it the blow, which sets the level, was used to buy brightness and made the keyboard less even.
