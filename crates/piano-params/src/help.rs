//! Contextual help of every parameter: what it changes on the piano, in
//! plain words, and how the model implements it. Arrays share one entry
//! ("room.size" covers "room.size[1]"); a test checks that every parameter
//! has one.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Help {
    /// The physical part and what it does to the sound.
    pub what: &'static str,
    /// The model's equations and where the default comes from.
    pub how: &'static str,
}

/// Help of a parameter path (array indices ignored).
pub fn help(path: &str) -> Option<Help> {
    let key = strip_indices(path);
    HELP.iter().find(|h| h.0 == key).map(|&(_, what, how)| Help { what, how })
}

/// "soundboard.mics[1].at[2]" → "soundboard.mics.at".
fn strip_indices(path: &str) -> String {
    let mut out = String::with_capacity(path.len());
    let mut depth = 0;
    for c in path.chars() {
        match c {
            '[' => depth += 1,
            ']' => depth -= 1,
            _ if depth == 0 => out.push(c),
            _ => {}
        }
    }
    out
}

/// (path, what, how)
const HELP: &[(&str, &str, &str)] = &[
    // General
    (
        "a4",
        "Pitch of the A above middle C, which the whole tuning follows. 440 Hz is the modern \
         standard; some orchestras tune to 442, baroque ensembles to 415.",
        "Each key's fundamental is a4·2^((n − 69)/12), shifted by the stretch law. The string \
         masses follow from it (μ = T/(2·L·f0)²), so the instrument is rebuilt.",
    ),
    (
        "limiter",
        "Keeps the output from clipping: loud attacks, the treble's above all, can pass full scale long \
         before the music sounds loud, and clip further down the chain (a harsh crack). On by default. \
         The status bar shows CLIP when samples go over, and how much the limiter takes off.",
        "Without look-ahead (the default) the gain falls at once to what a sample above the ceiling \
         needs: no latency, but a fall of several dB from one sample to the next is a crack. It comes \
         back with a 100 ms time constant, every channel alike (docs/limiter.md).",
    ),
    ("limiter_ceiling_db", "The highest level the limiter lets out.", "Ceiling in dBFS (−1 by default, at most 0)."),
    (
        "limiter_lookahead_ms",
        "How far ahead the limiter sees the peaks: it then lowers the gain smoothly before a peak \
         instead of at once, which keeps a hard-pushed output clean. The sound is delayed by as much. \
         0 (no delay) by default; 1–2 ms when the output is pushed into the limiter, with the \
         compressor above all. Part of the recording chain, not of the piano.",
        "The gain the loudest of the next L + 1 samples needs (a sliding maximum), averaged over \
         L + 1 samples: a ramp that reaches each peak's need at the peak, the output delayed by L \
         samples. At most 5 ms. A change while playing crossfades from the old delay to the new one \
         over 5 ms. The plugin reports the delay to its host when activated; a \
         change while playing reaches the host's compensation at the next activation. An offline \
         export (CLAP) holds the delay at 5 ms whatever this setting, so it stays aligned (docs/limiter.md).",
    ),
    // The recording chain's compressor (piano_core::dynamics, docs/limiter.md).
    (
        "compressor.enabled",
        "A mastering compressor on the output, before the limiter, off by default. It is not a part \
         of the piano: a piano heard in a room, or recorded at one fixed gain, keeps its whole \
         dynamics (soft pieces near −26 LUFS, loud ones near −19, peaks 20 dB above). Records and the \
         system's sounds are louder because they are compressed and limited; this does the same, \
         when asked. With it, give the limiter 1–2 ms of look-ahead.",
        "Feed-forward, every channel alike: the largest sample's level through a static curve \
         (threshold, ratio, 6 dB soft knee), the gain reduction smoothed in dB (attack while it grows, \
         release while it falls), then the make-up gain. On, off and the make-up move over 20 ms (fading \
         out, with the settings it had when on); off, the output is the input bit for bit. A preset that \
         has it on starts with it on. A matter of taste, never a value measured on a piano.",
    ),
    (
        "compressor.threshold_db",
        "Level above which the compressor lowers the gain (dBFS, of the louder channel's samples).",
        "−24 dBFS by default: the attacks of a mezzo-forte piece go over it. Soft knee 6 dB wide.",
    ),
    (
        "compressor.ratio",
        "How hard the compressor squeezes above the threshold: 3 means 3 dB in for 1 dB out.",
        "Below 1 counts as 1 (no compression). 3:1 by default: gentle; 10:1 and above acts as a limiter.",
    ),
    (
        "compressor.attack_ms",
        "How fast the compressor lowers the gain when the level rises over the threshold.",
        "Time constant (ms) of the gain reduction while it grows, 10 ms by default. Shorter catches \
         the hammer's attack too and dulls it; longer lets the attack through to the limiter.",
    ),
    (
        "compressor.release_ms",
        "How fast the compressor gives the gain back when the level falls.",
        "Time constant (ms) of the gain reduction while it falls, 200 ms by default. Shorter brings \
         the decaying notes up (the piano sustains longer than it does); longer can pump.",
    ),
    (
        "compressor.makeup_db",
        "Gain after the compressor, to bring back up what it took off: the louder overall level.",
        "dB, +8 by default, after the compression and before the limiter; it moves over 20 ms.",
    ),
    (
        "output_gain_db",
        "Overall level, like the gain of the microphone preamp. It does not change the tone.",
        "Applied to both channels after the room, smoothed with a 20 ms time constant so that \
         automation does not click. Presets use it to level close and distant microphone set-ups.",
    ),
    // The recording chain's equaliser (piano_core::eq, docs/eq.md).
    (
        "eq.enabled",
        "The equaliser of the recording chain, the desk after the microphones: a low shelf, four \
         bells and a high shelf. It is not a part of the piano and stands for nothing in the \
         instrument; its settings are a matter of taste, or fitted to a recording, never measured on \
         a piano. It must not be used to hide a fault of the instrument's model: a tone that is \
         wrong is fixed where it comes from. On, and flat (every gain 0 dB), by default.",
        "Six bands in series with the RBJ Audio EQ Cookbook's responses, computed as trapezoidal \
         state-variable filters (Zavalishin/Simper, f64), one set per output channel, after \
         everything else the engine does (output gain, noises, body, room), before the limiter. \
         A change applies from its event's frame and ramps over 20 ms, so automation does not \
         click; in this structure the filters' state cannot grow in silence however fast the \
         settings move, so automation cannot make them unstable. A band at exactly 0 dB is not \
         computed once its ramp to flat has run out, nor is the equaliser when this is under 0.5: \
         flat, the output is bit for bit what it is without it. A value that is not finite counts \
         as 0 dB.",
    ),
    (
        "eq.low.freq",
        "Frequency of the equaliser's low shelf (recording chain, not a part of the piano). Raises or lowers everything below this corner, like the bass knob of a desk.",
        "Cookbook low shelf; its frequency is the shelf's midpoint (half the gain). Hz, kept under 0.45 × the sample rate. A matter of taste or fitted to a recording, \
         never measured on a piano.",
    ),
    (
        "eq.low.gain_db",
        "Gain of the equaliser's low shelf: what the desk after the microphones adds or takes off \
         on the shelf. 0 dB by default; not a part of the piano, and not to hide a fault of its model.",
        "dB on the shelf. Exactly 0: the band is not computed at all (the output is unchanged, bit \
         for bit). Coefficients recomputed only when a value changes; a band switched on starts from rest.",
    ),
    (
        "eq.low.q",
        "Slope of the equaliser's low shelf at its corner: higher, steeper, with a bump beyond 0.707.",
        "Cookbook shelf Q (0.707: the steepest without overshoot, the default). A setting of \
         the recording chain, not a measured value.",
    ),
    (
        "eq.b1.freq",
        "Frequency of the equaliser's first bell (recording chain, not a part of the piano). A bell around this frequency (250 Hz by default).",
        "Cookbook peaking filter centred here. Hz, kept under 0.45 × the sample rate. A matter of taste or fitted to a recording, \
         never measured on a piano.",
    ),
    (
        "eq.b1.gain_db",
        "Gain of the equaliser's first bell: what the desk after the microphones adds or takes off \
         at the centre. 0 dB by default; not a part of the piano, and not to hide a fault of its model.",
        "dB at the centre frequency. Exactly 0: the band is not computed at all (the output is unchanged, bit \
         for bit). Coefficients recomputed only when a value changes; a band switched on starts from rest.",
    ),
    (
        "eq.b1.q",
        "Width of the equaliser's first bell: higher, narrower.",
        "Cookbook Q: 1 (the default) spans about 1.4 octaves between the half-gain points. A setting of \
         the recording chain, not a measured value.",
    ),
    (
        "eq.b2.freq",
        "Frequency of the equaliser's second bell (recording chain, not a part of the piano). A bell around this frequency (800 Hz by default).",
        "Cookbook peaking filter centred here. Hz, kept under 0.45 × the sample rate. A matter of taste or fitted to a recording, \
         never measured on a piano.",
    ),
    (
        "eq.b2.gain_db",
        "Gain of the equaliser's second bell: what the desk after the microphones adds or takes off \
         at the centre. 0 dB by default; not a part of the piano, and not to hide a fault of its model.",
        "dB at the centre frequency. Exactly 0: the band is not computed at all (the output is unchanged, bit \
         for bit). Coefficients recomputed only when a value changes; a band switched on starts from rest.",
    ),
    (
        "eq.b2.q",
        "Width of the equaliser's second bell: higher, narrower.",
        "Cookbook Q: 1 (the default) spans about 1.4 octaves between the half-gain points. A setting of \
         the recording chain, not a measured value.",
    ),
    (
        "eq.b3.freq",
        "Frequency of the equaliser's third bell (recording chain, not a part of the piano). A bell around this frequency (2.5 kHz by default).",
        "Cookbook peaking filter centred here. Hz, kept under 0.45 × the sample rate. A matter of taste or fitted to a recording, \
         never measured on a piano.",
    ),
    (
        "eq.b3.gain_db",
        "Gain of the equaliser's third bell: what the desk after the microphones adds or takes off \
         at the centre. 0 dB by default; not a part of the piano, and not to hide a fault of its model.",
        "dB at the centre frequency. Exactly 0: the band is not computed at all (the output is unchanged, bit \
         for bit). Coefficients recomputed only when a value changes; a band switched on starts from rest.",
    ),
    (
        "eq.b3.q",
        "Width of the equaliser's third bell: higher, narrower.",
        "Cookbook Q: 1 (the default) spans about 1.4 octaves between the half-gain points. A setting of \
         the recording chain, not a measured value.",
    ),
    (
        "eq.b4.freq",
        "Frequency of the equaliser's fourth bell (recording chain, not a part of the piano). A bell around this frequency (6 kHz by default).",
        "Cookbook peaking filter centred here. Hz, kept under 0.45 × the sample rate. A matter of taste or fitted to a recording, \
         never measured on a piano.",
    ),
    (
        "eq.b4.gain_db",
        "Gain of the equaliser's fourth bell: what the desk after the microphones adds or takes off \
         at the centre. 0 dB by default; not a part of the piano, and not to hide a fault of its model.",
        "dB at the centre frequency. Exactly 0: the band is not computed at all (the output is unchanged, bit \
         for bit). Coefficients recomputed only when a value changes; a band switched on starts from rest.",
    ),
    (
        "eq.b4.q",
        "Width of the equaliser's fourth bell: higher, narrower.",
        "Cookbook Q: 1 (the default) spans about 1.4 octaves between the half-gain points. A setting of \
         the recording chain, not a measured value.",
    ),
    (
        "eq.high.freq",
        "Frequency of the equaliser's high shelf (recording chain, not a part of the piano). Raises or lowers everything above this corner, like the treble knob of a desk.",
        "Cookbook high shelf; its frequency is the shelf's midpoint (half the gain). Hz, kept under 0.45 × the sample rate. A matter of taste or fitted to a recording, \
         never measured on a piano.",
    ),
    (
        "eq.high.gain_db",
        "Gain of the equaliser's high shelf: what the desk after the microphones adds or takes off \
         on the shelf. 0 dB by default; not a part of the piano, and not to hide a fault of its model.",
        "dB on the shelf. Exactly 0: the band is not computed at all (the output is unchanged, bit \
         for bit). Coefficients recomputed only when a value changes; a band switched on starts from rest.",
    ),
    (
        "eq.high.q",
        "Slope of the equaliser's high shelf at its corner: higher, steeper, with a bump beyond 0.707.",
        "Cookbook shelf Q (0.707: the steepest without overshoot, the default). A setting of \
         the recording chain, not a measured value.",
    ),
    (
        "una_corda_softening",
        "How much softer the tone gets with the left (una corda) pedal. The pedal shifts the whole \
         action sideways: a hammer with three strings strikes two of them, and every hammer meets \
         fresh felt that the strings have not grooved and hardened.",
        "With the soft pedal at s (CC 67, 0–1) and the shift h (una corda shift), the first \
         string of each trichord gets (1 − h·s) of the hammer force, the felt stiffness Q0 is \
         multiplied by 1 − softening·h·s, and the top felt is deeper by half that (+30 % at 0.6, \
         h·s = 1): the hard core is reached later. Read at each strike.",
    ),
    (
        "una_corda_shift",
        "What the left pedal does. On a grand (1) it shifts the action so that a hammer with \
         three strings strikes two of them (the two strings of a bass key, wider apart, stay \
         under it); on an upright (0) it does not shift anything, it moves the hammers closer to \
         the strings instead (see half blow).",
        "The first string of each trichord gets (1 − shift·s) of the hammer force, and \
         the felt softening is applied with shift·s, for the soft pedal at s (CC 67, 0–1).",
    ),
    (
        "half_blow",
        "How much quieter the left pedal of an upright plays: it moves the hammers closer to the \
         strings, so they travel less and strike more slowly. 0 on a grand.",
        "Hammer speed × (1 − half_blow·s), soft pedal at s. 0.1 matches a commercial modelled \
         piano's upright (−1 dB, timbre nearly unchanged).",
    ),
    (
        "mute_felt",
        "The middle pedal of many uprights lowers a strip of felt between hammers and strings, \
         for practising quietly: a muffled, felty tone. This is the strip's thickness; 0 makes \
         the middle pedal a sostenuto, as on a grand.",
        "While CC 66 is down, new strikes go through a strip of t mm in series with the felt: Q0 × \
         min(1, 0.09/t), hysteresis × 3, core reached t mm later. An estimate (no reference).",
    ),
    (
        "repetition_time",
        "An upright repeats a note more slowly than a grand: it lacks the grand's double \
         escapement, so the key must come back almost all the way up before the hammer can be \
         thrown again. A note played again sooner than this after its key's release comes out \
         weaker. 0: a grand, no limit.",
        "Hammer speed × (floor + (1 − floor)·smoothstep(Δt/T)), Δt from the note-off to the \
         next note-on of the same key (0 when there was no note-off). Uprights repeat up to \
         ≈ 7 notes/s against ≈ 14 for a grand; 0.06 s is an estimate.",
    ),
    (
        "repetition_floor",
        "How strong a note played again at once is, on an upright: never silent, only weaker.",
        "Share of the hammer speed at Δt = 0 (0.5: about −8 dB).",
    ),
    // Velocity
    (
        "velocity.vmin",
        "Speed of the hammer for the softest key press (MIDI velocity 1). Lower: a quieter, \
         duller pianissimo.",
        "Hammer speed = vmin·(vmax/vmin)^(t^curve), t = (velocity − 1)/126. Read at each note-on.",
    ),
    (
        "velocity.vmax",
        "Speed of the hammer for the hardest key press (velocity 127). Higher: a louder and much \
         brighter fortissimo, since a fast hammer squeezes its felt harder.",
        "Upper end of the velocity map (see the curve). The defaults, 0.26–4.4 m/s with curve \
         0.75, follow two Disklavier grands within 1–2.5 dB (tools/velocity_fit.py), and keep \
         velocity 100 at 2.8 m/s, where the felt was set on the brightness of attack and \
         sustain (docs/brightness.md).",
    ),
    (
        "velocity.curve",
        "Shape of the velocity response: lower spreads the soft end (pianissimo quieter, \
         more room between pp and p), 1 spreads it evenly.",
        "Exponent on t in the velocity map: 1 is the exponential, logarithmic map of recording \
         pianos (Goebl & Bresin 2003); 0.75 fits two Disklavier grands (BiVib, Liang), whose \
         level falls faster at the soft end.",
    ),
    // Hammer
    (
        "hardness",
        "Voicing: how hard the hammer felt is. Harder felt gives a brighter, more percussive tone, \
         softer felt a rounder, mellower one. Technicians voice a piano by needling or hardening \
         the felt.",
        "Multiplies the felt stiffness Q0 of every key in F = Q0·u^p (u: felt compression in mm), \
         from Stulov's measured hammers (ICA 2009). The default 0.3 makes the top felt softer than \
         his; the hard core underneath gives the bite at forte (docs/middle_highs.md).",
    ),
    (
        "hardness_slope",
        "How quickly the hammers get harder from middle C to the top. Treble hammers are smaller \
         and harder; more slope brightens the upper register.",
        "Q0 ×= e^(slope·(key − 40)) above C4 (key 40, counting A0 as 1), on top of the growth of \
         Stulov's fit, e^(0.045·key).",
    ),
    (
        "hardness_slope_bass",
        "The same, from middle C down to the lowest key. Positive values make the bass hammers \
         softer than the middle ones, negative values harder.",
        "Q0 ×= e^(slope·(key − 40)) below C4.",
    ),
    (
        "hardness_slope_top",
        "Extra hardness of the top octave and a half's hammers, which voicers harden so that the \
         highest notes ring out.",
        "Q0 ×= e^(slope·(key − 64)) above C6, on top of hardness_slope (docs/top_level.md).",
    ),
    (
        "core_hardness",
        "Hammer felt is denser inside than outside. Played softly, only the soft outer felt is \
         squeezed and the tone is round; played harder, the hammer works into denser felt and \
         the tone brightens. This is how dense the inside is (0: one uniform felt).",
        "Adds Q_core·(u − d)^p_core to the felt force, with Q_core = core_hardness × Stulov's Q0 \
         of the key (whatever the voicing of the top felt). With d = 0 and p_core above the top \
         felt's exponent, the felt is graded: it stiffens continuously (default 2, p_core 7, \
         docs/felt.md). With d > 0 it is a two-layer hammer whose core is reached past d \
         (docs/presence.md).",
    ),
    ("core_p", "How fast the felt stiffens as it is compressed (graded felt), or how abruptly the core resists (two layers).", "Exponent p_core of the inner term Q_core·(u − d)^p_core."),
    (
        "core_depth_bass",
        "Two-layer hammer only: thickness of soft felt over a hard core on the lowest hammer (A0). \
         Thicker: it takes a harder stroke to get the bright bite. 0: a graded felt.",
        "Top-felt depth d (mm) at A0, linear to the middle value at C4. The una corda deepens it.",
    ),
    (
        "core_depth_mid",
        "Two-layer hammer only: thickness of soft felt over the core at middle C.",
        "Depth d (mm) at C4, the joint of the two linear segments (A0–C4, C4–C8).",
    ),
    ("core_depth_treble", "Two-layer hammer only: thickness of soft felt over the core on the highest hammer (C8).", "Depth d (mm) at C8, linear from C4."),
    (
        "p_bass",
        "Makes the bass hammers more nonlinear: rounder when played softly, biting when played \
         hard.",
        "Added to the felt exponent p, growing linearly from 0 at C4 to p_bass at A0. Negative \
         values take it down: a sharper attack when played softly, less contrast with loud playing.",
    ),
    (
        "p_offset",
        "How fast the felt stiffens as it is squeezed, on every key. Higher values widen the gap \
         between the soft and the loud timbre.",
        "Added to Stulov's exponent p = 3.7 + 0.015·key of the top felt (published values 2–5).",
    ),
    (
        "hysteresis",
        "Felt does not spring back the way it was squeezed: it keeps some of the energy. More \
         hysteresis gives a rounder tone and a softer rebound.",
        "Multiplies Stulov's hysteresis time α in F = Q0·[u^p + α·d(u^p)/dt]. The contact solver \
         uses its linearised form, which only removes energy (passive by construction).",
    ),
    (
        "contact_width_scale",
        "Width of the felt that touches the string. A wide patch cannot excite very short waves \
         on the string: fewer high harmonics, a softer tone.",
        "Scales the contact width (8 mm at A0 to 4 mm at C8). Partial k is struck with \
         sin(kπ·x0)·sinc(kπ·w/2L): a spatial low-pass.",
    ),
    (
        "hammer_mass_scale",
        "Weight of the hammers. Light hammers (fortepianos, small uprights) bounce off the strings \
         sooner: a thinner, quicker attack; heavy ones stay longer on the strings and give a \
         fuller, rounder tone.",
        "Multiplies Stulov's hammer masses (11 g at A0 down to 5.3 g at C8). The contact solver \
         integrates m·x'' = −F, so at a given speed the strike's energy and duration grow with \
         the mass.",
    ),
    (
        "shank_share",
        "The hammer's shank bends. In the treble the short blow meets the hammer head almost \
         alone, which gives the top notes their strength; in the bass the whole hammer follows. \
         Share of the hammer's mass in its shank (0: a rigid hammer).",
        "The head (1 − share of the mass) is linked to the shank's effective mass by a spring and \
         a dashpot; both start at the hammer speed (docs/top_level.md).",
    ),
    ("shank_freq", "How stiff the shank is in the top: the frequency at which the head swings against it, from C6 up.", "Frequency (Hz) of the head-against-shank mode from C6 up, k = m_r·(2πf)² with m_r the reduced mass."),
    (
        "shank_freq_mid",
        "How stiff the shank is up to C5. Too supple, the head swings back against the string as the wave returns from the bridge, and a few keys of the middle buzz at the attack.",
        "Frequency (Hz) of the head-against-shank mode up to C5, geometric to the top's at C6.",
    ),
    ("shank_loss", "Damping of the shank's swing.", "Loss factor of the head-against-shank mode (c = loss·m_r·2πf)."),
    (
        "strike_ratio_spread",
        "How far each hammer strays from the line where it should strike, as a real action \
         regulated by hand: at 0 every key strikes on the law, and a partial whose node falls \
         there is lost on a whole run of keys.",
        "Rms over the keyboard (share of the length) of a fixed offset per key added to the strike \
         law, the same at every build. A real concert grand reads 0.0005–0.001 at its bridge from \
         A0 to C#3.",
    ),
    (
        "strike_ratio_top",
        "How much nearer the end of the string the hammers strike at the very top of the keyboard.",
        "Share of the length taken off `strike_ratio` at C8, linearly from C6. A real grand's \
         C8 hammer is set between 1/12 and 1/17 of the speaking length for the fullest tone \
         (Conklin): `strike_ratio` less 1/12 to `strike_ratio` less 1/17, with 0.1215 from \
         0.0382 to 0.0626. The hammers' spread and the technician's table move the C8 actually \
         played from that law, and it too must stay within the range (the parameter search \
         checks both). Beyond that the felt, some 4 mm wide at the top, comes to the capo bar.",
    ),
    (
        "hammer_mass_slope",
        "Makes the hammers grow lighter or heavier against their usual masses along the keyboard.",
        "Added to `hammer_mass_scale` per key above C4, taken off below.",
    ),
    (
        "strike_ratio",
        "Where the hammer hits the string, as a share of its length from the tuning-pin end. Near \
         1/8 it barely excites the 8th partial, which would sound harsh; closer to the end the \
         tone gets brighter and thinner, further in rounder.",
        "Strike point x0 = ratio·L up to C6, moving 0.05 closer to the agraffe by C8. Partial k is \
         struck with sin(kπ·x0/L) (times the felt-width sinc): partials with a node at the strike \
         point are not excited.",
    ),
    // Tuning
    (
        "inharmonicity.a_bass",
        "Steel strings are stiff, so their overtones are a little sharp of exact multiples of \
         the fundamental: this gives the piano its slightly metallic colour. This sets how fast \
         that inharmonicity falls from the lowest key towards the middle.",
        "B(n) = e^(a_bass·n + b_bass) + e^(a_treble·n + b_treble) (Rigaud, David & Daudet 2013), \
         partial k at k·f0·√(1 + B·k²). Fitted on Salamander's Yamaha C5 (rms 0.07 in log B).",
    ),
    ("inharmonicity.b_bass", "Inharmonicity of the bass strings: higher, more 'metallic' and more out-of-tune overtones in the bass.", "Offset of the bass exponential of B(n) (natural log)."),
    (
        "inharmonicity.a_treble",
        "How fast inharmonicity grows towards the top. Short, thick treble strings are very \
         stiff.",
        "Slope of the treble exponential of B(n).",
    ),
    ("inharmonicity.b_treble", "Inharmonicity of the treble strings.", "Offset of the treble exponential of B(n) (natural log)."),
    (
        "stretch.a_t",
        "Tuners stretch the octaves: the treble is tuned sharp and the bass flat of equal \
         temperament, so the octaves sound pure despite the sharp overtones. Amount of stretch \
         in the treble.",
        "Stretch in cents: a_t·e^(k_t·(n − 69)) − a_b·e^(−k_b·(n − 69)) + c. Fitted on Salamander, \
         C8 excluded (rms 2 cents): −16 cents at A0, +25 at C8.",
    ),
    ("stretch.k_t", "How quickly the treble stretch builds up towards the top.", "Rate k_t of the treble exponential (per key)."),
    ("stretch.a_b", "Amount of stretch (flattening) in the bass.", "Amplitude a_b of the bass exponential (cents)."),
    ("stretch.k_b", "How quickly the bass stretch builds up towards the bottom.", "Rate k_b of the bass exponential (per key)."),
    ("stretch.c", "Offset of the whole tuning around A4 (cents).", "Constant term c of the stretch law."),
    (
        "temperament.kind",
        "How the twelve notes of the octave are tuned against each other. Equal temperament (0) makes \
         every key alike; the older ones keep some keys purer and others rougher, as music was \
         played before the 19th century: 1 Werckmeister III, 2 Kirnberger III, 3 Vallotti, \
         4 Young II, 5 quarter-comma meantone, 6 sixth-comma meantone, 7 Pythagorean, 8 custom.",
        "Set by how each fifth of the circle is narrowed from pure (3:2): Werckmeister III, C–G, \
         G–D, D–A and B–F# by ¼ Pythagorean comma; Kirnberger III, C–G … A–E by ¼ syntonic \
         comma and F#–C# by the schisma; Vallotti, F–C … E–B by ⅙ Pythagorean comma; Young II, \
         C–G … B–F# likewise; the meantones, eleven fifths by ¼ or ⅙ syntonic comma and the \
         wolf G#–Eb; Pythagorean, eleven pure fifths and the wolf. A4 keeps its pitch; the \
         stretch adds on top (docs/temperaments.md).",
    ),
    (
        "temperament.key",
        "The note the temperament is built on (0 = C … 11 = B): the keys around it in the circle \
         of fifths sound purest. C for the usual tables.",
        "Shifts the note classes' offsets by this many semitones.",
    ),
    (
        "temperament.cents",
        "A temperament of your own (temperament 8): how far each note lies from equal temperament, \
         in cents (a hundredth of a semitone), from the note it is laid on upwards. Dragging a \
         note on the Tuning page's wheel makes one from the temperament shown.",
        "Offsets of the note `temperament.key` names and the eleven above it; A is brought back \
         to A4's pitch.",
    ),
    // Strings
    (
        "losses.b1_slope",
        "How much faster notes die away towards the treble, from the strings' own losses (air \
         drag, internal friction). The soundboard adds its own.",
        "Intrinsic decay rate σ = b1_floor·w(n) + e^(b1_slope·n + b1_offset + top(n)) + b2·f² \
         (1/s), the T60 being 6.9/σ. Fitted on the ESPRIT aftersound of Salamander, then lowered \
         on the long sustain (docs/long_sustain.md).",
    ),
    ("losses.b1_offset", "Overall sustain of the notes: lower values ring longer.", "Offset of the log-linear term of σ."),
    (
        "losses.b2",
        "How much faster the high overtones die than the fundamental: higher values make the \
         sound darken sooner as it decays.",
        "Frequency term b2·f² of σ. 6e-8 from eight real grands' sustain (docs/top_treble.md); \
         1e-7, set against Salamander (docs/sustain.md), cut the treble's upper partials short.",
    ),
    (
        "losses.b1_floor",
        "Extra losses of the wound bass strings (copper wire wound around the steel core rubs \
         on itself).",
        "Added to σ below `wound_until`, fading over the octave above. 0.2 /s puts the bass \
         envelopes within 1 dB of Salamander.",
    ),
    ("losses.wound_until", "Highest key with wound strings.", "MIDI note where the b1_floor term starts fading (gone an octave higher)."),
    (
        "losses.top_slope",
        "Extra losses of the top strings, which have no dampers: higher values shorten what \
         rings on after the keys are released, and the notes' own slow tail.",
        "σ's log-linear term gains top_slope·(n − top_from) above top_from. 0 by default: real \
         top strings keep a slow aftersound (docs/top_treble.md); 0.05 (×1.8 at C7) was set \
         against a commercial modelled piano's release ring (docs/release_ring.md).",
    ),
    ("losses.top_from", "Key from which the top strings lose energy faster.", "MIDI note where top_slope starts."),
    (
        "losses.winding",
        "Losses of the lowest strings' copper winding: higher values make the low bass's bright, \
         metallic ring after the attack die away sooner.",
        "Loss factor η: every partial loses ½·η·ω, full at A0 (double-wound strings), fading out \
         linearly to `winding_until`. 0: none (docs/bass_metal.md).",
    ),
    ("losses.winding_until", "Key where the winding losses have faded out.", "MIDI note."),
    (
        "losses.b2_top",
        "How fast the high overtones of the top strings die, when it differs from the rest of the \
         keyboard: higher values make the top darken sooner as it decays.",
        "Replaces b2 from `b2_top_from` up, coming in linearly over the octave below. 0: b2 on \
         every key (docs/bass_gaps.md).",
    ),
    ("losses.b2_top_from", "Key from which the top strings have their own overtone losses.", "MIDI note where b2_top holds in full."),
    (
        "losses.b2_high",
        "Overtone losses of the top octaves, apart from the middle's: lower lets the highest strings ring on as real ones do.",
        "Coefficient (s) of the frequency term from b2_high_from up, coming in over the octave below. 0: none.",
    ),
    ("losses.b2_high_from", "Key from which the top octaves have their own overtone losses.", "MIDI note where b2_high holds in full."),
    (
        "losses.physical",
        "The strings lose their overtones as steel wire does, to the air around it and inside \
         the metal, each string by its own thickness, mass and stiffness, instead of by the \
         keyboard zones of b2, b2_top and b2_high.",
        "On: above the key's fundamental the growth of the b2 terms gives way to Valette and \
         Cuesta's law, Q^-1 = Q_air^-1 + Q_ve^-1 + Q_te^-1 and sigma = pi f / Q; the \
         fundamental keeps its rate (b1 + b2 f0^2). Off: b2 as before (docs/sustain.md).",
    ),
    (
        "losses.air_scale",
        "How much the air around the strings slows them: higher values darken the sustain a \
         little, more on the thin treble strings.",
        "Scale on the air term sigma = R / (2 mu), R = 2 pi eta + 2 pi d sqrt(pi eta rho f), \
         d the outer diameter. 1: a cylinder in still air (physical on).",
    ),
    (
        "losses.delta_ve",
        "Losses of the steel as the strings bend: they grow fast with the overtone, most on \
         the stiff treble strings.",
        "Loss angle times the bending share of the partial's energy (about B n^2): sigma = pi \
         f delta_ve x/(1 + x). 4.5e-3 from a steel guitar string (Issanchou et al. 2017), \
         physical on.",
    ),
    (
        "losses.q_te",
        "Losses inside the steel that take the same share of every overtone's energy per \
         cycle: higher values make the high overtones die sooner than the low ones.",
        "Constant loss factor: sigma = pi f q_te. 2.03e-4 from a steel guitar string \
         (Issanchou et al. 2017), physical on.",
    ),
    (
        "scale.len_c8",
        "Speaking length of the highest string (C8), between its two bearing points.",
        "Lengths grow by `ratio_per_octave` per octave down to `break_note`. This generic 2 m \
         grand scale is a placeholder, not a measured one. With the tension and the pitch it \
         sets each string's mass: μ = T/(2·L·f0)².",
    ),
    ("scale.ratio_per_octave", "How much longer the strings get per octave down (2 would be the ideal, pure length scaling).", "Length ratio per octave from C8 to the break note."),
    (
        "scale.break_note",
        "Where the strings stop lengthening at the ideal rate: below, a grand's case is too short, \
         so the bass strings are shorter and made heavier by winding.",
        "Below this note the length goes linearly to `len_a0`.",
    ),
    ("scale.len_a0", "Speaking length of the lowest string (A0).", "End of the foreshortened bass segment (m)."),
    (
        "scale.tension",
        "Tension of each string (typically 700–900 N). Heavier, tenser strings push harder on \
         the bridge.",
        "The same T on every string. With L it sets μ, the bridge coupling (T/L)·Y, the damper \
         impedance √(T·μ) and the hammer's modal masses.",
    ),
    (
        "scale.wound_lengths_by_key",
        "Gives the wound bass strings their own lengths, from the curve below, instead of a \
         straight line down to the lowest string.",
        "Below `break_note`, replaces the line to `len_a0` (docs/steinway_d.md).",
    ),
    (
        "scale.wound_length_curve",
        "Length of each key's wound strings, when they follow a curve: on a concert grand they \
         shorten towards the plain wire, whose first string is much longer than the last wound one.",
        "Pairs of MIDI note and speaking length (m), ascending, interpolated linearly; default: the \
         lengths measured on the Steinway D of RT-425.",
    ),
    (
        "scale.tension_by_key",
        "Gives each key its own string tension, from the curve below, instead of one tension for \
         the whole keyboard.",
        "Replaces `tension` and the unison's `load_ramp` (docs/steinway_d.md).",
    ),
    (
        "scale.tension_curve",
        "Tension of each key's strings, when they follow a curve: the bass wound strings of a \
         concert grand carry more than twice the tension of its plain wire.",
        "Pairs of MIDI note and tension (N), ascending, interpolated linearly; default: the Steinway \
         D of RT-425, fitted on six measured strings.",
    ),
    (
        "unison.bichord_from",
        "Lowest key with two strings (below: one heavy wound string per key).",
        "MIDI note. The strings of a key are coupled through the bridge (Weinreich 1977): double \
         decay and beating.",
    ),
    ("unison.trichord_from", "Lowest key with three strings.", "MIDI note."),
    (
        "unison.width_mid",
        "The strings of a key are never exactly in tune with each other. This slight mistuning \
         gives the piano's sustained, shimmering 'aftersound'; too much and notes sound out of \
         tune or honky-tonk. Spread up to middle C.",
        "Spread between the extreme strings (cents) up to C4, growing quadratically to \
         `width_treble` at C8; each key gets an irregular but fixed pattern. 1 cent puts the \
         aftersound 13–17 dB below the prompt sound (docs/long_sustain.md).",
    ),
    ("unison.width_treble", "Mistuning spread of the strings at the top key (C8).", "Spread (cents) at C8; calibrated on the ESPRIT statistics of Salamander."),
    (
        "unison.width_curve",
        "How the strings' mistuning grows from the middle to the top key: higher keeps the octaves \
         above C4 truer and the top as wide.",
        "Exponent of width_mid + (width_treble − width_mid)·t^curve, t from 0 at C4 to 1 at C8 (2: quadratic).",
    ),
    (
        "unison.width_bass",
        "The low keys' strings tuned closer to each other than the middle's: a tuner clears the \
         beats he hears, and in the bass those are the beats of high partials, many times faster \
         than the fundamental's. 0 leaves the middle's spread down to the lowest key.",
        "Spread between the extreme strings (cents) up to `width_bass_until`, then key by key to \
         `width_mid` at C4; 0: off. A real concert grand's partials of F1-B2 show no null in five \
         seconds: under 0.15 cent (docs/bass_unisons.md).",
    ),
    ("unison.width_bass_until", "Highest key that keeps the low keys' spread.", "MIDI note; above it the spread goes to `width_mid` at C4."),
    (
        "unison.hit_spread",
        "The hammer never hits the strings of a key exactly evenly. The uneven part sets them \
         swinging against each other, which feeds the long aftersound.",
        "Relative spread of the force share each string gets (0: equal), a zero-mean pattern \
         rotated per key. Set on the aftersound level of the treble (docs/sustain.md).",
    ),
    (
        "unison.soft_exponent",
        "A soft blow touches the strings of a key less evenly than a hard one, so soft notes \
         keep their upper partials longer. 0: the same unevenness at every speed.",
        "Spread = hit_spread·(soft_speed/v)^exponent, capped at 1 (v: hammer speed). Set on the \
         early decay of the middle's upper partials at pp and ff on eight real grands \
         (docs/release.md).",
    ),
    (
        "unison.height_spread",
        "The strings of a key never lie exactly level: a slow hammer reaches them one after the \
         other.",
        "Height spread (m) of a unison's strings: string j takes no hammer force until \
         h_j·spread/v (h_j in 0…1, irregular per key, v the hammer speed) (docs/release.md).",
    ),
    (
        "unison.b_spread",
        "The strings of a key do not have quite the same stiffness (wire diameter, lengths a few \
         millimetres apart): their upper partials drift apart while the fundamentals stay in tune.",
        "Rms of each string's relative departure from the key's inharmonicity B, zero mean within \
         the unison, fixed per key and string; the first partial stays where the tuning puts it. \
         0: one B for all (docs/sustain.md).",
    ),
    (
        "unison.strike_spread",
        "The strings of a key are not struck at quite the same point: a partial the hammer \
         cannot excite on one string is excited a little on the others.",
        "Rms (share of the length) of each string's fixed offset from the key's strike point, \
         zero mean within the unison; single strings keep the key's point.",
    ),
    (
        "unison.load_ramp",
        "Where a key gets a second or a third string, the strings start a little slacker and \
         reach their full tension over this many keys. More: the first double and triple \
         strings of the bass ring longer.",
        "Semitones; the first bichord and trichord carry (n−1)/n of the scale's tension per \
         string, so the key's load on the bridge, Σ √(T·μ), does not jump. 0: full tension \
         everywhere (docs/bass_metal.md).",
    ),
    ("unison.soft_speed", "Hammer speed at which the unevenness is `hit_spread`; slower blows are more uneven.", "Reference speed (m/s) of the soft-blow law."),
    (
        "bridge.g_1k",
        "How easily the strings move the bridge, when no soundboard is modelled. More mobility: \
         louder but shorter notes.",
        "Only used without a soundboard. Bridge admittance G(f) = g_1k·(f/1 kHz)^slope (s/kg), \
         Im Y = b_over_g·G; measured on Salamander from the prompt/aftersound decays.",
    ),
    ("bridge.slope", "How the bridge mobility changes with frequency (no soundboard).", "Exponent of G(f)."),
    ("bridge.b_over_g", "Springiness of the bridge relative to its losses (no soundboard): shifts the strings' pitch slightly and changes their beating.", "Im Y / Re Y."),
    // Polarisation
    (
        "polarization.enabled",
        "Strings vibrate up-and-down and sideways. The sideways motion barely moves the bridge, \
         so it rings much longer: part of the piano's long sustain, even on one-string notes.",
        "Doubles the oscillators of each partial (vertical and horizontal) in the coupled unison \
         system.",
    ),
    (
        "polarization.h_coupling",
        "How much the bridge gives sideways, relative to up-and-down. Low: the sideways motion \
         rings long and quietly.",
        "ε_H/ε_V at C4 (it follows `slope` from there). 0.3 keeps the middle's fundamentals at \
         the real grands' level at 1 s (docs/fundamental_sustain.md).",
    ),
    (
        "polarization.cross",
        "How much energy passes between the two directions of vibration (bridge rocking, oblique \
         string ends): it slowly transfers the loud up-and-down motion into the long sideways one.",
        "ε_X/ε_V. The bridge stays passive only if ε_X² ≤ ε_V·ε_H, so it is clamped at \
         √h_coupling; the default sits at that limit.",
    ),
    ("polarization.detune_cents", "Pitch difference between the sideways and up-and-down vibrations (the string's ends hold it differently in each direction).", "Horizontal minus vertical frequency (cents)."),
    ("polarization.radiation", "How much of the sideways vibration is heard.", "Output weight of the horizontal bridge force (vertical = 1)."),
    ("polarization.hammer_tilt", "How much the hammer also pushes the strings sideways.", "Share of each string's hammer force on its horizontal oscillator."),
    (
        "polarization.smooth",
        "Whether the sideways vibration feels the soundboard's resonances. Higher: a note sitting on \
         a board resonance keeps its long, quiet sideways ring instead of losing it with the loud \
         start.",
        "ε_H = h·((1 − s)·ε_V + s·ε_ref), ε_ref the board's smooth point mobility (infinite plate) \
         × T/L. ε_X = (cross/√h)·√(ε_V·ε_H), clamped passive. 0: ε_H follows the key's vertical \
         admittance.",
    ),
    (
        "polarization.slope",
        "How the sideways give of the bridge changes with pitch. Positive: the bridge rocks more \
         easily for high notes.",
        "ε_H grows as (f / 261.63 Hz)^slope; 1 is a bridge rocking on an infinite plate (moment \
         mobility proportional to f).",
    ),
    (
        "polarization.slope_from",
        "Lowest pitch the sideways slope follows; below it the bridge's sideways give stays as there.",
        "Hz; ε_H uses max(f, slope_from) in its slope. 0: none.",
    ),
    (
        "polarization.slope_to",
        "Highest pitch the sideways slope follows; above it the bridge's sideways give stays as there.",
        "Hz; ε_H uses min(f, slope_to) in its slope. 0: none.",
    ),
    (
        "polarization.bass",
        "The bass's own sideways motion: lets the low strings' first partial fall fast, then slowly, as on real grands.",
        "Up to bass_until the hammer's tilt, the horizontal radiation and the cross term take their _bass values, blended into the others over bass_fade keys (docs/body.md).",
    ),
    ("polarization.bass_until", "Last key with the bass's own sideways values.", "MIDI note."),
    ("polarization.bass_fade", "Over how many keys the bass's sideways values blend into the others.", "Keys above bass_until."),
    ("polarization.hammer_tilt_bass", "Share of the hammer's blow acting sideways, in the bass.", "As hammer_tilt, up to bass_until."),
    ("polarization.radiation_bass", "How much of the sideways motion is heard, in the bass.", "As radiation, up to bass_until."),
    ("polarization.cross_bass", "How much the two motions exchange at the bridge, in the bass.", "As cross, up to bass_until; clamped to the passive limit √h_coupling."),
    // Soundboard
    (
        "soundboard.a",
        "Length of the soundboard, along the strings. The soundboard is the large thin spruce \
         panel under the strings: it turns their vibration into sound.",
        "The board is an orthotropic plate a × b clamped in the rim (Warburton's approximation, \
         index m to m + ½), modal: each mode is a damped oscillator driven by the bridge forces \
         and radiating to the mics by the Rayleigh integral.",
    ),
    ("soundboard.b", "Width of the soundboard, across the keyboard.", "Plate size b (m). The modes' frequencies scale as 1/a² and 1/b²."),
    (
        "soundboard.rho_h",
        "Mass of the soundboard per square metre, ribs and bridges included. Heavier: harder for \
         the strings to move, longer but quieter notes.",
        "Surface mass ρh. ρh/D sets the modal density (≈ 1 mode per 20 Hz, Ege 2013), ρh·D the \
         mean mobility 1/(8·√(D·ρh)), calibrated on the decay statistics of Salamander \
         (docs/phase4.md).",
    ),
    ("soundboard.dx", "Stiffness of the board along the strings (the spruce grain runs across the ribs).", "Bending stiffness Dx (N·m) along a."),
    ("soundboard.dy", "Stiffness of the board across the strings.", "Bending stiffness Dy (N·m) along b; H = √(Dx·Dy)."),
    (
        "soundboard.loss_factor",
        "Internal damping of the soundboard. More damping: smoother, less resonant board, \
         shorter notes.",
        "Loss factor η of the modes (Ege et al. 2013: ≈ 2 %), growing with frequency as \
         η·(1 + f/loss_corner).",
    ),
    (
        "soundboard.loss_corner",
        "Above this frequency the board damps more and more. Lower values dull the high \
         frequencies.",
        "Corner of η(f) = η·(1 + f/loss_corner). 700 Hz muffled the 2–8 kHz bands \
         (docs/brightness.md).",
    ),
    (
        "soundboard.loss_low_corner",
        "Below this frequency the board's low modes lose more energy, through its edge into the \
         rim and the case. Higher values: bass fundamentals that fade faster.",
        "η(f) is multiplied by 1 + (loss_low_corner/f)²; 0: no extra loss.",
    ),
    (
        "soundboard.edge_loss",
        "Energy the strings lose into the rim and the case where their bridge runs near the \
         board's edge (the bass). Higher: bass notes that fade faster, the middle untouched.",
        "Conductance (s/kg) added to the bridge mobility, × e^(−d/edge_depth) with d the bridge \
         point's distance to the nearest edge, × 1/(1 + (f/edge_corner)²); it radiates nothing. \
         0: none.",
    ),
    ("soundboard.edge_depth", "How far from the board's edge the rim loss still reaches.", "Decay length (m) of the edge loss's weight e^(−d/edge_depth)."),
    ("soundboard.edge_corner", "Above this frequency the rim loss fades.", "Corner (Hz) of 1/(1 + (f/edge_corner)²)."),
    (
        "soundboard.string_load",
        "The strings at rest under their dampers soak up some of the board's vibration. They \
         smooth its resonances below ≈ 1 kHz, so that neighbouring keys sound more alike. 0: \
         none, 1: the physical estimate.",
        "Each damped string loads the bridge with its characteristic impedance √(T·μ) (a lossy \
         string's input resistance averages to it): mode n gains a damping rate \
         ½·Σ√(T·μ)·Φ_n² over the damped keys, × this scale. At 1: η ≈ 0.07 at 100–200 Hz, \
         0.04 at 200–400 Hz, 0.034 at 400–800 Hz (docs/evenness.md).",
    ),
    (
        "soundboard.string_load_free",
        "How much the strings still calm the soundboard when the sustain pedal lifts the dampers. \
         Free strings take the board's vibration too, and sing it back as resonance. 0: with the \
         pedal down the board rings on its own, a drone on its lowest resonance.",
        "Share of the damped strings' load kept while the pedal lifts the dampers (1: a free \
         string's input resistance averaged over frequency, √(T·μ) as for a damped one). The \
         sympathetic coupling is one-way: this load is the energy the listening strings take from \
         the board (docs/pedal_drone.md).",
    ),
    (
        "soundboard.exact_below",
        "Below this frequency every key drives the soundboard at its own point on the bridge, \
         not at the point standing for its group of keys: neighbouring keys sound more alike. \
         About 4 % more CPU at 1000 Hz. 0: off.",
        "The board modes below it run in a bank of their own, driven through the 16 principal \
         profiles of the keys' drive shapes (99.98 % of them below 1 kHz); each key feeds them \
         with its own weights. The others keep the 16 bridge regions; the sympathetic forces \
         keep them all (docs/evenness.md).",
    ),
    ("soundboard.bridge_mass", "Mass of the bridge where a string crosses it: heavier filters the highs reaching the board.", "Local mass m: the strings see Y/(1 + iω·m·Y), the board receives F/(1 + iω·m·Y). 0: none."),
    (
        "soundboard.bridge_yield",
        "A fitted law: the bridge gives way more under the strings at high frequency than the \
         board's modes do, so the treble's upper partials lose their first loudness quickly and \
         then ring on.",
        "On: adds the conductance yield_conductance x^4/(1 + x^4), x = f/yield_corner, to the \
         admittance the strings see. It damps the strings and radiates nothing. Off: as before \
         (docs/sustain.md, the treble's two stages).",
    ),
    ("soundboard.yield_conductance", "How much the bridge yields at high frequency (bridge_yield on).", "Conductance (s/kg) reached well above yield_corner."),
    ("soundboard.yield_corner", "Where the bridge's yield comes in (bridge_yield on).", "Corner (Hz): the conductance is half its top value there and falls as f^4 below."),
    (
        "soundboard.series_stiffness",
        "Springiness between the string and the bridge (the bridge pins and cap).",
        "Stiffness k in series: adds iω/k to the admittance the strings see.",
    ),
    (
        "soundboard.bridge_stiffness",
        "Stiffness of the bridge, the hardwood beam glued on the board where the strings rest. \
         A stiff bridge spreads each string's push along its length, which smooths the high \
         frequencies.",
        "EI (N·m²): a string's force reaches the board spread (Hann window) over `bridge_spread` \
         bending wavelengths 2π·(EI/(μ·ω²))^¼, capped at 0.5 m. EI = 0 drives the board at a \
         point.",
    ),
    ("soundboard.bridge_line_mass", "Mass of the bridge per metre.", "Line mass μ (kg/m) in the bridge's bending wavelength."),
    ("soundboard.bridge_spread", "Over how much of the bridge a string's push is spread.", "Spread length in bridge bending wavelengths; set with the decays of the upper partials (docs/sustain.md)."),
    (
        "soundboard.impedance_slope",
        "The board is thicker and more ribbed under the treble, so it moves less there. Higher \
         values: a quieter treble that sustains longer.",
        "The impedance under the bridge grows as e^(slope·(key − 60)) above C4, applied to the \
         mode shapes the strings drive. 0.02 (×2.4 at C8) from eight real grands' top-treble \
         decays (docs/top_treble.md); 0.035 was set on Salamander's alone.",
    ),
    (
        "soundboard.impedance_slope_bass",
        "The same towards the bass. A bass side that moves too freely booms like a barrel.",
        "Slope below C4; −0.03 makes the bass side stiffer (docs/bass_radiation.md).",
    ),
    ("soundboard.f_max", "Highest soundboard resonance modelled. Lower values save CPU but lose brilliance.", "Board modes above it are dropped (Hz)."),
    (
        "soundboard.piston_freq",
        "The whole case (board, rim, body) also moves as a block on its legs, at a low \
         frequency: it absorbs the deep bass.",
        "A uniform, heavily damped 'piston' mode below the first clamped one (Hz, 0: none) \
         (docs/bass.md).",
    ),
    ("soundboard.piston_loss", "Damping of that whole-case motion.", "Loss factor of the piston mode."),
    ("soundboard.piston_mass", "Mass moving in that whole-case motion. Lighter: it takes more energy from the bass notes.", "Effective mass (kg); set on the late sustain of the bass (docs/long_sustain.md)."),
    (
        "soundboard.piston_radiation",
        "How much of the whole-case motion is heard (little: air pushed above is returned below).",
        "Radiation relative to a bare board moving alone.",
    ),
    (
        "soundboard.crown_freq",
        "The soundboard is slightly arched (crowned) and pressed down by the strings, which \
         stiffens it like a shell. More crown: its lowest resonances move up.",
        "Elastic foundation: ω² becomes ω² + (2π·crown_freq)² (Hz, 0: flat). Set on the third-octave \
         balance of the bass keys (docs/bass_radiation.md).",
    ),
    (
        "soundboard.treble_bridge",
        "Where the main bridge lies on the soundboard. Where a string drives the board decides \
         which resonances it excites.",
        "Smooth curve (Catmull-Rom) through 5 points [x, y], fractions of the board size, from C8 \
         down to the first note of the main bridge; the points fall at equal steps of keys. The treble end sits in the clamped \
         corner, as on real grands. Board coordinates: x along the strings, from the keyboard \
         end of the board towards the tail; y across, from the treble side (0) to the bass \
         side.",
    ),
    ("soundboard.bass_bridge", "Where the separate bass bridge lies, nearer the middle of the board.", "Its 2 ends [x, y] (fractions of the board size), from the note below `main_bridge_from` down to A0."),
    (
        "soundboard.bass_bridge_bow",
        "How much the bass bridge curves. Real bass bridges are often curved.",
        "Arc of a circle through the bass bridge's two ends, this far (m) from their chord at its \
         middle; positive towards the tail. The keys stay at equal steps along it. 0: straight; \
         a preset that does not set it gets a straight bridge.",
    ),
    (
        "soundboard.main_string_slant",
        "How much the strings of the main bridge lean towards the bass side as they run back from \
         the keys, as on real grands: the tenor's most, the treble's hardly. The bass strings \
         cross over them leaning the other way.",
        "Angle (degrees) from the keyboard's normal at the main bridge's lowest key, falling in \
         equal steps of keys to 0 at C8 (the strings fan). Each string turns about its key's place \
         on the keys' line, 3 cm in front of the board, keeping its length: the main bridge's \
         points move towards the bass side by the string's length times its angle's sine. The \
         frame's agraffes stay at the keys. A string leans no further than keeps its bridge point \
         5 cm inside the board's bass side and front edge; negative angles read as 0. 0: \
         upright strings; a preset that does not set it gets upright strings.",
    ),
    (
        "soundboard.bridge_keys",
        "The bridges as measured on a real piano, key by key: where on the board a few keys' strings \
         cross their bridge. The bridge then runs through these points and every key sits where the \
         real one does, instead of at equal steps between a few points of the bridge.",
        "Up to 24 triples: a key (MIDI note), then its bridge point along and across the board as \
         shares of its length and width (as treble_bridge). The keys below main_bridge_from are the \
         bass bridge's. A bridge with two or more runs through them, a cubic by key (straight on \
         beyond the outermost), and treble_bridge, or bass_bridge and its bow, no longer place that \
         bridge. A key off the keyboard (0): no point.",
    ),
    (
        "soundboard.string_sections",
        "The strings stand in groups, with a gap between two groups where a bar of the iron frame \
         passes, as on a real grand; the hammers and the dampers follow.",
        "Up to 4 pairs: the lowest key (MIDI note) of a section, and the gap (m) below it, across \
         the strings, on top of the usual spacing. On the main bridge the gaps come out of the \
         keys' spacing along it: its two end keys keep their places and the bridge's line does not \
         move. A section that starts at `main_bridge_from` is the break from the bass strings: its \
         gap parts the hammers only. A pair with no gap, or with a key below 22, counts for nothing; a preset that does \
         not set it gets no sections.",
    ),
    ("soundboard.main_bridge_from", "Lowest key on the main bridge; the keys below are on the bass bridge.", "MIDI note."),
    (
        "soundboard.outline",
        "The soundboard's shape. A grand's board follows the curved side of its case and narrows \
         towards the tail; all points at zero: a plain rectangle.",
        "Polygon of 10 points [x, y], fractions of the board size (as the bridges), inside the \
         a × b rectangle; unused points repeat the last one. The rim holds the board along it: \
         its resonances below `outline_below` are the outlined plate's own (docs/outline.md).",
    ),
    (
        "soundboard.rib_spacing",
        "Distance between the ribs glued under the soundboard, across its length. 0: no ribs, a \
         plain plate. With ribs, the high resonances stay between two ribs instead of spreading \
         over the whole board, and reach the player's ears from every angle.",
        "Ribs parallel to the short side, equally spaced along the length (m). Their stiffness \
         is added where they lie and taken away between them (the smeared share is already in \
         `dy`): nothing changes for the long waves; the modes above the frequency where half a \
         bending wave fits between two ribs are confined (docs/board_radiation.md). Acts on the \
         outlined board's own modes, below `outline_below`.",
    ),
    (
        "soundboard.rib_share",
        "How much of the soundboard's stiffness across its length sits in the ribs rather than in \
         the wood between them. 0: no ribs.",
        "Share of `dy` carried by the ribs: each rib's bending stiffness is `rib_share` × `dy` × \
         `rib_spacing` (N·m²).",
    ),
    (
        "soundboard.bridge_beam",
        "The bridges as beams glued on the soundboard: their weight and stiffness along their \
         curve make neighbouring points of a bridge move together. 0: off.",
        "Factor on `bridge_stiffness` (EI, N·m²) and `bridge_line_mass` (kg/m) added along the main \
         and the bass bridge in the outlined board's own modes, below `outline_below`.",
    ),
    (
        "soundboard.rib_jitter",
        "How irregular the ribs are: a real board's ribs are not equally spaced nor alike, which \
         confines its high vibrations between them. 0: equally spaced and alike.",
        "Each rib moves by up to ± half this share of `rib_spacing` and its stiffness varies by up \
         to ± this share (a fixed pseudo-random sequence, mean kept).",
    ),
    (
        "soundboard.structure.enabled",
        "The soundboard as it is built, with its ribs, its bridges and its varying thickness, instead \
         of a uniform plate with averaged stiffness. Computed the first time, then kept on disk.",
        "Below `below`, the board's modes come from a finite-element plate (docs/real_board.md); \
         above, the rectangle's stay, brought to its level at the corner. `rho_h`, `dx` and `dy` \
         then set only those; the impedance slopes and the bridge's spread do not act below.",
    ),
    (
        "soundboard.structure.air",
        "The air on the built board: it weighs on the low modes and takes energy as sound.",
        "Each mode's Rayleigh integral on itself: an added mass and a radiation loss, on top of the \
         wood's. No coupling between modes (docs/real_board.md).",
    ),
    (
        "soundboard.structure.clamped",
        "How the rim holds the board: glued and held at its edge, or free to rotate there.",
        "On: clamped. Off: simply supported, only its transverse movement held, as in the thesis's \
         simulations. The first modes of a real 2.74 m board lie nearer the clamped one.",
    ),
    (
        "soundboard.structure.edge_spring",
        "How hard the rim's glued ledge resists the board's turning at its edge.",
        "N·m/rad per metre of edge, with `clamped` off: 0 lets the edge turn freely (simply supported), \
         a very large value holds it square (clamped).",
    ),
    ("soundboard.structure.step", "Size of the elements of the built board.", "Grid step (m). The cost grows as its inverse cubed."),
    ("soundboard.structure.below", "Up to which pitch the board has its own vibrations.", "Own modes below this frequency (Hz); the rectangle's above."),
    ("soundboard.structure.grain_angle", "Direction of the wood's grain in the board.", "Degrees from the board's length towards the bass side; the D's runs along its main bridge."),
    ("soundboard.structure.spruce_density", "Density of the board's and the ribs' spruce.", "kg/m³."),
    ("soundboard.structure.spruce_el", "Stiffness of the spruce along its grain.", "Young's modulus (Pa)."),
    ("soundboard.structure.spruce_er", "Stiffness of the spruce across its grain: more than ten times less.", "Young's modulus (Pa)."),
    ("soundboard.structure.spruce_g", "Shear stiffness of the spruce in the board's plane.", "Pa."),
    ("soundboard.structure.spruce_nu", "Poisson's ratio of the spruce.", "Major ratio, along the grain."),
    ("soundboard.structure.spruce_gl", "Shear stiffness of the spruce through the board's thickness, along the grain.", "Pa."),
    ("soundboard.structure.spruce_gr", "Shear stiffness of the spruce through the thickness, across the grain: very low.", "Rolling shear (Pa). It softens the board's short waves."),
    ("soundboard.structure.bridge_density", "Density of the bridges' wood.", "kg/m³."),
    ("soundboard.structure.bridge_el", "Stiffness of the bridges along their fibres, which follow their curve.", "Young's modulus (Pa)."),
    ("soundboard.structure.bridge_er", "Stiffness of the bridges across their fibres.", "Young's modulus (Pa)."),
    ("soundboard.structure.bridge_g", "Shear stiffness of the bridges in the board's plane.", "Pa."),
    ("soundboard.structure.bridge_nu", "Poisson's ratio of the bridges' wood.", "Major ratio."),
    ("soundboard.structure.bridge_gl", "Shear stiffness of the bridges through their height, along their fibres.", "Pa."),
    ("soundboard.structure.bridge_gr", "Shear stiffness of the bridges through their height, across their fibres.", "Pa."),
    ("soundboard.structure.plate_center", "Thickness of the board away from the rim.", "Metres."),
    ("soundboard.structure.plate_edge", "Thickness of the board at the rim.", "Metres."),
    ("soundboard.structure.plate_taper", "Over what distance the board thins towards the rim.", "Metres, an exponential."),
    (
        "soundboard.structure.ribs",
        "The ribs glued under the board, across its grain, higher in their middle.",
        "Each: its two ends in normalised plate coordinates, its thickness with the plate at its \
         middle and at its ends (m), from the treble to the bass. Unused: no length.",
    ),
    (
        "soundboard.structure.rib_feather",
        "The ribs' ends as they are cut: thinned over this length before the rim. 0: ribs higher in \
         their middle, as a parabola.",
        "Metres, a quarter of the rib's length at most. The rib keeps its middle thickness up to \
         there, then falls as exp(−24·d) to `rib_tip`, as measured on a concert grand \
         (docs/bass_gaps.md).",
    ),
    ("soundboard.structure.rib_tip", "Height of a rib's thinned end under the board.", "Metres; with `rib_feather`."),
    ("soundboard.structure.rib_width_treble", "Width of the rib nearest the treble.", "Metres."),
    ("soundboard.structure.rib_width_bass", "Width of the rib nearest the bass.", "Metres."),
    ("soundboard.structure.main_bridge_thickness", "Height of the main bridge along the keys, the board included.", "Pairs of MIDI note and metres, ascending."),
    ("soundboard.structure.bass_bridge_thickness", "Height of the bass bridge along the keys, the board included.", "Pairs of MIDI note and metres, ascending."),
    ("soundboard.structure.bridge_width", "Width of the bridges.", "Metres."),
    (
        "soundboard.structure.bridge_ring",
        "The two bridges are one piece: past its lowest key the main bridge turns round and comes \
         back as the bass bridge, as on a Steinway grand. 0: two separate bridges.",
        "Metres: how far the arc that joins them stands from the straight line between their two \
         lowest keys, on the tail's side.",
    ),
    (
        "soundboard.structure.strings",
        "The strings hold the bridge: under tension on both sides of it, they pull it back when it \
         moves, and the board's lowest resonances rise. Off: a board without its strings.",
        "A spring T·(1/L + 1/l) per string under its bridge point, L its speaking length and l its \
         rear length (`back_length`), in the stiffness the modes are computed with \
         (docs/real_board.md).",
    ),
    (
        "soundboard.structure.strings_grip",
        "The strings hold the top of the bridge too: when the board tilts under it, the bridge's \
         top moves along the strings and stretches them. The board's resonances rise by about as \
         many hertz each, as measured when a grand is strung. With `strings`.",
        "A stiffness E·A·(1/L + 1/l)·h² per radian on the board's slope along each string at its \
         bridge point, h the height of the bridge's top over the neutral plane there, the steel's \
         section from the string's inharmonicity (docs/bass_gaps.md).",
    ),
    (
        "technician.voicing",
        "Voicing, key by key: how hard this key's hammer felt is beside the law of the whole \
         keyboard. A technician needles a hammer that stands out to soften it, and files or \
         hardens one that sounds dull. Harder: brighter and a little louder; softer: rounder. \
         0 is the law, +0.2 a felt 20 % harder.",
        "The felt's stiffness Q0 of that key × (1 + v), after `hardness` and its slopes; the inner \
         felt keeps its own. Needling and hardening move a hammer by tens of per cent: −0.5 to \
         +1 is a technician's range. In the preset: pairs of MIDI note and value, for the keys \
         that are set.",
    ),
    (
        "technician.unison",
        "The tuning of this key's unison beside the law: how far apart its two or three strings \
         are tuned. A tuner sets each unison by ear; a closer one sounds purer and its first \
         instants die sooner into a long tail, a wider one shimmers and holds its level longer. \
         0 is the law, −1 the closest unison, +1 twice as wide.",
        "The detuning of each string of that key × (1 + v) (`unison.width_*`). A single string \
         has nothing to tune.",
    ),
    (
        "technician.strike",
        "Where this key's hammer meets its strings beside the law, in millimetres: + further \
         from the agraffe, − nearer. A technician sets the strike line of the whole action by \
         sliding it in or out while listening to the top notes; key by key, the hammers are \
         placed on their shanks when they are hung, by ear in the top octaves, to a millimetre \
         or so. In the middle and the bass a key's place is not voiced, it is how its hammer \
         was hung. In the treble it decides how full the note sounds. 0 is the law.",
        "The law's strike point (`strike_ratio` with its top and spread, times the speaking \
         length) plus v mm, never so near the agraffe that the felt would reach past the end \
         of any of the key's strings (half the contact width, the unison's own strike offsets \
         counted). Only the hammer moves: its damper and its strings stay where the hammers \
         hang. A millimetre is about 1 % of that distance at \
         C4, 5 % at C6, 12 % at C7 and a third of it at C8. ±2 mm is a technician's range, \
         an estimate from practice, not a measured spread; a real grand's hammers read \
         0.5–2 mm about their line in the bass (`strike_ratio_spread`). In the middle it acts \
         as a comb on the partials near the node (the 8th at 1/8); in the treble it changes the \
         contact itself, the wave returning from the agraffe while the felt is still on the \
         string, so a note answers unevenly and differently at each velocity.",
    ),
    (
        "technician.blow",
        "The regulation of this key's action beside the law: how fast its hammer leaves for the \
         same blow on the key. Let-off, blow distance and the key's friction differ a little \
         from key to key, and regulating an action is evening them out. 0 is the law, +0.05 a \
         hammer 5 % faster, about half a decibel louder and slightly brighter.",
        "The hammer's speed for that key × (1 + v), after the velocity law and the soft pedal. \
         ±0.05 is an estimate, not a measurement: no published study gives the spread of hammer \
         speed from key to key, and those that compared keys found none (Goebl, Bresin & Galembo \
         2005). Regulation is held to about ±1 % on blow distance and key dip (47 ± 0.5 mm, \
         10 ± 0.1 mm), a millimetre more let-off costs about 4 % of a 0.5 m/s hammer's speed in \
         its free flight against gravity and nothing at ff, and a few grams of friction matter \
         only at pp: a few per cent in all for a regulated action.",
    ),
    (
        "soundboard.structure.grip_pin_stiffness",
        "How firmly the bridge pins hold each string along its length. A string bears on two thin \
         pins driven into the bridge's cap: they bend and bed into the wood, so the strings hold \
         the bridge's top less than the steel alone would, above all in the treble where the \
         strings are short and stiff. 0: pins that do not give.",
        "A stiffness per string in series with its E·A·(1/L + 1/l) (`strings_grip`). A steel pin \
         2 mm across standing 6 to 8 mm out of the cap bends at 3·E·I/l³ ≈ 1 to 2 MN/m; two pins \
         and the wood under them, 1 to 4 MN/m (an estimate, not measured).",
    ),
    (
        "soundboard.structure.back_length",
        "Length of the strings behind the bridge, up to their hitch pins.",
        "Pairs of MIDI note and metres, ascending. The shorter, the more the strings hold the bridge.",
    ),
    (
        "soundboard.scatter",
        "How much of the soundboard's sound is scattered in every direction by what lies over it: \
         the strings, the iron frame, the dampers and the bridges. The board alone sends its highs \
         straight up; a listener at the keyboard hears them scattered. 0: none.",
        "Gain of a layer of secondary sources over the board, each re-radiating the board's \
         velocity under it as a small obstacle does, (f/scatter_corner)² / (1 + (f/scatter_corner)²), \
         at heights spread about `scatter_height` so that they add in power above ≈ 2 kHz \
         (docs/board_radiation.md).",
    ),
    (
        "soundboard.radiation_delays",
        "Sound takes time to reach you from each part of the board: the far end later than the near one.",
        "The board split by distance from the microphones into delay zones (as many as free mic \
         slots: 4 for a pair), each heard after its own travel time; a mode's steady sound is \
         unchanged. At the player's seat the attack then rises as on a real grand from A2 to C5; \
         with close microphones it changes little. Costs about a quarter more CPU \
         (docs/attack_rise.md).",
    ),
    (
        "soundboard.case_field_builds",
        "The sound inside the case builds up over a few milliseconds instead of being there at once.",
        "The case's field (`case_field`) heard through all-passes whose energy gathers like a box \
         of time constant 4V/(cA) (4.6 ms on the concert grand, lid at 35°): every partial keeps \
         its mean level, the attack fills in as a real one does (docs/attack_rise.md).",
    ),
    (
        "soundboard.case_field_in_power",
        "The sound inside the case neither cancels nor doubles the direct sound of any one key: \
         neighbouring keys sound more alike.",
        "The case's field (`case_field`) is diffuse: it adds to the direct sound in power, on \
         average over phases nobody can measure. Off: each mode's phase is drawn once, and some \
         keys fall on a cancellation, others on a sum. On: the phases are set, the modes' levels \
         untouched, so that every key's partials from 100 Hz to 6 kHz get that power at each ear. A choice \
         among phases that are not known, not a measurement. Needs `case_field_builds`, and four \
         microphones at most: with more, neither has any effect. Nothing \
         while playing, about 0.2 s more when the instrument is built (docs/case_phase.md).",
    ),
    (
        "soundboard.forced_radiation",
        "The strings' partials radiate as the board really answers them, at their own frequency.",
        "Each board mode radiates through its weight at its own frequency, exact for a mode ringing \
         freely. A partial drives every mode off its resonance, and what they radiate together \
         depends on the wavelength at the partial's frequency. On: every partial below 8 kHz \
         adds at each microphone the difference between the exact transfer (every built-board \
         mode's weight at that frequency) and the bank's; the board still renders its own ring \
         and the attack. Close pair: partial levels move by 4 dB rms, bands by 2 dB or less; \
         player's seat: 5 dB rms, the treble 2-3 dB softer. Needs the built board; the first \
         build for a board, its strings and microphones takes about 5 s more (then cached on \
         disk); about 20 % more CPU (docs/forced_radiation.md).",
    ),
    (
        "soundboard.bridge_rocking",
        "The strings' sideways motion rocks the bridge and reaches you by a path of its own.",
        "A string's horizontal motion pulls the bridge across the strings at their height on the \
         pins: a moment that drives each mode of the built board by its slope across the bridge \
         (h·∂φ/∂y), not by its height. A partial's vertical and sideways parts then radiate \
         differently, and as they beat it moves between the microphones as on a real grand. \
         On top of `polarization.radiation`; needs the built board (docs/bridge_rocking.md).",
    ),
    (
        "soundboard.bridge_height",
        "Height of the strings above the board on the bridge: the lever of its rocking.",
        "m, from the board's mid-plane to the strings on the pins.",
    ),
    (
        "soundboard.case_field",
        "The sound that comes back off the rim, the frame and the lid before it leaves the case.",
        "Each mode adds a reverberant field to the microphones, in power, from the power it radiates (`structure.air`) and the openings of the case: p² = 4ρc·P/R, R the box's room constant, above the box's Schroeder frequency, ≈ 500 Hz with the lid at 35°. It adds no damping: that energy is already the mode's radiation loss (docs/real_board.md). With the lid taken off, only the share of the board's sound that meets the rim before leaving feeds the field, 16 % on a concert grand (docs/case_radiation.md).",
    ),
    ("soundboard.scatter_corner", "Frequency above which the scattering is full.", "Hz: the obstacles' size against the wavelength, (f/fc)²/(1 + (f/fc)²)."),
    ("soundboard.scatter_step", "Spacing of the scattering sources over the board.", "m; 0.1 gives about 180 sources on a 2 m grand."),
    ("soundboard.scatter_height", "Mean height of the scattering layer over the board.", "m; the heights are spread from 0.4 to 1.6 times it."),
    ("soundboard.scatter_shadow", "How much of the board's direct sound the scattering layer takes away above it, to send it elsewhere.", "Share of the direct field's power intercepted at full scattering (same frequency law), 0–1; the front face and its lid image of a point above the board are scaled by √(1 − share)."),
    (
        "soundboard.outline_below",
        "Up to this frequency the soundboard resonates with its own shape (see Outline); above, \
         as the rectangle around it.",
        "Rayleigh–Ritz on the rectangle's modes below 4× this frequency, a stiff ground holding \
         the board outside the outline. Above it the rectangle's modes stay, radiating from \
         inside the outline only (Hz).",
    ),
    (
        "soundboard.mics.at",
        "Where this microphone stands. Close to the board the sound is detailed and dry; \
         further away the board blends and the room takes over. A set-up holds 1 to 8 \
         microphones, mixed to stereo by their gain and pan or each on its own output.",
        "[x, y, z] in metres. Board coordinates: x along the strings, from the keyboard end of \
         the board towards the tail; y across, from the treble side (0) to the bass side; z \
         above the board. Each mic hears every board mode by the Rayleigh integral (plus lid \
         image, frame and rim) through its pattern, then the room's reflections. Changing it \
         rebuilds the radiation weights.",
    ),
    (
        "soundboard.mics.upright",
        "Where this microphone stands when the piano is an upright: in front of its soundboard. \
         Each listening set-up places its microphones for both kinds of piano.",
        "Used instead of `at` on a vertical board: x down from the board's top, y across (bass \
         at y = b, the listener's left), z in front of the board; fractions of a and b with \
         mics_relative.",
    ),
    (
        "soundboard.mics.pattern",
        "Pick-up pattern: 1 hears all around (omni), 0.5 is a cardioid (it hears what it is \
         aimed at and little from behind, and the room about 5 dB less), 0 a figure of eight.",
        "Pattern a + (1 − a)·cos θ about the aim: every path of the direct sound (the board's \
         two faces, the lid's image, the scattering layer) is weighed at its angle of arrival; \
         the case's field, the room's reflections and its tail come from every direction and \
         are heard with the random-incidence efficiency a² + (1 − a)²/3 (1/3 for a cardioid).",
    ),
    (
        "soundboard.mics.aim",
        "The point this microphone is aimed at; without one, the board's centre.",
        "The same coordinates as `at` (shares of the board with mics_relative). Moving the \
         microphone on the microphones' page moves its aim with it.",
    ),
    (
        "soundboard.mics.aim_upright",
        "The point this microphone is aimed at on an upright; without one, the board's centre.",
        "The same coordinates as `upright`.",
    ),
    (
        "soundboard.mics.gain_db",
        "This microphone's level in the mix (or on its own output): how much of it the mix \
         takes against the others.",
        "Gain (dB) at the mixdown, after the room: it changes neither what the microphone hears \
         nor the room's level.",
    ),
    (
        "soundboard.mics.pan",
        "Where this microphone sits in the stereo image, −1 left to 1 right.",
        "Constant-power pan: left gain cos((1 + p)·π/4), right sin((1 + p)·π/4); hard left and \
         right give the microphone to one channel alone. The action's knock and the body's \
         halo, rendered on two sides, are shared the same way. Unused with one output per \
         microphone.",
    ),
    (
        "soundboard.outputs_per_mic",
        "One output channel per microphone (with its gain, no pan), to mix in the host or the \
         audio graph; off, the stereo mix by gain and pan.",
        "The player puts microphone 1 and 2 on out_left and out_right and the others on \
         out_3…out_8; the plugin's multi-out layout on its main pair and three auxiliary pairs; \
         the renderer writes as many channels. A host with only two channels gets the stereo \
         mix.",
    ),
    (
        "soundboard.mics_relative",
        "Microphone positions given as shares of the soundboard's length and width instead of \
         metres, so that a microphone set-up follows the board when the instrument changes size.",
        "x and y are multiplied by the board's a and b when the instrument is built; the height \
         stays in metres. The listening presets use it.",
    ),
    (
        "soundboard.mic_gain_db",
        "Level of the microphone set-up, on top of the instrument's own output gain: close \
         microphones hear the piano louder, so a close set-up turns itself down.",
        "Gain (dB) applied to the radiated sound when the instrument is built, kept apart from \
         output_gain_db so that a listening preset and an instrument preset combine.",
    ),
    (
        "soundboard.radiate",
        "Off: you hear the force on the bridge instead of the sound in the air (for analysis).",
        "False skips the Rayleigh radiation; the board still sets the string coupling.",
    ),
    ("soundboard.grid_step", "Accuracy of the radiation computation (smaller: more accurate, slower rebuild).", "Grid step (m) of the Rayleigh integral over the board, per mode and mic."),
    (
        "soundboard.back_depth",
        "The board radiates from both faces; the underside, in opposite phase, partly cancels \
         the front at low frequencies. This is how far below the sound of the underside comes \
         from.",
        "Depth (m) of the back face's image: p = iωρ0/(2π)·∫ v·(e^(−ikR)/R − β·e^(−ikR')/R') dS.",
    ),
    ("soundboard.back_gain", "How much of the underside's sound reaches the mics (rim and keybed shield it partly). 0: an infinite baffle.", "β in the Rayleigh integral; calibrated on the spectral tilt of Salamander."),
    (
        "soundboard.wall_distance",
        "An upright usually stands against a wall: the sound of the back of its soundboard \
         bounces off it and comes back into the room. Distance from the board to the wall; 0: no \
         wall.",
        "Adds the back face's image in the wall, path R'' with the back-face depth plus \
         2·distance, gain −β·r.",
    ),
    ("soundboard.wall_reflection", "How much sound the wall behind the piano reflects (1: hard wall).", "Pressure reflection coefficient r of the wall image."),
    (
        "soundboard.vertical",
        "On for an upright: the soundboard stands vertically, its top at the board's length above \
         the floor, its string side towards the room (and against the room's wall when there is \
         a wall behind it). It places the piano and the microphones in the room.",
        "Board (x, y, z) to room (piano.x + y, y_wall + z, 0.25 m + a − x), y_wall = wall distance \
         (then the room's first reflection off y = 0 is left to the board's own wall image) or \
         piano.y. The board's radiation is unchanged.",
    ),
    (
        "soundboard.case_open",
        "An upright's case closes the front of its soundboard: action, keys and panels. Share of \
         that side's sound that gets out through the openings; 1: no case, or panels removed. \
         Lower: a darker, more boxed-in tone.",
        "Gain of the front face's paths: open + (1 − open)·τ(f), τ = 1/√(1 + (ω·m/2ρc)²) the \
         panels' mass-law transmission. The back face and the wall are not affected.",
    ),
    ("soundboard.case_panel_mass", "Weight of the case panels per square metre: heavier panels let less sound through.", "Surface mass m (kg/m²) in the mass law; 6 ≈ 1 cm of wood."),
    (
        "soundboard.lid_angle",
        "How far the lid is open; 0: shut on the case. An open lid reflects the sound towards the \
         audience side and shadows the mics behind it. The shut lid boxes the board's top face in: \
         the tone loses its highs, the bass hardly changes.",
        "The lid is a reflecting plate of the case's shape (the board's outline 7.5 cm wider, over \
         the rim) hinged on the bass side (y = b), opening towards y < 0. \
         Each board cell gets an image path through it when the reflection hits the lid; mics \
         behind it get the transmitted share. No diffraction. Over its last 5° the image and the \
         shadow fade into the shut lid's gain on the front face's paths, 1 − s + s·(leak + \
         (1 − leak)/√(1 + (f/fc)²)), fc = c/2h with h the hinge height (the box's height \
         resonance, ≈ 1070 Hz). Grands only.",
    ),
    ("soundboard.lid_hinge_height", "Height of the lid's hinge above the soundboard: the case's top, where the lid rests.", "z of the hinge line (m); also the height h of the box the shut lid closes. 0.16 on a real grand, as `rim.top`."),
    ("soundboard.lid_reflection", "How much sound the lid reflects.", "Pressure reflection coefficient of the lid image."),
    ("soundboard.lid_transmission", "How much sound passes through the lid to a microphone behind it.", "Gain of the direct path when the lid shadows it."),
    (
        "soundboard.lid_removed",
        "The lid taken off the case: no reflection, no shadow, no box; the angle is then unused.",
        "No lid image or shadow, the front face's paths ungated; the room's directivity Q = 2.",
    ),
    (
        "soundboard.lid_leak",
        "How much of the board's top sound still gets out of the shut lid in the highs, by the gaps \
         and the opening behind the music desk.",
        "Floor of the shut lid's gain above fc (pressure ratio).",
    ),
    // Musician's controls
    ("macros.tone", "Soft to bright: how hard the hammers' felt is.", "Top felt and inner felt hardness × 4^v and × 12^v (v from −1 to +1, 0: the preset). C3's attack centroid moves ±18 %, C5's ±7 % (docs/macros.md)."),
    ("macros.touch", "Even to contrasted: how far soft and loud playing lie apart, mezzo forte unchanged.", "The hammer speeds' log-distance from velocity 60's × 1.5^v: C4 velocity 100 − 30 changes by −6 to +9 dB."),
    ("macros.sustain", "Short to long notes.", "String losses (b1, its floor, b2) and the board's edge loss × 3^−v: C5 at 2 s −14 to +5 dB (beyond, the board sets the sustain)."),
    ("macros.resonance", "Dry to rich: how much the strings ring along with what is played, pedal down, and how many top strings have no damper.", "Sympathetic gain × 2^v, highest damper 4·v keys lower: the halo of a pedalled C4 ±5.5 dB."),
    ("macros.release", "Clean to soft note endings.", "Damper strength × 3^−v, fall time × 3^(v/2): C4's drop 0.25 s after the key-up +4 to −7 dB."),
    ("macros.unisons", "Pure to lively: how far apart the strings of each note are tuned, and how unevenly the hammer meets them.", "Unison spread × 3^v (× 1.6^v towards pure: tighter unisons lose the slow modes that carry the sustain), hit spread × 1.5^v. C5 over 1–2 s −3.7 to +5.7 dB."),
    ("macros.mechanism", "Discreet to present action noises: the keys' knock, the dampers, the pedal. Four tenths up, the level of real grands' recordings.", "noise.action, case, keybed, damper_mass and pedal × 8^v (±18 dB); the defaults are 7.5 dB below the level measured on eight real grands, which +0.42 reaches."),
    ("macros.size", "Baby grand to concert grand.", "Bass string length × 1.25^v (bass inharmonicity as 1/L²), board and frame × 1.12^v, hammer mass × 1.1^v."),
    ("macros.lid", "Closed to open lid.", "Lid angle from the preset's towards 0 (v = −1) or 45° (v = +1), and its closure towards shut (v = −1) or none (v = +1): at −1 the lid is shut."),
    ("macros.space", "Close to roomy: how much of the room's reverberation is heard.", "Room tail × 3^v (about ±8 dB)."),
    ("macros.stretch", "Strict to stretched tuning: how wide the octaves are tuned.", "The stretch law × (1 + v): equal temperament at −1, twice the preset's stretch at +1."),
    // Dampers
    (
        "damper.position",
        "Where the felt dampers rest on the strings, near the keyboard end. They silence a note \
         when its key is released.",
        "Fraction of the string length from the agraffe. A damper is a dashpot adding to partial \
         k a decay rate proportional to sin²(kπx/L) averaged over the pad (S_k).",
    ),
    (
        "damper.behind_strike",
        "How far behind the hammer the dampers rest. On a grand they stand in a straight line \
         behind the hammers, so they sit further along the short treble strings.",
        "Distance (m) along the strings from the strike point to the pad's middle; 0 keeps \
         `position` on every string (presets saved before it).",
    ),
    ("damper.width", "Length of string the felt pad covers.", "Pad width (m) in the average of sin² (partials with a node under the pad are still damped by the rest of it)."),
    (
        "damper.node_floor",
        "Some overtones have a still point right under the damper and would escape it; the \
         crushed felt still catches them. Higher: cleaner note endings.",
        "Share of the full rate every partial gets at least. Set on the release of the bass \
         (docs/release_ring.md).",
    ),
    (
        "damper.strength",
        "How firmly the dampers stop the strings. Too soft and notes linger after release; too \
         hard and the felt bounces the vibration back instead of absorbing it.",
        "c/(2·Z0), Z0 = √(T·μ): σ_k = c/(μL)·S_k·(2Z0/(c + 2Z0))². 1 matches the string's \
         impedance (most absorbing). S_k: mean of sin²(kπx/L) over the pad. 0.1 set on the \
         release of a Disklavier grand's notes (docs/release.md).",
    ),
    (
        "damper.strength_slope",
        "How much weaker the felts get towards the treble. At 0 the high notes stop dead and \
         the low ones linger; at 1 every note takes about the same time to stop.",
        "The strength is A1's and falls as (55 Hz / f0)^slope. At 0, c/(2·Z0) is the same on \
         every key and the rate grows as f0 (docs/release.md).",
    ),
    (
        "damper.wedges",
        "The bass dampers are wedges that sit astride a string or between two, where the pads \
         higher up rest on top of theirs. Under a wedge every overtone of a low note stops in \
         the same time, as on a real grand.",
        "On: up to wedge_until every partial takes the full rate, with wedge_strength. On a \
         Disklavier grand, partials 1 to 8 of A0-B1 all lose 20 dB in about 0.2 s \
         (docs/release.md).",
    ),
    ("damper.wedge_until", "Highest key with a wedge felt.", "MIDI note. The wedge fades into the flat felt over the octave above."),
    (
        "damper.wedge_strength",
        "How firmly the bass wedges stop their strings. Lower: the low notes take longer to die.",
        "c/(2·Z0) at A1 for the wedge felts, with the same slope as the flat felts' strength. \
         Lower than theirs, every partial taking the full rate (docs/release.md).",
    ),
    (
        "damper.horizontal",
        "The felt rests on top of the strings: it stops their up-and-down motion but only \
         rubs against the sideways one, which leaves a faint tail after the release.",
        "Share of the damper rate the horizontal polarisation gets (first order in each coupled \
         mode: Σ_j w_j·V_jm²).",
    ),
    (
        "damper.grip_rise",
        "The felt grips the strings' fast vibrations harder than the slow ones, whichever way \
         they swing and wherever their still points lie: the high overtones of a released note \
         go quiet while its fundamental fades a little longer, as on a real grand.",
        "On: a partial at f takes the sideways share horizontal + (horizontal_high − \
         horizontal)·r and the floor node_floor + (node_floor_high − node_floor)·r, \
         r = x⁴/(1 + x⁴), x = f / grip_corner; fitted to a Disklavier grand's releases.",
    ),
    ("damper.horizontal_high", "How firmly the felt grips the sideways motion of the high overtones.", "Sideways share tended to well above grip_corner (grip_rise)."),
    ("damper.node_floor_high", "How firmly the felt catches the high overtones that have a still point under it.", "Floor tended to well above grip_corner (grip_rise)."),
    ("damper.grip_corner", "Where the felt's grip changes from the low overtones' to the high ones'.", "Frequency (Hz) at which the shares have risen half way (grip_rise)."),
    (
        "damper.contact_exponent",
        "How the damping grows as the felt settles on the strings. Higher: lightly touching \
         dampers barely stop the sound, which gives a usable half pedal and softer note endings.",
        "The dashpot grows as contact^exponent (felt compression). With 1, half contact already \
         gave 89 % of the full rate.",
    ),
    (
        "damper.width_bass",
        "Length of the bass dampers' felt. A grand's dampers are long in the bass and shorter up the \
         keyboard, their front edges in one line behind the hammers.",
        "Pad length (m) at A0, going evenly key by key to `width` at the highest damper; `behind_strike` is \
         then the middle of the shortest pad, a longer one's middle further back by half of what it has \
         more. 0: `width` on every key (presets saved before it).",
    ),
    (
        "damper.dodge",
        "A few dampers rest a little nearer the hammers than the others. On a concert grand the \
         dampers stand in one straight line, except the two either side of the break between the \
         bass and the tenor, set forward to clear the iron frame's struts.",
        "On: the keys dodge_from to dodge_until rest dodge_by nearer the strike point than \
         behind_strike. The instrument view draws them there.",
    ),
    ("damper.dodge_from", "Lowest key whose damper is set forward.", "MIDI note; 39 is the 19th key."),
    ("damper.dodge_until", "Highest key whose damper is set forward.", "MIDI note; 42 is the 22nd key."),
    (
        "damper.dodge_by",
        "How much nearer the hammers those dampers rest.",
        "Distance (m) taken off behind_strike on those keys, the pad never nearer the strike than its half-width. \
         1.5 cm read off a photograph of a concert grand, within 5 mm.",
    ),
    ("damper.highest_note", "Highest key with a damper. The short top strings have none and ring until they die.", "MIDI note: D6 by default, from the top notes' sustain on eight real grands (docs/top_treble.md); F#6 was taken from a commercial modelled piano."),
    (
        "damper.pedal_free",
        "Travel of the sustain pedal before it starts lifting the dampers. Pianists rest their \
         foot on the pedal, so a little travel does nothing.",
        "Pedal position (CC 64, 0–1) where the contact starts dropping from 1.",
    ),
    ("damper.pedal_contact", "Pedal travel at which the dampers have left the strings.", "Contact = ((contact − travel)/(contact − free))^curve, clamped to 0–1."),
    ("damper.pedal_curve", "Shape of the half pedal between those two points: higher values make the dampers leave the strings sooner.", "Exponent of the contact curve."),
    ("damper.fall_time", "How quickly a damper falls back on the strings when a key is released.", "Time constant (s) of the contact moving towards 1."),
    ("damper.lift_time", "How quickly a damper lifts off when a key is pressed or the pedal goes down.", "Time constant (s) of the contact moving towards 0."),
    // Sympathy
    (
        "sympathetic.enabled",
        "With the dampers lifted, the other strings vibrate in sympathy with the notes played: \
         the halo of a pedalled piano.",
        "One-way (Bank, Zambon & Fontana 2010): each undamped key gets listening strings driven \
         by the bridge motion that the other keys cause; they do not move the bridge back, so it \
         is stable for any gain.",
    ),
    ("sympathetic.max_freq", "Highest overtone of the sympathetic strings (lower: less CPU).", "Listening strings run their partials below this frequency (Hz)."),
    (
        "sympathetic.gain",
        "Strength of the sympathetic resonance.",
        "Scale on the bridge-to-string gain. 1 is the one-way physical value, which misses the \
         braking of the bridge by the strings ringing at its frequency: 0.6 matches a Disklavier \
         grand's pedal halo in the middle (tools/pedal_bench.py, docs/pedal_drone.md).",
    ),
    ("sympathetic.self_cancel", "Keeps a key from resonating with its own vibration through the bridge.", "Cancels each key's own contribution to its bridge input (already in its coupled modes)."),
    (
        "sympathetic.brake",
        "Strings ringing at the same pitch hold the bridge back, as on a real piano.",
        "Divides each listening mode's drive by 1 + Σ Y·Z over the other free strings near its frequency (the two-way coupling to first order); undamped keys alone with the pedal up, every key with it down.",
    ),
    (
        "sympathetic.rear",
        "Behind the bridge each string runs on for a few centimetres to where it is hooked. In the upper \
         part of a grand no felt lies on that length, and it rings a little with everything that is \
         played: a faint high shimmer that stays after the notes, pedal or not.",
        "The rear duplex: from rear_from up, each key's rear length (soundboard.structure.back_length, \
         at the key's tension) is a short string that listens to the bridge and pushes on the board, \
         one way, as the free strings do, whatever the dampers do (docs/capo_duplex.md).",
    ),
    ("sympathetic.rear_from", "Lowest key whose rear length is bare; below it felt lies on them.", "MIDI note; B3 (59) on a concert grand: the top fifty keys or so."),
    (
        "sympathetic.rear_loss",
        "How fast the rear lengths stop ringing, beyond what the wire itself loses. Higher: a shorter shimmer.",
        "Decay rate (1/s) added to the string's own losses for the rear lengths' modes: their ends on the bridge's pins and on the plate. Not measured.",
    ),
    (
        "sympathetic.bridge_cut",
        "Saves CPU: the board's highest modes only radiate, they no longer move the bridge under the strings that ring in sympathy.",
        "The board's modes at and above bridge_below take the struck and the sympathetic forces \
         in one bank instead of two, and no bridge motion is computed from them. The listening \
         strings (partials below max_freq) lose what those modes add to the bridge's motion \
         below their own frequencies; the rear lengths lose their ring above bridge_below. \
         Everything those modes radiate, struck and sympathetic, then reaches the room through \
         the microphones' estimate instead of the probes: the tail keeps its level and changes \
         its waveform. Never cuts below soundboard.exact_below (docs/performance.md).",
    ),
    ("sympathetic.bridge_below", "Where bridge_cut cuts (bridge_cut on).", "The board's modes at and above this frequency (Hz) only radiate."),
    // Nonlinearity
    (
        "nonlinear.enabled",
        "Struck hard, a string stretches as it swings, which adds 'phantom' overtones: the growl \
         and brightness of a loud bass.",
        "Geometric nonlinearity (Bank & Sujbert 2005): the transverse partials drive the \
         longitudinal modes with their sum and difference frequencies; the longitudinal force on \
         the bridge reaches the board. Grows as the amplitude squared; one-way.",
    ),
    ("nonlinear.young", "Stiffness of the steel of the strings.", "Young's modulus E (Pa); the core diameter follows from B: B = π³·E·d⁴/(64·T·L²), EA = E·π·d²/4."),
    ("nonlinear.max_note", "Highest key computed: above, the phantom overtones are too high to matter.", "MIDI note (E4: its first longitudinal mode is above 4 kHz)."),
    ("nonlinear.max_partial_hz", "Highest overtone taking part (CPU).", "Transverse partials kept in the products (Hz)."),
    ("nonlinear.max_long_hz", "Highest stretching vibration kept (CPU).", "Longitudinal modes kept (Hz)."),
    ("nonlinear.long_loss", "Damping of the stretching vibrations.", "Loss factor of the longitudinal modes."),
    ("nonlinear.coupling", "Loudness of the phantom overtones.", "Share of the longitudinal force at the bridge driving the board; ≈ −28 dB below the partials in the bass at ff (tools/phantom_levels.py)."),
    (
        "nonlinear.coupling_plain",
        "Loudness of the phantom overtones on the plain strings, above the wound bass. Lower: no high \
         ring on a few keys struck hard (G2, A2).",
        "Share of the longitudinal force driving the board from the scale's break note up; 0: \
         'Coupling' on every key. Where a sum of two partials falls on a longitudinal mode of the \
         string (Q 200), it rings as a lone line, 42 dB louder for a note 12 dB louder \
         (docs/nonlinearity.md).",
    ),
    (
        "nonlinear.strike_stretch",
        "The faint noise a bass string sends to the bridge as soon as it is struck, before its tone arrives.",
        "While the hammer pushes, the strain of the two pulses leaving the strike point drives the \
         longitudinal modes (d'Alembert: string speed F/(2Z) under the hammer); off, they start \
         after the contact. A real bass's bridge carries it 5–10 ms ahead of the transverse wave \
         (docs/attack_rise.md).",
    ),
    ("nonlinear.strike_scale", "Loudness of that strike noise.", "Scale on the strike's stretching force (1: as computed; 0.25 meets Plath's grand below D2)."),
    (
        "nonlinear.coupling_corner",
        "Slow changes of string tension barely move the board; this filters them out.",
        "First-order high-pass (Hz) on the longitudinal force: it bends the board through its \
         moment about the bridge foot, which grows with the board's wavenumber.",
    ),
    // Noises
    (
        "noise.keybed",
        "The thump of the key hitting the keybed, heard through the case. Grows with how hard the \
         key is struck.",
        "Peak force (N per m/s of hammer speed) of a half-sine knock into the board at the key's \
         bridge region, when the hammer strikes.",
    ),
    (
        "noise.damper_mass",
        "The soft thud of a damper landing on a ringing string. Heavier: a more audible thud.",
        "Effective felt mass (kg): a momentum kick mass·speed into the string modes at the damper \
         point, spread over `damper_landing`.",
    ),
    ("noise.damper_speed", "How fast the dampers fall on the strings (scaled by the release velocity of the key).", "Fall speed (m/s) at release velocity 64; the pedal's dampers fall slower."),
    ("noise.damper_landing", "How soft the damper landing is: longer is a duller thud.", "Duration (s) of the half-sine impulse; its spectrum falls above 1/duration."),
    ("noise.pedal", "The knock of the sustain pedal mechanism, heard through the case.", "Peak force (N) into the board for a full-speed pedal move, split between two regions near the middle of the keyboard."),
    ("noise.knock_time", "Duration of the keybed and pedal knocks: longer is duller.", "Length (s) of the half-sine knock."),
    (
        "noise.action",
        "The clack of the action itself, heard directly: the key hitting the keybed, the hammer \
         shank and the keyframe. It gives the attack its percussive edge, most audible in the treble.",
        "Peak pressure (Pa) at the microphones per m/s of hammer speed, from a bank of 24 damped \
         resonances (80 Hz–2.6 kHz) shared by all keys, each key with its own amplitudes. 0.05 \
         matches the knock below the top keys' fundamentals on eight real grands; the default \
         is 7.5 dB below it (docs/action_noise.md).",
    ),
    ("noise.action_time", "How long the action's clack rings.", "Decay time T60 (s) of the resonances at 500 Hz, shorter above as (500/f)^0.3."),
    ("noise.action_delay", "How long after the hammer meets the string the action's clack comes.", "Delay (s) of the knock after the strike: the key bottoms just after the hammer reaches the string."),
    (
        "noise.key_return",
        "The soft thud of a released key: the key falls back on its rail and the hammer on its rest. \
         It is the same whatever the note's loudness, so it is heard after soft notes held long.",
        "Hammer speed (m/s) whose knock the return equals at release velocity 64, in the action's \
         bank (12 dB per octave duller above 250 Hz) and in the case's; it follows `noise.action` \
         and `noise.case`. A release velocity twice as fast doubles it. 0: none \
         (docs/action_noise.md).",
    ),
    ("noise.key_return_delay", "How long after the key-up the released key's thud comes.", "Delay (s) at release velocity 64; a release twice as fast halves it. Real grands: 0.04–0.12 s."),
    (
        "noise.case",
        "The knock of the case under every note: the wooden thud of the box, low and short, the same whatever the key. \
         It gives the notes their weight, most of all in the treble, where the strings leave the low range empty.",
        "Peak pressure (Pa) at the microphones per m/s of hammer speed, from a sparse bank of 28 damped \
         resonances from `case_low` up, one every 34 Hz on average, falling above 600 Hz, shared by all keys; \
         the two sides hear it 0.3 m of path apart. 0.05 matches the Splendid Grand below the fundamentals \
         of the keys from C4 up, 80-630 Hz, re a middle note (docs/case_knock.md).",
    ),
    ("noise.case_low", "The pitch of the case's deepest resonance: its boom.", "Lowest resonance (Hz) of the bank; 77-93 Hz on six real grands. Nothing sounds below it."),
    ("noise.case_time", "How long the case's knock rings.", "Decay time T60 (s) of the resonances at 200 Hz, longer below and shorter above as (200/f)^0.5: 0.55 s gives 0.87 s at 80 Hz and 0.35 s at 500 Hz."),
    // Body
    (
        "body.enabled",
        "The body's halo: after each strike the keybed, case, rim and the board's low modes ring \
         for a fraction of a second, filling the space between the partials. Much of a real \
         piano's character lies there.",
        "A bank of 1024 damped resonances (40 Hz–10 kHz, one every 3.5–7 Hz below 2 kHz) \
         shared by all keys, struck by each key with its own pattern, heard directly \
         (docs/body.md).",
    ),
    ("body.gain", "How loud the body's halo is.", "Peak pressure (Pa) at the microphones per m/s of hammer speed, before the octave levels."),
    ("body.slope", "Whether the halo grows or fades towards the treble.", "Level change (dB) per octave of the key above middle C."),
    ("body.levels", "The colour of the halo, octave by octave.", "Level (dB) of the octave bands centred at 63, 125, 250, 500 Hz, 1, 2, 4 and 8 kHz, interpolated in between."),
    ("body.t60", "How long the halo rings, octave by octave.", "Decay time T60 (s) of the resonances in the same octave bands."),
    ("body.delay", "How long after the hammer meets the string the halo starts.", "Delay (s) of the strike on the bank after the hammer's contact."),
    ("body.rise", "How gently the halo comes in: at once, it clacks over the attack.", "Time (s) over which the halo settles in along a raised-cosine ramp, its spectrum and tail unchanged; 0: struck at once."),
    ("body.shared", "How much every key shakes the body the same way.", "Share (0–1) of each key's pattern of amplitudes common to all keys; the rest is the key's own."),
    ("body.speed_ref", "The hammer speed the halo's levels are set for.", "Hammer speed (m/s) at which the octave levels hold; 0: the halo only follows the speed. Away from it the halo grows faster than the speed, by the two growths below (docs/body.md)."),
    ("body.speed_halo", "How much of that growth the halo takes, beside the knock.", "Share (0–1) of the speed law the halo takes, at A0, C3, C5 and C7; the action's knock takes it whole."),
    ("body.speed_corner", "Where the halo's top starts growing faster.", "Corner frequency (Hz) above which the top growth takes over."),
    ("body.speed_low", "How much faster than the hammer the halo grows.", "Exponent γ: each resonance takes (speed/speed_ref)^γ more, below the corner, at A0, C3, C5 and C7 (linear in between)."),
    ("body.speed_high", "How much faster still the halo's top grows.", "Added to the exponent above the corner, at A0, C3, C5 and C7: a soft blow darkens the halo, most in the bass."),
    // Room
    ("room.enabled", "The hall around the piano: wall reflections and reverberation.", "Image sources for the early reflections, a 16-line feedback delay network for the tail."),
    (
        "room.size",
        "Length, width and height of the room. Larger rooms: later reflections, longer reverb.",
        "Shoebox [x, y, z] (m). Sabine T60 = 0.161·V/(S·α), air absorption added in the high band.",
    ),
    (
        "room.piano",
        "Where the piano stands in the room: near a wall, its reflections come early and strong.",
        "Position [x, y, z] (m) of the soundboard's corner (0, 0) in the room; z is the board's \
         height. The reflections treat the piano as a point source at the board's centre.",
    ),
    ("room.absorption_low", "How much the walls absorb the low frequencies (≈ 125 Hz). Lower: longer, boomier reverb.", "Mean absorption coefficient α at low frequency."),
    ("room.absorption_high", "How much the walls absorb the high frequencies (≈ 4 kHz). Higher: a darker reverb.", "Mean absorption coefficient α at high frequency."),
    ("room.order", "How many wall bounces are computed as distinct echoes before the reverb takes over.", "Image-source order; each order gets its own wall low-pass."),
    (
        "room.directivity",
        "How much the piano beams its sound towards the microphones rather than all around: the \
         more it does, the less it fills the room. 0 (default) sets it from the piano: a grand \
         with its lid open beams the most, an upright standing free the least.",
        "Directivity factor Q: the room is driven by an omnidirectional source 1/Q as powerful as \
         the level at the mics suggests. 0: 3 for a grand with its lid open, 2 with the lid \
         closed or removed, 2 for an upright against a wall, 1.5 standing free.",
    ),
    ("room.tail_gain", "Level of the reverb tail (1: physical).", "Scales the FDN output, set by default so the reverberant energy is (r/r_c)² times the direct, r_c = 0.057·√(V/T60)."),
    // Frame
    (
        "frame.enabled",
        "The cast-iron frame (plate) that holds the strings' tension, nearly 20 tonnes. It rings a little \
         too, adding metallic colour.",
        "Isotropic clamped plate (same modal machinery as the board), driven at the agraffes by \
         the strings' force and radiating from its own height; one-way.",
    ),
    (
        "frame.coupling",
        "Whether the strings feel the iron frame at their far end. A partial that falls on one of the \
         frame's resonances gives it its energy and rings shorter. 0: the frame only listens.",
        "Factor on the frame's admittance at each key's agraffe, added to the bridge's in the strings' \
         coupled modes (1 = physical).",
    ),
    (
        "frame.capo_bar",
        "In the treble of a grand the strings have no agraffes: they pass under a bar cast in the iron \
         frame, the capo bar, after bearing on short slanted bars in front of it, a few notes to each.",
        "On: from capo_from up the instrument view draws the capo bar, the bearing bars in groups of six \
         unisons and their felts in place of the agraffes. The drawing; `duplex` makes the short lengths \
         in front of the bar sound.",
    ),
    (
        "frame.duplex",
        "Under the capo bar a string is not cut: it runs on, stiff, to its bearing bar a few centimetres \
         in front, and that short length rings a little with every note of its key. A faint high line \
         above the treble notes, between their own partials, that dies within half a second.",
        "With capo_bar. Each string under the bar is taken as one stiff string on three supports (bridge, \
         capo, bearing bar): its partials move by a few cents and the short length's modes, 4 to 14 kHz, \
         are added with the share of motion they have in the speaking length. Off: every string ends at \
         the capo (docs/capo_duplex.md).",
    ),
    (
        "frame.duplex_group",
        "How many notes bear on each of the short bars in front of the capo bar.",
        "Unisons to a bearing bar, counted from the lowest key of each section of strings; 6 on a concert grand.",
    ),
    (
        "frame.duplex_far",
        "Length of string between the capo bar and the bearing bar, at the lowest note of each bar. The \
         shorter, the higher that length rings.",
        "m, at the lowest key of each group of duplex_group unisons; the bar is straight to duplex_near at \
         the highest. 0.048 on a concert grand, read off a photograph within 5 mm.",
    ),
    (
        "frame.duplex_near",
        "Length of string between the capo bar and the bearing bar, at the highest note of each bar.",
        "m, at the highest key of each group; 0.034 on a concert grand, within 5 mm.",
    ),
    (
        "frame.duplex_loss",
        "How fast the short lengths in front of the capo bar stop ringing: what their bearing bar and its \
         felt take. Higher: a shorter, fainter line.",
        "Decay rate (1/s) of a mode's motion in front of the capo, added to the string's own in proportion \
         to its share there; 3.5 is 30 dB/s, which with the string's own losses gives the 50 to 110 dB/s of a real concert grand's lines at its bridge.",
    ),
    ("frame.capo_from", "Lowest key under the capo bar.", "MIDI note; D5 (74) on a concert grand, the lowest key of its fourth section of strings. From C4 (60) up: a capo bar covers the treble, from about C5 on real grands; no piano has one over the bass or the tenor."),
    ("frame.a", "Length of the iron frame.", "Plate size (m); it starts at `offset_x` in board coordinates, over the pin block."),
    ("frame.b", "Width of the iron frame.", "Plate size (m)."),
    ("frame.offset_x", "Where the frame starts relative to the soundboard (negative: in front of it, over the tuning pins).", "x of the frame's corner in board coordinates (m)."),
    ("frame.agraffe_x", "Where the strings' far end (the agraffes, near the tuning pins) sits on the frame.", "x of the agraffe line in frame coordinates (m)."),
    ("frame.height", "Height of the frame above the soundboard.", "z offset (m) of its radiation."),
    ("frame.rho_h", "Mass of the frame per square metre (about 150 kg in all).", "Surface mass (kg/m², holes included)."),
    ("frame.stiffness", "Stiffness of the frame: higher raises its resonances.", "Bending stiffness (N·m); the default gives a first mode near 150 Hz."),
    ("frame.loss_factor", "Damping of the frame: iron rings long, but bolted and loaded it is damped more.", "Loss factor (1 %, an estimate)."),
    ("frame.back_depth", "Distance from which the frame's underside radiates.", "Back-face image depth (m), as for the board."),
    ("frame.back_gain", "How much of the frame's underside reaches the mics. The open-work frame lets the two sides cancel.", "Back-face gain."),
    ("frame.solidity", "Share of the frame's outline that is metal (the rest is openings).", "Only that share radiates."),
    ("frame.f_max", "Highest frame resonance modelled (CPU).", "Frame modes kept (Hz)."),
    ("frame.gain", "Loudness of the frame's sound (1: physical).", "Scales its radiated pressure."),
    // Rim
    (
        "rim.enabled",
        "The rim, the thick curved wooden wall around the soundboard. The board's edges shake \
         it and it radiates too, mostly low and mid frequencies.",
        "A ring of the board's perimeter in out-of-plane bending coupled to torsion (Love), \
         driven by the board's edge forces (Kirchhoff shear and corner forces); its four faces \
         radiate. One-way.",
    ),
    ("rim.height", "Height of the rim wall.", "Wall height (m)."),
    ("rim.thickness", "Thickness of the rim wall.", "Wall thickness (m)."),
    ("rim.top", "How far the rim rises above the soundboard.", "Top of the wall above the board plane (m)."),
    ("rim.young", "Stiffness of the rim's laminated maple, along the wall.", "Young's modulus (Pa)."),
    ("rim.shear", "Resistance of the wall to twisting.", "Torsional shear modulus (Pa)."),
    ("rim.density", "Density of the rim's wood.", "kg/m³."),
    ("rim.loss_factor", "Damping of the rim.", "Loss factor of its modes."),
    ("rim.k_max", "Number of rim vibration patterns around the case (CPU).", "Highest circumferential order."),
    ("rim.f_max", "Highest rim resonance modelled (CPU).", "Rim modes kept (Hz)."),
    ("rim.couple_f_max", "Highest soundboard resonance allowed to shake the rim.", "Board modes above it are not projected on the rim (Hz)."),
    ("rim.inner_gain", "How much the inner face of the rim, half hidden under the board, is heard.", "Radiation gain of the inner face."),
    ("rim.gain", "Loudness of the rim's sound (1: physical).", "Scales its radiated pressure."),
    (
        "rim.follows_outline",
        "Makes the case's wall follow the soundboard's curved shape instead of the rectangle around it.",
        "Its length, where the board's forces land on it and where it radiates from. Without an \
         outline, the rectangle.",
    ),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_parameter_has_help() {
        let reg = crate::Registry::new();
        let missing: Vec<&str> = reg.params().iter().map(|p| p.path.as_str()).filter(|p| help(p).is_none()).collect();
        assert!(missing.is_empty(), "no help for {missing:?}");
    }

    #[test]
    fn every_entry_is_a_parameter() {
        let reg = crate::Registry::new();
        // The technician's tables are edited key by key, outside the
        // registry (`KEY_TABLES`).
        let keys: Vec<String> = reg.params().iter().map(|p| strip_indices(&p.path)).chain(crate::KEY_TABLES.iter().map(|t| t.path())).collect();
        for h in HELP {
            assert!(keys.iter().any(|k| k == h.0), "help for unknown parameter {}", h.0);
            assert!(!h.1.is_empty() && !h.2.is_empty(), "{}", h.0);
        }
    }

    #[test]
    fn indices_are_ignored() {
        assert_eq!(strip_indices("soundboard.mics[1].at[2]"), "soundboard.mics.at");
        assert!(help("room.size[2]").is_some());
    }
}
