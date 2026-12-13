//! Parameters the engine applies while playing, without rebuilding the
//! instrument: those read at event time or per block, never by
//! [`crate::instrument::Instrument::new`]. Every other [`PianoModel`] field
//! shapes the precomputed modes and needs a new instrument.
//!
//! A live change is an [`crate::Event::Param`] in the event stream, so the
//! interface, MIDI controllers and host automation reach the engine through
//! the same sample-accurate path.

use crate::params::PianoModel;

macro_rules! live_params {
    ($($name:ident => $path:literal, $($field:ident).+;)*) => {
        /// A parameter changeable while playing; its [`Self::path`] is the
        /// field path in the preset (TOML) and the parameter's stable name.
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum LiveParam {
            $($name,)*
        }

        impl LiveParam {
            pub const ALL: &[LiveParam] = &[$(LiveParam::$name,)*];

            /// Field path in [`PianoModel`], as in the preset files.
            pub fn path(self) -> &'static str {
                match self {
                    $(LiveParam::$name => $path,)*
                }
            }

            pub fn from_path(path: &str) -> Option<Self> {
                match path {
                    $($path => Some(LiveParam::$name),)*
                    _ => None,
                }
            }

            pub fn get(self, model: &PianoModel) -> f64 {
                match self {
                    $(LiveParam::$name => model.$($field).+ as f64,)*
                }
            }

            pub fn set(self, model: &mut PianoModel, value: f64) {
                match self {
                    $(LiveParam::$name => model.$($field).+ = value,)*
                }
            }
        }
    };
}

live_params! {
    OutputGainDb => "output_gain_db", output_gain_db;
    Limiter => "limiter", limiter;
    LimiterCeilingDb => "limiter_ceiling_db", limiter_ceiling_db;
    LimiterLookaheadMs => "limiter_lookahead_ms", limiter_lookahead_ms;
    // The recording chain's compressor (crate::dynamics).
    CompressorEnabled => "compressor.enabled", compressor.enabled;
    CompressorThresholdDb => "compressor.threshold_db", compressor.threshold_db;
    CompressorRatio => "compressor.ratio", compressor.ratio;
    CompressorAttackMs => "compressor.attack_ms", compressor.attack_ms;
    CompressorReleaseMs => "compressor.release_ms", compressor.release_ms;
    CompressorMakeupDb => "compressor.makeup_db", compressor.makeup_db;
    // The recording chain's equaliser (crate::eq).
    EqEnabled => "eq.enabled", eq.enabled;
    EqLowFreq => "eq.low.freq", eq.low.freq;
    EqLowGainDb => "eq.low.gain_db", eq.low.gain_db;
    EqLowQ => "eq.low.q", eq.low.q;
    EqB1Freq => "eq.b1.freq", eq.b1.freq;
    EqB1GainDb => "eq.b1.gain_db", eq.b1.gain_db;
    EqB1Q => "eq.b1.q", eq.b1.q;
    EqB2Freq => "eq.b2.freq", eq.b2.freq;
    EqB2GainDb => "eq.b2.gain_db", eq.b2.gain_db;
    EqB2Q => "eq.b2.q", eq.b2.q;
    EqB3Freq => "eq.b3.freq", eq.b3.freq;
    EqB3GainDb => "eq.b3.gain_db", eq.b3.gain_db;
    EqB3Q => "eq.b3.q", eq.b3.q;
    EqB4Freq => "eq.b4.freq", eq.b4.freq;
    EqB4GainDb => "eq.b4.gain_db", eq.b4.gain_db;
    EqB4Q => "eq.b4.q", eq.b4.q;
    EqHighFreq => "eq.high.freq", eq.high.freq;
    EqHighGainDb => "eq.high.gain_db", eq.high.gain_db;
    EqHighQ => "eq.high.q", eq.high.q;
    UnaCordaSoftening => "una_corda_softening", una_corda_softening;
    UnaCordaShift => "una_corda_shift", una_corda_shift;
    HalfBlow => "half_blow", half_blow;
    MuteFelt => "mute_felt", mute_felt;
    RepetitionTime => "repetition_time", repetition_time;
    RepetitionFloor => "repetition_floor", repetition_floor;
    VelocityMin => "velocity.vmin", velocity.vmin;
    VelocityMax => "velocity.vmax", velocity.vmax;
    DamperStrength => "damper.strength", damper.strength;
    DamperWedgeStrength => "damper.wedge_strength", damper.wedge_strength;
    DamperContactExponent => "damper.contact_exponent", damper.contact_exponent;
    DamperPedalFree => "damper.pedal_free", damper.pedal_free;
    DamperPedalContact => "damper.pedal_contact", damper.pedal_contact;
    DamperPedalCurve => "damper.pedal_curve", damper.pedal_curve;
    DamperFallTime => "damper.fall_time", damper.fall_time;
    DamperLiftTime => "damper.lift_time", damper.lift_time;
    NoiseKeybed => "noise.keybed", noise.keybed;
    NoiseDamperMass => "noise.damper_mass", noise.damper_mass;
    NoiseDamperSpeed => "noise.damper_speed", noise.damper_speed;
    NoiseDamperLanding => "noise.damper_landing", noise.damper_landing;
    NoisePedal => "noise.pedal", noise.pedal;
    NoiseKnockTime => "noise.knock_time", noise.knock_time;
    NoiseAction => "noise.action", noise.action;
    NoiseActionTime => "noise.action_time", noise.action_time;
    NoiseActionDelay => "noise.action_delay", noise.action_delay;
    NoiseKeyReturn => "noise.key_return", noise.key_return;
    NoiseKeyReturnDelay => "noise.key_return_delay", noise.key_return_delay;
    NoiseCase => "noise.case", noise.case;
    NoiseCaseLow => "noise.case_low", noise.case_low;
    NoiseCaseTime => "noise.case_time", noise.case_time;
    BodyGain => "body.gain", body.gain;
    BodySlope => "body.slope", body.slope;
    BodyDelay => "body.delay", body.delay;
    BodyRise => "body.rise", body.rise;
    // The musician's controls that move live parameters only (crate::macros).
    MacroTouch => "macros.touch", macros.touch;
    MacroRelease => "macros.release", macros.release;
    MacroMechanism => "macros.mechanism", macros.mechanism;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_round_trip() {
        let mut m = PianoModel::default();
        for &p in LiveParam::ALL {
            assert_eq!(LiveParam::from_path(p.path()), Some(p));
            let v = p.get(&m) * 1.5 + 0.25;
            p.set(&mut m, v);
            assert_eq!(p.get(&m), v);
        }
    }
}
