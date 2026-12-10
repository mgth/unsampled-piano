# The technician's hand, key by key

Status as of 2026-11-29: in the engine and in presets; values all at 0 (no key is touched yet).

## Why

The model's laws run smoothly along the keyboard, and what varies from key to key is drawn once (strike point spread, the unison's pattern). A real piano is not even as built either: its board favours some notes and starves others (docs/evenness.md, docs/steinway_d_gaps.md). A technician evens it out by ear, key by key, with four gestures. These are now four tables.

## The tables

`[technician]` in a preset. Each value is a deviation from the law of the whole keyboard at that key, 0 being the law, so that a value keeps its meaning when the law itself is moved (another hardness, another velocity curve, the musician's controls) and reads as what the technician did to that key. `voicing`, `unison` and `blow` are relative, +0.1 ten per cent more. `strike` is in millimetres, since a hammer is moved on its shank by millimetres: a share of the length would be ±4 mm at C4 for ±0.05 and ±0.3 mm at C8 for ±0.15, the reverse of what a technician does (relative until 2026-12-10; no preset had set it).

| table | on a real piano | in the model | a technician's range |
|---|---|---|---|
| `voicing` | needling a hammer softer, filing or hardening it | felt stiffness Q0 × (1 + v) | −0.5 to +1 |
| `unison` | how close the key's strings are tuned | the unison's width × (1 + v), never under the law's least spread | −1 to +2 |
| `strike` | the hammer's place on its shank, the strike line | the law's strike point + v mm, never nearer the agraffe than half the felt's contact | ±2 mm |
| `blow` | let-off, blow distance, the key's friction | hammer speed × (1 + v) | ±0.15 |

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

So, as on a real piano: voicing sets the note's brightness and hardly its fundamental; the unison sets how the note holds; the blow sets its level, by a decibel or two at most within what an action allows. None of them lifts a fundamental by 5 dB: a note the board starves can be made to stand level with its neighbours by ear, not made equal to them on a spectrum.

`voicing`, `unison` and `strike` shape the instrument as it is built; `blow` is read when the key is struck.

## The strike point

**On a real grand.** The strike line is set for the whole action: the technician slides the action in or out against its stops while playing the top notes and keeps the place where they sound fullest. Key by key, hammers are placed on their shanks when they are hung, by ear in the last octaves, to about a millimetre; once glued, a hammer is moved only by taking it off and gluing it again, to save a dead note in the treble. In the middle and the bass nobody voices a key by its strike point: there it is how the hammer was hung, which a real concert grand shows as 0.5–2 mm about its line from A0 to C#3 (`strike_ratio_spread`). ±2 mm is an estimate from that practice, not a measured spread.

**What it does in the model** (2026-12-10, Concert grand, the excitation of each partial by the hammer's force at the strike point, string side, not at the microphones). The fundamental moves by 0.3 dB at most for ±1 mm. In the middle the strike point is a comb: its node at 1/8 of the string falls on the 8th partial, and ±4 mm at C4 moves partials 8–9 by +7 and −6 dB, partials 2–4 by under 1 dB. From A5 up it changes the contact itself: the wave returns from the agraffe while the felt is on the string and strikes it again (two to four contacts at A5–C6), and ±1 mm at C6 moves the second partial by ±6 dB at velocity 64 and by under 1 dB at 110. The answer is not monotonic (at A5, ff, both directions raise the second partial by 6 to 9 dB) and changes sign from one velocity to the next. That is the place a technician looks for by ear in the treble.

**What the retouch sees of it.** Little. In the middle the comb lies around partial 8 (2.1–2.4 kHz at C4), outside the measures it fits (partials 2–4, the bands from 2.5 kHz): it sees a small change of brightness, the same as `voicing`'s. In the treble it sees the second partial, but its one finite step per key assumes an answer that is linear and the same at every velocity, which the strike point's is not. No retouch kept has shown a gain from `strike`.

## Fitting them

`unsampled-piano-compare --retouch <reference>` searches the four tables so that the model is uneven along the keyboard where a recorded piano is, or flattens the model's own unevenness (`--retouch-target even`). It writes the `[technician]` section and the preset with it (docs/compare_tool.md, "Retouching key by key"). Its values are fitted on measures and must be judged by ear.
