# What still separates the model from the D

Status as of 2026-11-16. A follow-up list for the Concert grand preset: what in the model is not the Steinway D's physics yet, ranked by how much each is likely to move the sound. The figures are those of docs/steinway_d.md, docs/real_board.md, docs/release.md and docs/bass_gaps.md. The ranking is a judgment from those figures, not a measured sensitivity: the board above 3 kHz, ranked first on 2026-11-11, turned out neutral once done, and item 4's gaps were for the most part not the radiation's (docs/case_radiation.md).

The preset changed on 2026-11-14 (docs/bass_gaps.md): the felt four times harder (`hardness` 1.2) with the top's hardening taken down to keep the top keys where they were (`hardness_slope_top` 0.035). Bench of eight real grands 1.98 → 1.84 (bass 1.39, middle 1.31, treble 1.93, top 2.64); distance to the commercial D 9.46 → 9.53 (bass 8.71, middle 10.08, treble 10.34, top 8.88). The trials of the sections below were made on the preset before it (`hardness` 0.3, `hardness_slope_top` 0.15) and their tables give its figures.

It changed again the same day: the board as the D is drawn (17 ribs to the rim, the bridge in one piece, its real heights, the strings' hold on the bridge's top; docs/bass_gaps.md, "The bass bridge's coupling"). Bench 1.84 → 1.75 (bass 1.41, middle 1.38, treble 1.66, top 2.50); distance to the commercial D 9.53 → 8.60 (bass 8.38, middle 9.21, treble 9.04, top 7.67). Every figure below that depends on the board is the former board's. The list keeps its numbers: item 1 is done.

And a third time: the top hammers nearer the capo bar (`strike_ratio_top` 0.05; "The strike point in the top octave" below). Bench 1.75 → 1.82 (treble 1.61, top 2.75); distance to the commercial D 8.60 → 8.23 (treble 8.82, top 6.19).

And a fourth, on 2026-11-15: the felt's exponent lowered in the bass (`p_bass` −1.0 on a felt softer by half at A0) and the felt softened above C4 (`hardness_slope` −0.05, `hardness_slope_top` 0.085), kept at the keyboard (docs/felt_law.md). Bench 1.82 → 1.80 (treble 1.54, top 2.74); distance to the commercial D 8.23 → 8.02 (treble 8.34, top 5.85).

And a fifth, the same day: the board's outline on the inner rim's face, as the D's drawing has it, with the ribs on it (item 12b; docs/outline.md). Bench 1.44 → 1.45 on main as it stood (bass 1.21 → 1.10, treble 1.44 → 1.60, top 1.91 → 1.88); distance to the commercial D 8.06 → 8.40 (bass 8.40 → 7.22, middle 9.28, treble 8.37 → 10.07, top 5.86 → 6.55). The board's first resonances are now 83, 108, 148 Hz strung, not the 78, 100, 137 of the figures below.

Measured again on main on 2026-11-16 (5a2db08: the strings in sections, the keyboard side as on the D with its measured bridges and the board's front treble corner 3 cm back, the last damper back at G6, the front and rear duplex). Bench 1.45 → 1.79 (bass 1.10 → 1.03, middle 1.21 → 1.23, treble 1.60 → 1.53, top 1.88 → 3.01); distance to the commercial D 8.21 → 8.01 (bass 7.04, middle 8.70, treble 9.63, top 6.21), within what a redraw gives. The bench's rise is one measure for the most part: the top's 1 kHz band in the sustain, −65 → −123 dB (the real grands −43), and the treble's, −27 → −44 (−26), both the last damper at G6 again (item 7); without the top's the score is 1.43 → 1.52. What is left of it is in the top: the attack's 1 and 2 kHz bands 6 and 4 dB lower, the sustain's second partial 10 dB lower, the third partial at mf lower, probably the board's new front edge (docs/string_sections.md). Nearer the real grands: the treble's level against the keyboard (3 to 4 dB) and the energy between the partials in the bass, the treble and the top (the duplex). The largest biases against the commercial D: the top's level against the keyboard +7.9 dB, its ff − mf +8.8 dB, the treble's mf sustain +7.3 dB. Runs: `out/bench/concert_grand_main/`, `out/d88/concert_grand_main/` (88 keys at 60 and 100, close microphones, no room).

- **Wrong**: the right physics is known and the model does not follow it.
- **Estimated**: the value is missing from the sources used.

## Open, ranked

| # | Difference | Likely effect on the sound | To implement | Kind |
|---|---|---|---|---|
| 2 | The top octave's fundamentals: 7 to 26 dB short at the bridge from E7 up against a real grand (17 on average), the second partial 19 dB too strong re the fundamental. Against the commercial D: fundamental −6.4 dB at ff and −13.9 at mf, partials 2–4 +15 dB | Strong from E7 up | **Cause found (2026-11-14): the strike point.** The preset keeps the hammers at 0.12 of the string up to C8 (RT-425's rule, not a measure of the top hammers); a real grand's C8 hammer is set between 1/12 and 1/17 (Conklin). `strike_ratio_top` 0.05 (1/14 at C8) halves the gap at the bridge and brings the top's attack to the eight real grands'. In the preset since it was played at the keyboard ("The strike point in the top octave" below). Left after it: 8 dB of fundamental at the bridge, not told apart from the bridge's mobility or the unknown blow | A parameter | Wrong |
| 3 | The felt's law. Taken up on 2026-11-15 (docs/felt_law.md): the model's law is Stulov's, measured on new unvoiced hammers at 0.5–0.85 m/s, and its exponent of 3.7–5.0 belongs to a law with a rate term (its loading branch reads 2.8–3.3 up to C5); the 2.3–3.5 are hysteresis-free readings of voiced hammers, and putting them into the model's law counted the hysteresis twice. A voiced D's own hammers (Russell and Rossing) are slower and far less sensitive to speed than the model's on a rigid target; their law, put on the model's strings, scores as the preset does (bench 1.82, bass 1.31, middle 1.55). Against the eight real grands two faults are left: the bass's mf attack has no 4–8 kHz (z −2.8), and the treble's mf attack is 7–9 dB too bright. The core is idle since the felt was hardened | Medium: bench 1.77 to 1.82 over seven laws | Of three candidates of existing parameters, the one with a lower exponent in the bass and a softer felt above C4 was kept at the keyboard and is in the preset: the bass's mf attack at 4–8 kHz −75.8 → −66.5 dB (real grands −62.1), the treble's 4–8 kHz excess halved. What the present law stands in for in the middle and the treble (the pulse on a real string, the felt's depth, the shank) is not found | Wrong in the bass's exponent; elsewhere a measured law of other hammers |
| 4 | The radiation from the bridge to the listener. Measured again on the board as drawn (docs/case_radiation.md, 2026-11-14): the 6–7 dB lack at 630–1000 Hz is gone with that board; the fundamentals below 38 Hz are under the real recording's noise floor; at 100–250 Hz and at 1.6–2.5 kHz the bridge and the transfer err in opposite ways (+5 and −6 dB; −5 and +8 dB) and the ears are within 4 dB of a real grand's from 100 Hz to 3.2 kHz. Left at the ears, lid off: +5 dB at 400 Hz, −8 at 4 kHz, +6 to +8 at 6.3–8 kHz | Small as radiation. The pairs are the bridge's own motion: its mobility above 1.5 kHz (with item 2) and the board's modes at the bass bridge at 117–166 Hz | **One error corrected**: with the lid off the case's field sent the board's power out a second time; it now takes the share that meets the rim (16 %). Lid on, nothing changes. The real case's acoustics (air modes, frame, strings) are not called for by any measure here | Wrong (simplification), mostly not where it was looked for |
| 5 | The unisons of F1–B2 beat, a real grand's do not. Taken up on 2026-11-15 (docs/bass_unisons.md): still there on the board as drawn (94 % of the partials dip by more than 3 dB at the bridge, a real grand's 34 and 45 % in two tunings, its single strings nearly as much). The cause is the mistuning itself, 1 cent, two to seven times what the bridge's coupling holds above 300 Hz; not the coupling, not the hammer. A real grand's bass unisons show no null in five seconds: under 0.15 cent, or held together. But narrowed, the model's unison decays at one rate, too fast (400–1200 Hz at 2.5–3 s: 5 dB under a real grand's at 0.1 cent, 9 to 11 at 0.3; the preset level with it, by the return of its beats): the beats were hiding item 6 | Medium in the bass | A parameter, `unison.width_bass`. 0.1 cent alone removes the beats and uncovers the too-fast decay; with half the string loss up to C3 it was played on 2026-11-15, preferred, and is **in the preset** (bench 1.80 to 1.73). The middle reads narrower on the real grand too (0.4–0.5 cent), and 0.5 cent at C4 is refused by the bench (1.80 to 1.89) and the sustain | Closed by ear in the bass (0.1 cent up to B2); the middle open |
| 6 | The strings' own loss above 1.2 kHz in the bass: two to three times too high by measure (`losses.b2`). Lowered, the strings buzz at the keyboard, at 6.0e-8 and at 1.0e-7, on every felt: the measure and the ear disagree below A3 | Medium, C1–B2 | Not until a measure agrees with the keyboard; any change of it is to be played before it is kept. The buzz was heard with the unisons at 1 cent, the lasting high partials beating; played on 2026-11-15 with unisons of 0.1 cent, 1.0e-7 up to C3 did not buzz and is in the preset, back to 2.0e-7 by C4 (docs/bass_unisons.md). Lower still, and above C3, not played | Halved up to C3, by measure and by ear; open above C3 |
| 7 | The last damper at G6. Taken up on 2026-11-15 (docs/release.md, "The dampers against a real grand's"): a real concert grand's strings ring free from F6 (its last damper E6, 68 dampers, the count also read on a photograph of a D); informal sources give 71 (G6), no maker's document. Set back to G6 the same day: the count on the photograph was a miscount, it shows 71 (docs/string_sections.md, "The dampers as long as the D's"); the bench's band below is back where it was. The −110 dB against −43 was not the damper's place for the most part: the bench's 1 kHz band on C7–C8 holds, in the real grands, lines that are mostly not free strings' fundamentals (the strings under their felts, the lengths beyond the bridge: item 12) | Strong on the bench, by this one band: with E6 the treble's 1 kHz sustain band comes to the real grands' (−40.7 to −26.4, theirs −26.4) and the top's nearer (−120 to −63, theirs −43); bench 1.73 to 1.44 (treble 1.54 to 1.44, top 2.74 to 1.91). Audible on F6–G6, which then ring on after the key-up | A parameter: `highest_note` 88, **in the preset** since 2026-11-15 | Estimated: two concrete readings against informal counts |
| 8 | The dampers' release. Measured again and split on 2026-11-15 (docs/release.md): drops 5.3 dB rms from the commercial D's key-ups, 4.8 from a Disklavier grand's. **The pedal bench's "after" is the recording's noise** (0 to 5 dB over its floor in every register): 9.5 dB rms as read, 2.9 with that floor under the model; the treble's 15.7 dB was the measure's. From C3 up the partials stop as the real grand's. In the low bass they do not: a real grand stops partials 1 to 8 of A0–B1 at one rate (about 0.2 s for 20 dB), the model's partials 2 to 4 twice too fast and the fundamental too slowly; the half pedal over-damps the bass by 9 dB for the same reason | Medium in the bass, on every key-up and at half pedal | **Wedge felts in the bass** (`damper.wedges`, a switch off by default, up to B1, `wedge_strength` 0.06): A0–B1 208–225 ms on every partial (real 188–226), drops against the commercial D 5.3 to 4.7 (bass 4.9 to 3.1), half-pedal bass −9.3 to −5.9 dB; against the Disklavier's broadband drops 4.8 to 5.2. A strong viscous felt and a uniform rate on every key were refuted. **In the preset** since 2026-11-15. Left: the halo (bass and middle 5 dB short, treble 7 to 9 over, not split from the recording's floor), the treble's hold (+4 to +5 dB), the timing of the fall | Wrong in the bass (corrected); the pedal's "after" was the measure's |
| 9 | Case height, lid size, prop angles | Medium: the openings set the case field's level | Parameters exist | Estimated |
| 10 | Crown and bearing: a foundation term set on four modes of another board. With the D's drawn ribs it gives the reference grand's unstrung resonances (57, 79, 110 Hz against 56, 80, 114): less of a gap than it looked | Small to medium in the bass: places the board's first modes | Heavy: a prestressed shell | Both |
| 11 | The strings' rear lengths (bridge to hitch pin) | Small to medium in the bass: on the board as drawn the first resonance moves by 1 to 3 Hz for 0.6 of the bass's estimate (62 to 73 Hz on the former one) | A table, once measured | Estimated |
| 12 | Duplex resonances. Taken up on 2026-11-15 (docs/capo_duplex.md): the front duplex is in the engine (`frame.duplex`, on in the preset). A real concert grand's bridge shows its lines under D6–C#7, a saw of six keys at 4–6 kHz, 28 to 39 dB under the note, dying at 50 to 110 dB/s, within 2 to 9 % of where a stiff string on three supports puts them with the photograph's lengths; the model's are at −35 to −47 dB on average. Between the partials from 3.5 to 12 kHz the treble gains 10 dB (top section −44 → −34 dB, the commercial D −34, a real grand −22); notes' level and sustain unchanged, distance to the commercial D 8.19 → 8.11. A stiffer end under the capo bar and a quieter frame have nothing to give: the frame takes 1 % of the top partials' decay and radiates 42 dB or more under the note up to E7 | Small, in the treble: a faint line above the note for half a second | The rear duplex is in too since 2026-11-16 (`sympathetic.rear`, on in the preset): each bare rear length from B3 up listens to the bridge and loses to it; between the partials at 1–3 kHz the first third of a second gains 7 to 10 dB from B3 to G6 (−68 → −58 dB at B3–C#5; the commercial D −53, a real grand −47), nothing later, notes unchanged. Left: the ten top keys' rear lengths (half the estimate on the photograph). The frame's modes above 3 kHz (F7–C8: the frame 9 to 27 dB under the note, an effect of the plate's rectangle modes) | Front: done, lengths within 5 mm. Rear: done on estimated lengths |
| 12b | The board's outline. Taken up on 2026-11-15 (docs/outline.md, "The Concert grand's outline against the D's drawing"): not an error of the bentside. The preset's outline is the panel's glued edge, the drawing's outer line (within 3 mm); the board is free up to the inner rim's face, 3 to 5 cm inside it all round (1.85 m² against 2.09). On that line the drawn ribs have their drawn lengths within 4 mm (10 to 15 cm too long before) and lie where the drawing has them (4 to 6 cm off before). But clamped on it the board's resonances stand 9 to 12 % over the measured D's (63, 87, 125 Hz in the rim against 56, 80, 114; the preset's 57, 79, 110), its mean mobility 0.63e-3 s/kg against 0.7–0.8 | By measure neutral on the real grands (bench 1.44 → 1.45) and 0.3 further from the commercial D (8.06 → 8.40: bass 1.2 nearer, treble 1.7 further); the single strings' loss moves from 70–100 Hz to 140–200 Hz, away from the real grand's; the top four keys come within 1 cm of the rim | **In the preset since 2026-11-15**, as drawn, after the user had it in the instrument's list (`crown_freq` left at 40 Hz; the 28 Hz variant not taken). Left open: what the real edge is (how the glued margin lets it turn), which is where the resonances' 10 % may lie; the case's plan, which came in with the outline (`rim.thickness` would be 9.8 cm) | Wrong (the edge's hold) |
| 13 | The iron frame's real shape | Unknown, probably small to medium | Medium, given a drawing | Estimated |
| 14 | The wound strings' core and winding | Small: mass and inharmonicity are already the D's, the winding's loss is left | Parameters | Estimated |
| 15 | The 17th rib, the plate's braces, the bridges' pins and notches, the rib-plate glue line | Small | Easy to medium | Mixed: the 17th rib's place is missing, the rest simplified |
| 16 | The board above 6 kHz: still the statistical plate | Small: 8 kHz measured and sounded as 6 kHz | Above 8 kHz the 1 cm grid and the plate model give out | Wrong (approximation) |

## Not a gap

- **The low fundamentals' hold.** The commercial D's fade at 6–10 dB/s; the real grand's and the preset's hold (0.3–1.4 dB/s). After half a second the preset's fundamental stands 14 dB over the D's at A0–B1: the largest term of the bass's distance to the commercial D, and not to be corrected (docs/bass_gaps.md).
- **The strings in sections.** A D's strings and hammers stand in five blocks of 20, 15, 18, 18 and 17 keys, some 14 mm apart where the frame's bars pass; the model spaced them evenly. `soundboard.string_sections` places them so (docs/string_sections.md, 2026-11-15), and the instrument view draws the blocks and the bars in the gaps. For the sound it is neutral by measure: the keys of the long bridge move by 7 mm on average (28 at most), the mobility they see by 0.1 to 0.7 dB, the distance to the commercial D from 8.06 to 8.01, the evenness over 88 keys not at all; and a real concert grand shows no step from key to key under the bars, at the bridge or at the ears, only at the bass's break, which the model has. In the preset since 2026-11-15, for the geometry's truth. A step of the model's own was seen on the way, C♯5 to D5: the fundamental 12 dB down, there before the sections.
- **The contact's length in the top octave.** Longer than the string's period, as on a real grand (Askenfelt and Jansson, below).

## Done or closed

| Difference | What was done | Result |
|---|---|---|
| The bass bridge between 60 and 140 Hz: the strings lost two to three times too much from 60 to 120 Hz (2026-11-14, item 1) | The cause was the board, built from a simplified mesh (16 ribs short of the rim, the bass front corner bare, the bridge cut in two): six modes under 140 Hz at the bass bridge where a real board has three. Now the D's 17 drawn ribs, feathered, the bridge in one piece with its real heights, and the strings' hold on the bridge's top (`strings_grip`), kept after the keyboard (docs/bass_gaps.md) | First resonances 78, 100, 137 Hz against a real grand's 74, 98, 136; partials 2–4 of A0–E1 at 4.3 dB/s against 4.3 (10.3 before), the fundamentals of C2–B2 at 9.3 against 9.6 (18.4). Bench 1.84 → 1.75, distance to the commercial D 9.53 → 8.60. It uncovers item 4's lack below 90 Hz |
| The felt's hardness (2026-11-14) | `hardness` 1.2, `hardness_slope_top` 0.035, kept after listening and at the keyboard (docs/bass_gaps.md) | Bench 1.98 → 1.84, the attack heard as much better; distance to the commercial D 9.46 → 9.53 |
| The felt's real exponent, the top felt's hardness, the core in the treble (2026-11-12) | Tried one at a time ("About the felt") | The exponent does not help; a softer top felt helps the soft blows only; the core does nothing above the bass |
| The hammers' contact in the top octave (2026-11-12) | Measured against the string's period and against Askenfelt and Jansson's grand | A real grand's at both dynamics: closed as a cause |
| The board above 3 kHz (2026-11-11) | The built board's own modes up to 6 kHz, with the elements' mass matrix, at no cost per mode (docs/real_board.md, "Above 3 kHz"). 8 kHz tried: the same by measure and by ear | Neutral: distance to the D 9.29 → 9.46 on all 88 keys, bench 1.97 → 1.98, the treble further (8.51 → 9.69), the top octave's level 2–3 dB nearer |
| The strings on the bridge, the piston mode, the sideways polarisation (2026-11-11) | `structure.strings`, `piston_freq` 0, the polarisation measured on a real grand | Distance to the D 9.08 → 7.32 (every sixth key), single strings decaying at one rate |
| The dampers' strength up the keyboard (2026-11-12) | `damper.strength_slope` 1: every key stops at about the same rate (docs/release.md) | Releases against the commercial D 9.4 → 6.5 dB rms, against a Disklavier grand 5.7 → 4.3 |
| The sideways tail after the key-up (2026-11-12) | `damper.horizontal` 0.3: the felt grips the sideways motion | Tail over C2–C5 −50 → −57 dB (the commercial D −60), eight keys above −45 dB down to one; releases 6.5 → 6.1 |
| Rim and frame giving nothing back to the board | Computed, not built: 2 modes in 227 change | Closed, without effect |

## Heard, cause unknown

- **The bell of the low bass** (A0–D#1): strong by ear, and it lies in the level of each partial of each note. No law to implement was found.
- **The buzz of a lower string loss** (2026-11-14): heard while playing only, not on single held notes, and read by no measure below A3 (item 6).

## About the felt (item 3)

The trials of this section were read against the commercial D alone. docs/felt_law.md (2026-11-15) takes them up against the real pianos, with the literature and the reason each one failed: the real exponent alone counted the hysteresis twice, and RT-425's law has a loss time longer than the bass's contact and a top felt half as quick as a measured D's.

RT-425's law was tried key by key, as a whole: exponent, stiffness, hysteresis time and mass, without a core. Distance to the commercial D 9.37 against 6.54, loudness key to key 6.95 dB against 3.80, the top keys 16 dB short, brightness growth 15.8 dB.

**The real exponent alone** (2026-11-12): `p_offset` −1.45, which takes the felt's exponent from 3.7–5.0 to 2.25–3.55, the model's core and hysteresis kept, nothing else changed. All 88 keys at velocities 60 and 100, close microphones, no room, against the D without hammer noise. A lower exponent makes the felt harder at small compressions for the same `hardness`, so two softer felts are given beside it. Growth: the attack's 2–4 kHz band (first 60 ms) from velocity 60 to 100, mean over the keys.

| | Overall | Bass | Middle | Treble | Top | Growth, A0–B1 (the D 35.5) | Growth, C4–B5 (the D 17.1) |
|---|---|---|---|---|---|---|---|
| the preset of 2026-11-12 (`hardness` 0.3) | 9.46 | 8.70 | 9.86 | 9.69 | 9.54 | 31.8 | 17.9 |
| real exponent | 9.75 | 8.71 | 10.00 | 10.52 | 9.69 | 25.5 | 15.0 |
| real exponent, `hardness` 0.1 | 9.58 | 8.71 | 9.88 | 9.74 | 9.94 | 24.1 | 18.1 |
| real exponent, `hardness` 0.03 | 9.17 | 8.69 | 10.44 | 9.22 | 8.18 | 17.6 | 21.9 |

The real exponent does not help. Alone it is further from the D, and whatever the hardness the low bass brightens less with velocity (25.5 to 17.6 dB against 31.8, the D 35.5), which is what the preset's felt was built for. The softest felt comes nearer overall, through the top and the treble only: their attack's partials 2–8 stand 4.5 and 9.5 dB over the D's in the preset, and any softer hammer brings them down (to −1.2 and +8.0). That is the top felt's hardness, not its exponent: `hardness_slope_top` with the model's exponent is the trial that follows from it. The renders are in `out/felt_exponent/`.

**The top felt's hardness** (2026-11-12): `hardness_slope_top`, the felt's hardening above C6 (0.15 by default, 36 times harder at C8), the model's exponent kept. Only the keys above C6 change. Bias: the attack's partials 2–8 re the D's, over C8's octave (the top register), at velocity 100 and 60.

| `hardness_slope_top` | Overall | Treble | Top | Bias at ff | Bias at mf | ff − mf re the D's |
|---|---|---|---|---|---|---|
| 0.15: the preset of 2026-11-12 | 9.46 | 9.69 | 9.54 | +9.5 | +8.4 | +4.3 |
| 0.10 | 9.20 | 9.58 | 8.62 | +8.9 | +6.0 | +4.7 |
| 0.05 | 9.15 | 9.49 | 8.48 | +8.1 | +4.6 | +5.0 |
| 0 | 9.13 | 9.38 | 8.52 | +8.0 | +4.2 | +5.1 |

A softer top felt comes nearer the D, by the soft blows only: the mf attack loses half of its excess, the ff attack hardly moves (+9.5 → +8.0) and the level's growth from mf to ff, already too large, grows. At ff the top's brightness is not set by the top felt. Not checked on the bench of real grands, where the default's 0.15 was set, and not heard: the preset is unchanged.

**The core in the treble** (2026-11-12): it is not the core either. `core_depth_treble` 0.5 and 1.0 (0 in the preset: the core from the first contact at C8) and `core_hardness` 4 and 2 (8 in the preset) all leave the distance at 9.45–9.46 and every register where it was; the two depths give the same renders to 0.01 dB. A treble hammer does not compress its felt far enough for a u⁷ term to count. `core_hardness` only acts in the low bass, where 2 raises the growth of the 2–4 kHz band from 31.8 to 33.6 dB (the D 35.5) and that of 4–8 kHz from 46.5 to 54.1 (the D 41.4).

**What the top's excess is made of.** Absolute levels of the attack's partials (first 60 ms), model − D, one gain per set taken on A2–A5's peaks:

| | partial 1, ff | partials 2–4, ff | partial 1, mf | partials 2–4, mf |
|---|---|---|---|---|
| C4–B5 | −0.5 | +0.2 | −1.5 | +1.1 |
| C6–B6 | −2.5 | +4.7 | −6.9 | +6.8 |
| C7–C8 | −3.7 | +21.0 | −11.0 | +15.6 |
| C7–C8, `hardness_slope_top` 0.05 | −4.8 | +17.7 | −14.3 | +1.8 |

Up to B5 the model is level with the D. Above, two things add up: the upper partials are far too strong (the D's top octave has next to nothing above its fundamental), and the fundamental is short, more at mf than at ff. A softer top felt takes the mf partials down and the fundamental with them. What sets the partials at ff, and the fundamental's level, is not found: neither the felt's exponent, nor its hardness, nor the core. Left to try, by a stage swap rather than by one more parameter (docs/stage_swap.md): the hammer's force, the string, or the radiation.

## What the board above 3 kHz taught

The treble's distance was put on the statistical plate and was not there. Before a heavy item is built, a cheap test should show that it carries the gap: a swap of one stage with the reference (docs/stage_swap.md), or the gap read in the band the item acts on.

## Data to find

All of it can be measured on a real D or read off dimensioned photographs, and none of it needs new code: rear lengths, case and rim heights, the lid's size and its prop's angles, the frame's shape, the 17th rib's place, the last damper.

## The stage swap in the top two octaves (2026-11-12)

The treble's gap split in two stages against a real concert grand, as docs/stage_swap.md does for the bass: Plath's Steinway (bridge acceleration and dummy head at the player's seat, lid off, every key) against the Concert grand's bridge acceleration and player's microphones, lid off, no room, velocity 105. Every key from C5 to C8, the partials of the attack (0–80 ms) up to 9 kHz, model − real, medians per third octave of the partial's frequency:

| Hz | 630 | 1000 | 1260 | 1600 | 2000 | 2500 | 3200 | 4000 | 5000 | 6300 | 8000 |
|---|---|---|---|---|---|---|---|---|---|---|---|
| bridge acceleration (hammer, string, bridge) | +3.6 | +5.7 | +0.1 | −7.3 | −5.5 | −10.0 | −12.8 | −2.6 | −1.3 | +6.1 | +9.3 |
| bridge to ear (board and radiation) | −5.6 | −6.9 | −0.1 | +1.5 | +4.0 | +3.3 | +1.1 | +0.5 | +4.1 | +5.3 | +3.2 |
| ears | +0.2 | −0.9 | −0.6 | −4.9 | +1.5 | −6.8 | −12.2 | −3.4 | +0.9 | +9.3 | +14.3 |

- **The radiation is not the top's gap.** From 1.2 kHz up the board carries the bridge to the ears within 5 dB of the real one. It is short by 6–7 dB at 630–1000 Hz, which is C6–D6's fundamentals (−14 and −7.5 dB at those two keys): the hole of item 4, seen against a real piano.
- **The gap is at the bridge, and it follows the frequency**: 7 to 13 dB too little between 1.6 and 3.2 kHz, 6 to 9 dB too much above 6 kHz, whichever partial falls there.
- **The top keys' fundamentals are short on top of that**: at the bridge, 12 to 21 dB under the real ones from E7 up, from the first 20 ms (so a matter of excitation, not of decay), while their second partial stands 21 to 26 dB higher re the fundamental than on the real bridge. That is the top octave's excess of partials and its weak fundamental measured against the commercial D, found again against a real grand.
- **Not the board's corner.** With the built board ending at 3 or at 8 kHz the bridge's profile is the same within 2–4 dB (2.5 kHz: −10.5 and −9.4; 8 kHz: +10.7 and +9.3).

So what is left is before the board: the hammer's force on a short string, or the string's hold on the bridge.

**The hammer's contact against the string's period.** The force of the Concert grand's hammers on their strings (`strike_force_dump`, which now takes a preset), its length and its spectrum at the key's partials, re 0 Hz:

| | C6 | G#6 | C7 | E7 | F#7 | G#7 | A#7 | C8 |
|---|---|---|---|---|---|---|---|---|
| contact / period, velocity 105 | 1.08 | 1.15 | 1.23 | 1.33 | 1.40 | 1.45 | 1.50 | 1.64 |
| force at partial 1 (dB) | −7.8 | −12.5 | −16.3 | −22.1 | −26.2 | −30.6 | −30.7 | −28.9 |
| partial 2 re partial 1 (dB) | −27.0 | −28.7 | −17.6 | −10.3 | −7.1 | −5.5 | −9.0 | −14.3 |
| contact / period, velocity 60 | 1.34 | 1.44 | 1.58 | 1.76 | 1.82 | 1.99 | 2.10 | 2.31 |
| force at partial 1, velocity 60 (dB) | −13.5 | −19.1 | −28.2 | −37.0 | −39.8 | −37.5 | −39.1 | −55.3 |

Up the top octave the contact (0.59 ms at C7, 0.39 ms at C8) shortens less than the period, and the fundamental slides into the first dip of the force's spectrum: from E7 up the hammer gives it 14 to 23 dB less than at C6, and the second partial 17 to 22 dB more re the fundamental. These are the bridge's figures against the real grand (12 to 21 dB, 21 to 26 dB). A softer blow stays longer still, 1.8 to 2.3 periods: the fundamental short by 11 dB at mf against the commercial D. A softer felt lengthens the contact too (`hardness_slope_top` 0.05: 1.72 periods at C8), which is why it took the fundamental down with the partials.

**A shorter contact closes the top octave's gap: lighter hammers, as a test.** The contact's length goes as the hammer's mass against the felt's stiffness and the string's push back. `hammer_mass_slope` taken down so that the hammers above C5 are lighter, to 60 % and to 40 % of their mass at C8 (the keys below C5 kept as they are), nothing else changed:

| | the preset | 60 % at C8 | 40 % at C8 |
|---|---|---|---|
| contact / period at C8, velocity 105 | 1.64 | 1.35 | 1.24 |
| the hammer's force at C8's fundamental (dB re 0 Hz) | −28.9 | −20.2 | −13.0 |
| distance to the commercial D, overall / treble / top | 9.46 / 9.69 / 9.54 | 8.82 / 9.23 / 7.31 | 8.70 / 9.21 / 6.74 |
| C7–C8's fundamental re the commercial D's, ff / mf (dB) | −3.7 / −11.0 | +2.0 / −3.8 | +4.1 / −1.1 |
| C7–C8's partials 2–4 re the commercial D's, ff (dB) | +21.0 | +17.1 | +16.4 |
| C7–C8 at the real grand's bridge: partial 1 (dB) | −10.7 | | −4.6 |
| C7–C8 at the real grand's bridge: partial 2 re partial 1 (dB) | +13.1 | | −1.0 |

With a contact of 1.1 to 1.25 periods the top octave's fundamental and its second partial come to the real grand's at the bridge, and the top register makes the largest step of every trial here (9.54 → 6.74). The mechanism holds.

The mass is not the remedy: 40 % is 2.3 g at C8, where Stulov's law gives 5.3 g and RT-425's 5.7 g (Hall: an effective mass of 12 g in the bass to 6 g in the treble; Conklin: the smallest treble hammers 3.5 g).

**And the contact is not too long: it is a real grand's.** Askenfelt and Jansson measured the contact's length on a grand, one key per octave, from pp to ff (*Five lectures on the acoustics of the piano*, "String contact duration and dynamic level", figures 7 and 8, https://www.speech.kth.se/music/5_lectures/askenflt/stricont.html). Read off the two figures, to about 0.05 ms:

| | C6 | C7 | C8 |
|---|---|---|---|
| real grand, ff: ms / periods | 0.85 / 0.9 | 0.55 / 1.1 | 0.45 / 1.7 |
| real grand, mf: ms / periods | 1.1 / 1.2 | 0.65 / 1.25 | 0.5 / 2.15 |
| the Concert grand, velocity 105: ms / periods | 1.04 / 1.08 | 0.59 / 1.23 | 0.39 / 1.64 |
| the Concert grand, velocity 60: ms / periods | 1.28 / 1.34 | 0.76 / 1.58 | 0.55 / 2.31 |

The model's top hammers stay on their strings as long as a real grand's, at both dynamics; their text says as much of the real instrument: in the treble "even the fundamental period is much too short to be optimally excited". So a contact longer than the period is the piano's own, the lighter hammers closed the gap for a wrong reason, and what was written above of something keeping the hammers too long does not hold. Nothing goes into the preset.

What is then left unexplained: with the same contact length, the real grand's bridge carries 12 to 21 dB more of the top keys' fundamentals than the model's. Not the contact's length; perhaps the shape of the force during it (the reflections coming back under a hammer still on the string), the strike point, or how much the bridge yields at 2.6–4.2 kHz, which a bridge signal cannot tell from the force. One real grand on each side, neither of them the same piano, and Plath's accelerometer at its own place on the bridge.

Not explained by the contact: the partials 2–4 of the top octave still 16 dB over the commercial D's in absolute level (they are level with the real grand's at the bridge: that part may be the commercial D's own), the band from 1.6 to 3.2 kHz on the lower keys' partials, the excess above 6 kHz.

`out/ab_swap_top/` (worktree `branch-cleanup-f317cd`): the listening files of six keys (0, M, A, B), `swap_top.py`, `swap_bands.py`, `contact.py`.

## The strike point in the top octave (2026-11-14, later)

Item 2 taken up on the board as the D is drawn (main after the bass bridge's work). Scripts and renders in `out/` of the worktree `top-octave-fundamentals-7c83eb` (`tools/`, `cat88/`, `full_*.txt`, `literature.md`).

**The gap did not move with the board.** Stage swap against Plath's grand, velocity 105, attack 0–80 ms: from 1.2 kHz up the board still carries the bridge to the ears within 5 dB; at the bridge the fundamentals fall 10 to 24 dB short in the 3.2 and 4 kHz bands. Key by key from E7 to C8 the bridge's fundamental is 7 to 26 dB under the real one (17 on average) and its second partial 19 dB too strong re the fundamental. Against the commercial D, C7–C8: fundamental −6.4 dB at ff and −13.9 at mf, partials 2–4 +15.0 dB. Distance 8.60 (top 7.67), bench 1.75 (top 2.50).

**The measure, questioned.**

- Plath's accelerometer (PCB 352C23, 0.2 g, flat to 10 kHz) sits on the bridge at the played string's termination, normal to the board (ISMA 2019 paper); the model's signal is the bridge's normal velocity averaged along a few keys. At 2.6–4.2 kHz that is a fair pair.
- The blow is not known: the keys were struck by hand with an impact-hammer head, "forte"; velocity 105 was set on the bass's sustain. An absolute level in the top octave carries that doubt; the second partial re the fundamental does not.
- The real piano against itself: five takes agree within 1 to 3 dB, but its two states (new, and a year later) differ by up to 9 dB on a single top key's fundamental (E7 35.5 and 44.1 dB, G#7 36.3 and 43.6). The figures here are against the mean of the two states.
- A second real reference agrees on the shape and softens the level. The bench's eight grands through their close microphones, ff, E7–C8, attack: the second partial lies 21 to 34 dB under the fundamental (the commercial D 34, the preset 14), and the fundamental 6 to 21 dB under the set's own C4–B5 fundamentals (12 on average, the commercial D 10, the preset 17). So at microphones the preset's fundamental is some 5 dB short, not 17: part of the bridge's figure is the measure's. The excess of the second partial is in every reference.

**What the literature says** (`out/literature.md`; the JASA papers themselves could not be opened, so Hall, Askenfelt and Jansson, Chaigne and Askenfelt are second-hand there). Conklin (*Five lectures*, "Where should the hammer hit the string?"): the C8 hammer is placed for each piano at the factory for the loudest tone, usually between 1/12 and 1/17 of the speaking length. Kartofelev and Stulov take 1/16.5 at F#6. Giordano's and Ege and Boutillon's bridge impedances fall from 1–2·10³ kg/s to 200–300 kg/s above 2.5 kHz, on uprights; nothing is published on a concert grand's treble bridge above 3.2 kHz.

RT-425's strike point, which the preset follows (`strike_ratio_top` 0), is 0.12 of the length at every key up to B7, to the millimetre: a rule of that report, like its laws for the hammers, not a measure of the top hammers' line.

**Why the strike point decides.** At C8 the head (4.1 g, the shank's 30 % apart) weighs twenty times its three strings: the contact is a mass on the strings' static stiffness, T/(β(1−β)L) each, and its length follows √β. At β = 0.12 that half period is 0.35 ms, the 0.39 ms measured, and the force is close to a half sine whose spectrum has fallen 22 to 31 dB at the fundamental, with the second partial only 6 to 16 dB further down. Nearer the capo bar the strings are stiffer under the hammer, the pulse shorter, and the fundamental comes out of the fall; the mode's own weight sin(πβ) loses 3 dB at most.

**One variable at a time**, the bridge against the real grand, E7–C8 (six keys for the trials, eleven for the three strike points):

| | fundamental re the real bridge (dB) | second partial re the fundamental, re the real (dB) |
|---|---|---|
| the preset | −17.1 | +18.8 |
| `strike_ratio_top` 0.035 (1/12 at C8) | −11.5 | +13.0 |
| `strike_ratio_top` 0.05 (1/14) | −8.5 | +6.1 |
| `strike_ratio_top` 0.06 (1/17) | −7.0 | +3.2 |
| `contact_width_scale` 0.25 / 0.5 / 2 | −17.0 / −16.9 / −14.8 | +17.0 / +17.0 / +16.8 |
| `shank_share` 0 / 0.5 (0.3 in the preset) | −12.5 / −15.2 | +10.0 / +15.2 |

- **The contact's width does nothing** (2 to 8 mm at C8).
- **The shank moves the dip from key to key and closes nothing**: without it C7 and E7 lose 6 dB while F#7 gains 13.
- **The string's stiffness and its front termination were not tried**: the modes are those of a stiff string on simple supports (B 0.023 at C8), and a clamped end would need other mode shapes.
- **The bridge's mobility cannot be settled.** The model's own, at the top keys' bridge points (`bridge_mobility`, piano-render's example): 0.4 to 1.5·10⁻³ s/kg from 2.5 to 4 kHz, that is 700 to 2500 kg/s where the uprights of the literature give 200–300. If a concert grand's treble bridge yields as theirs, the 7 to 8 dB left after the strike point are there; no measure says so.

**The strike point, on every measure.** Only the keys above C6 change (the law starts there): bass and middle are the same renders.

| | the preset | 0.035 | 0.05 | 0.06 |
|---|---|---|---|---|
| strike point at C7 / C8 | 0.12 / 0.12 | 0.1025 / 0.085 | 0.095 / 0.07 | 0.09 / 0.06 |
| distance to the commercial D, overall / treble / top | 8.60 / 9.04 / 7.67 | 8.32 / 8.90 / 6.56 | 8.23 / 8.82 / 6.19 | 8.19 / 8.79 / 6.00 |
| C7–C8's fundamental re the commercial D's, ff / mf (dB) | −6.4 / −13.9 | −1.1 / −10.3 | +1.6 / −7.9 | +2.8 / −6.1 |
| C7–C8's partials 2–4 re the commercial D's, ff (dB) | +15.0 | +13.4 | +10.9 | +11.0 |
| close microphones, E7–C8, ff: second partial re the fundamental (real grands −21 to −34) | −13.8 | −18.7 | −25.0 | −27.6 |
| the same, fundamental re the set's C4–B5 (real grands −12, from −6 to −21) | −17.0 | −12.0 | −9.0 | −7.5 |
| bench, overall / treble / top | 1.75 / 1.66 / 2.50 | 1.77 | 1.82 / 1.61 / 2.75 | |

With 0.05 the contact stays a real grand's: 0.55 ms at C7 and 0.33 at C8 at velocity 105 (Askenfelt and Jansson 0.55 and 0.45, read to 0.05 ms), 0.71 and 0.52 at velocity 60 (0.65 and 0.5).

**The bench of real grands, top register, 0.05.** Everything the item is about comes to the real pianos': the attack's second partial −14.2 → −27.4 dB (theirs −27.0), its third −35.3 → −47.5 (−45.9), 4–8 kHz in the attack −10.8 → −20.3 (−19.6), the centroid 1.15 → 1.03 (1.03), the top's level against the keyboard −11.0 → −6.4 (−1.4). The register's score still rises, 2.50 → 2.75, on measures that were off before and go further: the 1 kHz band of the sustain (−112 → −122 dB, theirs −43: the last damper, item 7), the 2 kHz band (−32 → −39, theirs −29), the sustain's second partial after half a second (−45 → −55, theirs −37: it decays too fast, at either strike point), and ff − pp (17.0 → 23.1 dB, one source at 17.8). To be read with that: the attack is nearer, the sustain between and under the partials is not this item's and looks worse for it.

**Kept**: `strike_ratio_top` 0.05, the engine's default, 1/14 at C8, inside Conklin's range. No code changes. Played at the keyboard by the user and taken into the preset the same day, without a listening remark. The trial's files: `out/keyboard/instruments/Top strike trial/` (the preset and the trial), listening page `out/ab_top_strike/index.html` (C6–C8, the real grand at the player's seat and the commercial D through close microphones).

**Not verified.** The D's own strike line at the top (no measured source found; RT-425's is a rule). The law between C6 and C8 is a straight line in the ratio, the real one follows the hammers' line and the strings' lengths. What is left at the bridge after the change (8 dB of fundamental, G#7–B7 most) between the bridge's mobility at 2.6–4.2 kHz, the unknown blow and the real piano's own 9 dB from one state to the other. The mf fundamental stays 8 dB under the commercial D's. The front termination. The upper partials' excess against the commercial D (+11 dB on partials 2–4, at the real grand's level at the bridge) is still there.

## The strike point key by key (2026-11-16)

The comb 20·log10(|sin(πkr)| + ε) fitted on the bridge's partials 1–48 (first 0.4 s, velocity 105) of every key from A0 to C#5, Plath's real grand against the Concert grand, as docs/bass_gaps.md did for the bass ("The strike point is right"). Steps of 0.0001; the real grand in its two states a year apart (PROD08, PROD07).

- **The real grand's strike point, A0–C#3: 0.1214 on average, with no slope along the keyboard** (−0.0003 per octave over A0–E2). About that mean each key scatters by 0.0005 (PROD08) and 0.0009 (PROD07) rms, and the two states differ by 0.0010 rms key by key: one key's value is not a stable measure, the mean and the scatter are. RT-425's 0.12 at every key is a rule.
- **Above D3 the real bridge shows no comb** (ε 0.5, r anywhere, the comb taking less than 1 dB off the spectrum's roughness). Its notches are filled from F2 up (ε 0.12–0.5); the model's are deep down to F#2.
- **The model's gap was one partial, not a comb.** At 0.12 exactly, 25 × 0.12 = 3: the 25th partial has a node on the strike point at every key. From G3 to A3 it lies under 6 kHz, where the built board's modes (`exact_below`) fill it to −20 to −25 dB about the note's median partial; from A#3 to D#4 it lies above, and it fell to −56 to −82 dB, against −17 to −45 on the real grand. A wider contact does not fill it (`contact_width_scale` ×2, ×3): a symmetric patch keeps the node. Nor is it the contact's length (0.43 to 0.53 periods, nothing proper to those keys).

`strike_ratio_spread` (new, 0 by default and in any preset saved before): each key's strike point moves by a fixed offset of its own, of zero mean and the given rms over the keyboard, the same at every build. In the Concert grand: `strike_ratio` 0.1215 (the real grand's mean is 0.1214), and a spread of 0.0007, its scatter.

| | Bench of the real grands | Distance to the commercial D | 25th partial of A#3–D#4 at the bridge (dB re the median partial) |
|---|---|---|---|
| main: 0.12 at every key | 1.79 | 8.01 | −56 to −82 |
| 0.1215 at every key | 1.81 | 7.99 | −12 to −27 |
| 0.1215, spread 0.0007: the preset | 1.82 | 8.00 | −13 to −31 |
| the real grand | | | −17 to −45 |

- The block is gone; single keys now meet a node of their own, as any strike point does: F3 and F#3 the 41st partial (5/41 = 0.12195) at −67 and −51 dB, G3 the 33rd (4/33 = 0.12121) at −79 dB, where the real grand reads −26 to −38. A real grand's nodes stay 25 to 40 dB down; the model's point strike leaves them empty. What fills them on a real grand (the strings of a unison struck a little apart, the felt's patch moving during the contact) is not modelled.
- The bench moves by two measures: the middle's 8–11 kHz attack from key to key at mf (largest step 12.1 → 16.9 dB, the real grands 4.3), and the bass's 8th partial in the sustain (−11.0 → −14.9 dB, theirs −4.3), the 8th partial nearer its notch (8 × 0.1215 = 0.972). The distance does not move.
- Heard on 2026-11-16 (`out/ab_strike/`: main against the preset, the commercial D beside, A#3–D#4, F3, G3 and four bass keys): the preset kept.

## The strings of a unison struck apart (2026-11-16, later)

With one strike point per key, a key whose point falls on a node of one of its partials leaves that partial empty: with the spread above, F3 and F#3 on the 41st, G3 on the 33rd, 50 to 80 dB under the note's median partial at the bridge. A real grand's deepest dip stays above −40 dB at every key from A0 to C5, in both states. What fills them: a hammer does not strike the strings of a unison at one point (the felt's crown grooved by them, the strings not quite parallel), and from F2 up, where the unisons are mistuned by a cent and more, the strings' small out-of-phase excitations of a node partial do not cancel at the bridge. The real grand's notches are deep where its strings are single or held together (A0–E2), filled above (ε 0.12–0.5 from F2 up, above).

`unison.strike_spread` (new, 0 by default and in any preset saved before): each string of a bichord or trichord strikes at its own fixed offset from the key's point, of zero mean within the unison (the key's point is unchanged) and the given rms; a single string keeps the key's point. A duplex string's mode shapes keep the key's point.

Bridge, velocity 105, first 0.4 s, partials 1–48 about their 9-partial running median: median over the keys of the deepest dip (dB):

| | A0–E1 | F1–E2 | F2–C#3 | D3–C#4 | D4–C#5 | Keys under −40 dB |
|---|---|---|---|---|---|---|
| the real grand, two states | −24.3 / −24.6 | −26.2 / −23.2 | −16.9 / −15.9 | −19.1 / −16.4 | −14.3 / −15.6 | none |
| one point per key (the preset before) | −29.4 | −24.7 | −17.6 | −21.0 | −11.4 | F1, F3, G3 |
| `strike_spread` 0.0002 | −29.4 | −24.5 | −17.7 | −18.0 | −11.4 | F3 |
| 0.0003 | −29.4 | −24.5 | −17.7 | −14.5 | −11.4 | none |
| 0.0005 | −29.4 | −24.5 | −17.9 | −14.3 | −11.3 | none |
| 0.001 | −29.4 | −25.3 | −17.2 | −10.4 | −10.0 | none |

As expected nothing moves where the strings are single or tuned within 0.1 cent (A0–C3). 0.0003 is the smallest that leaves no key under −40 dB (F3's 41st partial −50 → −14 dB, G3's 33rd −79 → −20); D3–C#4 then lies 2 to 4.5 dB shallower than the real grand. It is 0.2 mm at C4 and 0.4 mm at C3. In the Concert grand.

| | Bench of the real grands | Distance to the commercial D | The middle's 8–11 kHz attack key to key at mf, largest step (real grands 4.3 dB) |
|---|---|---|---|
| main: 0.12 at every key | 1.79 | 8.01 | 12.1 dB |
| the strike point measured, one per key | 1.82 | 8.00 | 16.9 dB |
| and the strings of a unison apart | 1.80 | 8.00 | 11.5 dB |

The bench's rise with the spread per key was the isolated nodes: struck apart, its 8–11 kHz step comes below main's. Left against main: the bass's 8th partial in the sustain (−11.0 → −14.9 dB, the real grands −4.3), the preset's strike point of 0.1215 (the real grand's mean 0.1214) nearer that partial's notch. Heard the same day (`out/ab_unison/`: the preset before against this one, the commercial D beside, F3–A#3, D3–C#4 and two bass keys): kept.

## The top's growth with the blow (2026-11-16, later)

The top two octaves key by key (close microphones, no room, velocities 60 and 100, each set's level re its own C4–B5 at ff), against the commercial D and a real Disklavier grand (BiVib):

| ff − mf, attack (dB) | C6–G6 | G#6–D#7 | E7–C8 | C4–B5 |
|---|---|---|---|---|
| the commercial D | 7.9 | 8.2 | 7.6 | 7.9 |
| a real Disklavier grand | 11.2 | 12.1 | 14.3 | 9.1 |
| the preset (`hardness_slope_top` 0.085) | 13.4 | 16.3 | 18.8 | 9.8 |
| `hardness_slope_top` 0.25 | 12.6 | 13.6 | 15.6 | 9.8 |
| `hardness_slope_top` 0.4 | 12.1 | 12.0 | 13.3 | 9.8 |

The middle grows as the real grands do; the top grows too much, too quiet and dull at mf (E7–C8 −24 dB at mf, the Disklavier −20, the D −14) for its ff. Per partial, at BiVib's eight velocities played through the Disklavier's own scale (`touch/disklavier_playback.toml`), growth in dB per ten velocity steps, top register (C7–C8):

| | p1 | p2 | p3 | p4 |
|---|---|---|---|---|
| the real Disklavier grand | 4.25 | 3.90 | (floor) | (floor) |
| the preset | 6.16 | 9.00 | 10.73 | 8.61 |
| `hardness_slope_top` 0.25 | 4.24 | 5.97 | 7.38 | 9.62 |
| `hardness_slope_top` 0.4 | 3.68 | 3.73 | 4.69 | 5.90 |

The real grand's partials 3 and 4 in the top lie on the recording's floor (−51 to −55 dB) up to mf: their slopes near 0 are the floor's, not the piano's.

**The cause is the hammer's contact.** A real grand's top contact hardly depends on the blow (Askenfelt and Jansson: C7 0.55 ms at ff, 0.65 at mf; C8 0.45 and 0.5): the string's stiffness under a hard felt sets it. The preset's lasted 0.55 and 0.79 ms at C7, 0.32 and 0.55 at C8 (velocities 105 and 60), the felt soft enough to set it. Harder from C6 up: 0.52 / 0.67 ms at C7 and 0.28 / 0.42 at C8 at 0.25; 0.50 / 0.60 and 0.26 / 0.34 at 0.4.

- **Not the felt's exponent**: an extra exponent in the top (up to −1.5 at C8) leaves every figure within 0.5 dB.
- **Not the hammer's mass**: heavier top hammers (`hammer_mass_slope` 0.004 and 0.008) lengthen C8's contact by 3 to 5 % only.

**Bench of the real grands**: 1.80 → 1.81 at 0.25 (dynamics 1.28 → 1.06), 1.87 at 0.4 (attack 1.19 → 1.46). **Distance to the commercial D** (88 keys): 8.00 → 8.18 at 0.25, top 6.19 → 6.87: its dynamics family nearer (5.30 → 3.63), its level against the keyboard further (6.19 → 6.83). The commercial D grows less than the real grand (ff − mf about 8 dB everywhere); the real grand is the target. At 0.25, in the top: the mf attack's partial 3 z −4.7 → +0.6, its partial 4 −1.6 → +0.9, the level against the keyboard at mf −2.2 → +0.1, ff − pp +1.8 → +0.4; against that, the mf attack's partial 2 re the fundamental −36.8 → −22.3 dB (theirs −35.0; z −0.6 → +4.2) and 4–8 kHz at mf +1.8 z. The contact at C8 is now shorter than the real one (0.28 ms at ff against 0.45), which is where the mf attack's second partial may come from.

0.25 in the Concert grand, heard against the preset before (`out/ab_top/`: the same key from velocity 30 to 120 on C6, G6, C7, G7, C8, and ten single keys at 100 and 60 with the commercial D) and kept. Left in the top: G#6–D#7 5 dB too loud at ff against both references (before this change too; see "The board's edge" below), B7 and C8 weak (C8 −25 dB at ff, the references −6 to −8; see "B7 and C8" below), the sustain's 1 kHz band (the last damper, item 7).

## B7 and C8 (2026-11-16, later)

RT-425's bridge points stop at B7 (key 107); C8's is drawn on along the line. Since the board's edge moved to the rim's inner face (2026-11-15), B7 stood 1.2 cm from the clamped edge and C8 on it, within 0.1 mm: there the board hardly moves, its mobility at 4 kHz 13 dB below A7's. At the bridge C8 matched Plath's real grand; at the player's ears it was 29 dB weak.

- **A simply supported edge**: no change for C8, whose point lies on the edge itself.
- **The treble side's edge 2.5 cm further out**: C8 back, but the board's modes redistributed (C6–G6 −6 dB) and the top more uneven.
- **B7's point moved in, the edge left alone**: 2 cm put C8 5 to 7 dB above the references; 1 cm (0.0548 → 0.0617) leaves C8 1.2 cm from the edge, the rest of the board unchanged.

Close microphones, no room, level re each set's C4–B5 at ff (dB):

| | B7 | C8 | top unevenness ff / mf |
|---|---|---|---|
| the commercial D | −8.1 | −8.4 | 2.3 / 2.2 |
| a real Disklavier grand (BiVib) | −4.2 | −6.3 | 3.1 / 3.1 |
| Helgesson's grand | −14.1 | −15.0 | |
| before | −8.6 | −23.9 | 3.6 / 4.2 |
| B7's point 1 cm in | −3.7 | −12.8 | 3.3 / 3.7 |

**Distance to the commercial D**: 8.18 → 8.07 (top 6.87 → 6.33). **Bench of the real grands**: 1.81 → 1.85: half from the top's sustain 1 kHz band (known unreliable), the rest from bands taken re the note's level, which drop as C8 gets louder; ff − pp and the top's partial 2 nearer. The bridge end's real distance from the rim is not measured: 1 cm is the shift that brings C8 into the three real grands' range.

Kept in the Concert grand after listening against the preset before (`out/ab_b7c8/`: a C7–C8 chromatic run at mf then softer, F7 to C8 single at 100 and 60 with the commercial D). Left: at the player's ears (Plath) A7–B7 stay 12 to 14 dB weak, the radiation toward the player.

## The board's edge (2026-11-17)

G#6–D#7 came in about 5 dB loud at ff against both references (close microphones, attack), and from C7 they died away too fast in their first tenth of a second. At the bridge against Plath's grand: attack +7 to +10 dB, early decay (0.15–1 s) 140 to 320 dB/s against 56 to 154. The in-phase mode of the unison (`fundamental_probe`) lost 166 to 330 dB/s at keys 96–103, the board's real part of mobility at their bridge points stood 2 to 3 times above what Plath's decays imply, a hump at 2.1 to 3 kHz made of the board's global modes, not one bay between ribs. It came with the outline on the rim's inner face (2026-11-15): of that day's three changes, the outline alone does it (ribs and bridge points ruled out one by one); before it, the real part matched Plath's key by key. Neither duplex is in it.

Clamped on the inner line the board is too stiff at its edge (resonances 9 to 12 % high, docs/outline.md); simply supported, 2 to 8 % low. The board is glued on the rim's ledge, which lets the edge turn a little: `soundboard.structure.edge_spring`, a rotational spring per metre of edge on the outline's nodes when `clamped` is off (0: simply supported; a square plate runs from Leissa's supported to clamped first mode as it stiffens, unit test). 1500 N·m/rad per metre puts the board, strung, at 78, 100, 136 Hz (Plath 74, 98, 136) and in the rim at 58, 80, 112 (56, 80, 114): the second and third within 1.6 %, the first 3 to 6 % high, where `crown_freq` (fitted on another board) stands. The real part at keys 96–103 falls back to Plath's.

| | clamped | ledge, 1500 |
|---|---|---|
| distance to the commercial D | 8.07 | 9.07 |
| bass / middle / treble / top | 7.07 / 8.64 / 9.78 / 6.33 | 8.31 / 10.22 / 10.73 / 6.38 |
| bench of the real grands | 1.85 | 1.87 |
| bench, by register | 1.05 / 1.23 / 1.56 / 3.15 | 1.10 / 1.19 / 1.71 / 3.13 |
| G#6–D#7, attack at ff (dB; the references −2.9 to −5.1) | +2.4 | −1.3 |
| E7–C8, attack at ff (dB) | −1.4 | +0.8 |
| top unevenness at ff | 3.3 | 4.6 |

Early decay at the bridge against Plath: D6–A#6 now match, C7–D7 about 1.5 times too fast (2.5 to 3 before), D#7–F7 still 2 to 3 times (262 to 307 dB/s against 91 to 154).

The whole board changes, so every key moves a little: the distance to the commercial D grows by 1 (most in the middle), the real grands' bench hardly moves. The distance compares partials key by key, and a new board deals them out again on its resonances: the sets' own unevenness from key to key (partials 2–8 re the fundamental, rms between neighbouring keys, attack at ff) stays the commercial D's, 8.7 → 8.8 in the middle (9.2 clamped), 9.3 → 9.2 in C5–B6 (10.8 clamped); the bias does not move in the middle. One shift is real: D6–D7 lose 3 to 8 dB of peak, and the treble's partials stand higher re its fundamentals (bias +3.0 → +8.7 dB). Kept in the Concert grand after listening against the clamped board with two real pianos beside them (`out/ab_edge/`: an F#6–G7 chromatic run at 100 then 60, rebuilt note by note from Plath's and BiVib's recordings; thirteen single keys C2 to C8 at 100 and 60 with Plath, BiVib and the commercial D). Left: the top's unevenness at ff, the middle's distance to the commercial D, D6–F#6 3 to 5 dB lower than before. D#7–F7's early decay turned out not to be a gap (below).

### D#7–F7's early decay: not a gap (2026-11-17)

At the bridge against Plath, D#7–F7 lost 262 to 307 dB/s over their first 0.1 s, the real grand 91 to 154. The unison's in-phase mode loses only 110 to 170 dB/s (`fundamental_probe`): what the 0.1 s fit caught is a beat. The strings of these keys are 2.7 to 3.1 cents apart at the extremes (`width_mid` 1, `width_treble` 5, `width_curve` 4), 4 to 5 Hz, and partial 1 at the bridge dips to −24 dB at 70–100 ms, then comes back. Plath's bridge dips later (F7 at 150 ms, G7 at 100, D#7 not within 300), but its treble unisons are far out of tune (A6's strings at +20, +36, +41 cents, docs/treble_halo.md): no reference for the beats. The eight grands spread their C6–A6 unisons over 0 to 6 cents, the model over 0 to 3.

Partial 1 at the microphones (close, or Plath's dummy head), ff, mean over D#7, E7, F7:

| | at 100 ms (dB re max) | slope 0.1–1 s (dB/s) |
|---|---|---|
| the model (the ledge) | −20 | 32 to 43 |
| Plath, dummy head | −20 | 22 to 39 |
| Helgesson | −20 | 21 to 31 |
| the commercial D | −13 | 44 to 59 |
| BiVib | −10 | 29 to 50 |

Where it is heard the model stands among the real grands. Narrower treble unisons were tried before and lost the top's attack at 2–4 kHz and its envelope at 0.3 s (docs/treble_tail.md): nothing changed.

## The treble's hole and the board's edge (2026-11-29)

Listening report (2026-11-28): "from B4 to C6 the keys seem less powerful than the others, shorter and set back; D6 and E7 hurt the ears a little."

**Measured.** The 88 keys of the Concert grand at three velocities, against five references measured the same way (Plath's grand, BiVib's, Helgesson's, Liang's Disklavier, the commercial D); the attack's level over its first 100 ms, A-weighted, re each piano's own C3–C5:

| | preset before | references |
|---|---|---|
| F#5–C6 | −6.4 dB | −3 to +6 |
| C#6–D#6 | +8.0 | 0 to +7 |
| F6–F#6 | −6.0 | 0 to +6 |
| jump from key to key, C4–C7 (rms) | 4.5 | 1.9 to 4.2 |

It is the fundamental that is short: partial 2 against partial 1 stands where the references' does.

**What it was.** Tuning the piano a semitone up or down moves the hole with the frequency, not with the key, and the strings' own modes are even from key to key: it is the board. Not a general hole of the board either: averaged over the bridge points of thirty keys its level is flat within 4 dB from 370 Hz to 3 kHz. On a map of bridge point against frequency (`examples/key_levels`, `MATRIX=total`), each bridge point from E5 to C6 has a dip of 10 to 14 dB at its own key's frequency, and none elsewhere. Three things make it together, and taking any one away removes it:

- the edge on its ledge's spring (`clamped` off, `edge_spring` 1500), which at 1 kHz is all but hinged;
- the ribs' feathered ends (`rib_feather`, 15 cm): the treble bridge runs over them;
- the strings' grip on the bridge's top (`strings_grip`).

Microphones, room, case, frame, rim, capo bar, limiter and the engine's shortcuts are not in it.

**The edge, clamped again.** Of the three the edge is the one that is fitted and not measured (1500 N·m/rad per metre, 2026-11-17 above, set on the low resonances); a board is glued on 3 to 5 cm of ledge, and a joint of that width on a rim of that section is two orders of magnitude stiffer than the board's own D·k at 1 kHz. Clamped: F#5–C6 at +0.7 dB, C#6–D#6 at +4.2, jumps of 3.1 dB rms, and C#6–B6 fall by 20 dB in 0.23 s (0.57 before, the references 0.24). The reason for the spring on 2026-11-17, G#6–D#7 loud at the attack, does not show here: −0.3 dB (the references +1.4), their first 10 dB in 0.07 s (0.08 before, the references 0.10).

**The low resonances.** Clamped they stand 8 to 10 % high (84, 110, 153 Hz strung; measured 74, 98, 136). What was tried, the edge clamped:

| | in the rim | strung | from E5 up |
|---|---|---|---|
| measured (Plath 2019) | 56, 80, 114 | 74, 98, 136 | |
| crown 25 Hz | | 79, 106, 150 | as clamped |
| panel's edge 5 mm, crown 20 Hz | 51, 79, 116 | 75, 101, 142 | F#6 +11 dB, C#6 −8 |
| spruce × 0.8, pins 1 to 4 MN/m, crown 32 Hz | 55, 80, 116 | 77, 99, 135 | the hole is back: E5 −7 dB, A5 −7 to −13 |
| no grip, crown 30 Hz | 63, 89, 128 at crown 40 | 77, 101, 135 | no hole |
| **pins 1 MN/m, crown 21 Hz: the preset** | 53, 82, 123 | 76, 101, 141 | no hole |

Without the grip the strung resonances fall in place, and it was the variant preferred at the keyboard. It is not kept: strings do not slide freely over a bridge, and it matches the strung board through two errors that cancel (the board in its rim 10 % high, the third resonance raised by 10 Hz when strung against 22 measured).

**The pins give** (`soundboard.structure.grip_pin_stiffness`, N/m per string, 0: rigid, every other preset bit for bit as before). A string bears on two pins driven into the cap, which bend and bed into the wood before the steel stretches: a stiffness in series with the string's E·A·(1/L + 1/l). A steel pin 2 mm across standing 6 to 8 mm out bends at 3·E·I/l³ ≈ 1 to 2 MN/m; two pins and the wood under them, 1 to 4 MN/m. An estimate, not a measurement. It takes most of the grip away where the strings are short and stiff and little in the bass. The preset takes 1 MN/m, the low end, and 21 Hz of crown, fitted again on the six measured resonances: 4.5 % rms off them (the preset before, about 3 %); the third resonance is the one left high, 4 % strung and 8 % in the rim.

Attack against the preset before, same measure: F#5–C6 −0.9 dB (−6.5), C#6–D#6 −1.2 (+7.9), E6–F#6 −1.4 (−3.4), jumps 3.4 dB rms; the bass within 0.2 dB.

**Left.**
- B5–C#6 stay 4 to 7 dB under the references' median in every variant, and G#5 and C6 5 dB under their neighbours in this one.
- Any change to the board deals each key's level out again by about ±4 dB (twenty-five variants: panel thickness, grain angle, feather, bridge width, softer spruce). Two keys cannot be set right this way without moving their neighbours: what a technician evens out key by key is in docs/technician.md.
- A#4–D#5 fall by 20 dB in 0.36 s against 0.60 for the references, with a fundamental that holds 1 to 3 s: not the board's edge, not looked into.
- C7–A7: the level at 0.5–1.5 s is some 15 dB over the references', and the peaks of E7–A#7 at velocity 115 5 to 10 dB over. Not touched.
- The clamped board in its rim is still some 10 % stiff. Softer spruce sets the resonances right and brings the hole back; the cause is not found.

Tools: `crates/piano-host/examples/key_levels.rs` (each key's fundamental from its bridge point to the stereo mix, without rendering; `BANDS=1`, `MATRIX=total|direct|case|y`) and `key_partials.rs`. A board built with `Soundboard::new` alone misses the strings' hold and grip: `PianoModel::board` is the engine's.
