# Working rules for this project

## Physical plausibility comes first

The piano is a physical model: every value in a preset must stay physically plausible for the instrument it describes.

- A parameter that stands for a real quantity (a stiffness, a thickness, a wood's modulus, a boundary condition, a loss) keeps a value a real piano of that kind could have. State the range you take as plausible and where it comes from (a measurement, a drawing, a published value, an estimate from first principles).
- Do not match one measurement by letting two errors cancel (for instance switching a real effect off to hide a board that is too stiff). Fix the quantity that is wrong, or say that it is not known.
- A real mechanism is never switched off to improve a fit. If it acts too strongly, find what limits it on a real piano and model that.
- A fitted value with no physical reading is allowed only when nothing better exists; it is named as fitted in the parameter's help and in the docs, never presented as measured.
- When the ear prefers a variant that is not physically plausible, keep the plausible variant nearest to it and say what was given up.
- A new parameter is justified physically in its help text: what it is on a real piano, how the model computes it, and how well its value is known.

## Delegating to Opus

When the session runs on Fable, it is good form to delegate to Opus (an agent started with `model: opus`) whatever lies within Opus's reach: wiring a parameter through the crates, a well-specified implementation, tests, docs, searches across the code, a measurement script. Fable keeps what needs its judgement (the design, the physics, reading the measurements, the final review) and checks what comes back before reporting it.
