//! Each key's fundamental from its bridge point to the stereo mix, from the
//! board's modes (no rendering): the direct radiation, the case's field
//! alone, both, and the bridge's conductance there.
//!
//!   cargo run --release -p piano-host --example key_levels <preset.toml> [from] [to]
use piano_core::complex::C64;
use piano_core::soundboard::{RAD_ALL, RAD_CASE};
use std::f64::consts::TAU;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let model = piano_host::load_preset(std::path::Path::new(&args.next().ok_or("preset?")?))?;
    let from: u8 = args.next().and_then(|v| v.parse().ok()).unwrap_or(60);
    let to: u8 = args.next().and_then(|v| v.parse().ok()).unwrap_or(108);
    let model = model.with_macros();
    let model = piano_core::params::PianoModel { soundboard: model.soundboard.map(|s| s.resolved()), ..model };
    let sb = model.board().ok_or("no board")?;
    eprintln!("first modes: {}", sb.modes.iter().filter(|m| m.m > 0).take(8).map(|m| format!("{:.1}", m.omega / TAU)).collect::<Vec<_>>().join(" "));
    let mics = piano_core::board::heard_mics(&sb);
    let mics = mics.as_slice();
    let direct = sb.radiation_parts(None, RAD_ALL & !RAD_CASE);
    let case: Vec<Vec<C64>> = sb.radiation_parts(None, RAD_ALL).iter().zip(&direct).map(|(a, d)| a.iter().zip(d).map(|(x, y)| *x - *y).collect()).collect();
    if std::env::var("BANDS").is_ok() {
        // Per semitone of frequency, the mean over the bridge points of keys
        // 66–96: direct, case and both; the modes there, their air and loss.
        let both: Vec<Vec<C64>> = direct.iter().zip(&case).map(|(a, b)| a.iter().zip(b).map(|(x, y)| *x + *y).collect()).collect();
        let shapes: Vec<Vec<f64>> = (66..=96).step_by(2).map(|n| sb.bridge_shapes(n)).collect();
        println!("f,direct_db,case_db,total_db,modes,air_eta,total_eta");
        for st in 0..=36 {
            let fc = 370.0 * 2f64.powf(st as f64 / 12.0);
            let mut acc = [0.0; 3];
            let sub = 8;
            for q in 0..sub {
                let w = TAU * fc * 2f64.powf((q as f64 + 0.5) / sub as f64 / 12.0 - 1.0 / 24.0);
                for sh in &shapes {
                    for (a, rad) in acc.iter_mut().zip([&direct, &case, &both]) {
                        let mut pm = vec![C64::ZERO; mics.len()];
                        for ((md, phi), r) in sb.modes.iter().zip(sh).zip(rad) {
                            let den = C64::new(md.omega * md.omega - w * w, sb.mode_eta(md) * md.omega * w);
                            let v = C64::new(0.0, w * phi) / den;
                            for (a, r) in pm.iter_mut().zip(r) {
                                *a += *r * v.scale(w / md.omega);
                            }
                        }
                        let s = piano_core::board::stereo_mix(mics, |m| pm[m]);
                        *a += (s[0].norm_sqr() + s[1].norm_sqr()) / (sub * shapes.len()) as f64;
                    }
                }
            }
            let near: Vec<&piano_core::soundboard::PlateMode> = sb.modes.iter().filter(|m| (m.omega / TAU / fc).log2().abs() < 1.0 / 24.0).collect();
            let n = near.len().max(1) as f64;
            let db = |x: f64| 10.0 * x.max(1e-30).log10();
            println!("{fc:.0},{:.1},{:.1},{:.1},{},{:.4},{:.4}", db(acc[0]), db(acc[1]), db(acc[2]), near.len(), near.iter().map(|m| m.air).sum::<f64>() / n, near.iter().map(|m| sb.mode_eta(m)).sum::<f64>() / n);
        }
        return Ok(());
    }
    if let Ok(what) = std::env::var("MATRIX") {
        // Rows: bridge points of keys; columns: semitone bands; the level
        // (total, or the conductance with MATRIX=y) averaged over the band.
        let both: Vec<Vec<C64>> = direct.iter().zip(&case).map(|(a, b)| a.iter().zip(b).map(|(x, y)| *x + *y).collect()).collect();
        let rad = match what.as_str() { "direct" => &direct, "case" => &case, _ => &both };
        print!("key ");
        for st in (from..=to).step_by(1) { print!("{:5}", st); }
        println!();
        for note in (from..=to).step_by(1) {
            let sh = sb.bridge_shapes(note);
            print!("{note:3} ");
            for st in (from..=to).step_by(1) {
                let fc = 440.0 * 2f64.powf((st as f64 - 69.0) / 12.0);
                let sub = 8;
                let mut acc = 0.0;
                for q in 0..sub {
                    let w = TAU * fc * 2f64.powf((q as f64 + 0.5) / sub as f64 / 12.0 - 1.0 / 24.0);
                    if what == "y" { acc += sb.mobility(&sh, w).re / sub as f64; continue; }
                    let mut pm = vec![C64::ZERO; mics.len()];
                    for ((md, phi), r) in sb.modes.iter().zip(&sh).zip(rad) {
                        let den = C64::new(md.omega * md.omega - w * w, sb.mode_eta(md) * md.omega * w);
                        let v = C64::new(0.0, w * phi) / den;
                        for (a, r) in pm.iter_mut().zip(r) { *a += *r * v.scale(w / md.omega); }
                    }
                    let s = piano_core::board::stereo_mix(mics, |m| pm[m]);
                    acc += (s[0].norm_sqr() + s[1].norm_sqr()) / sub as f64;
                }
                print!("{:5.0}", 10.0 * acc.max(1e-30).log10());
            }
            println!();
        }
        return Ok(());
    }
    let sr = 48_000.0;
    let points: Vec<(f64, f64)> = (from..=to).map(|n| sb.params.bridge_point(n)).collect();
    let zones = piano_core::board::zones_for(&sb, sr).map(|z| z.0);
    println!("key,f0,engine_db,direct_db,case_db,total_db,conductance_db,top_case_mode_hz,top_case_share");
    for note in from..=to {
        let np = model.note(note);
        let w = TAU * np.f0 * (1.0 + np.b).sqrt();
        let sh = sb.bridge_shapes(note);
        let level = |rad: &[Vec<C64>], only: Option<usize>| -> f64 {
            let mut pm = vec![C64::ZERO; mics.len()];
            for (i, ((md, phi), r)) in sb.modes.iter().zip(&sh).zip(rad).enumerate() {
                if only.is_some_and(|o| o != i) {
                    continue;
                }
                let den = C64::new(md.omega * md.omega - w * w, sb.mode_eta(md) * md.omega * w);
                let v = C64::new(0.0, w * phi) / den;
                for (a, r) in pm.iter_mut().zip(r) {
                    *a += *r * v.scale(w / md.omega);
                }
            }
            let s = piano_core::board::stereo_mix(mics, |m| pm[m]);
            s[0].norm_sqr() + s[1].norm_sqr()
        };
        let both: Vec<Vec<C64>> = direct.iter().zip(&case).map(|(a, b)| a.iter().zip(b).map(|(x, y)| *x + *y).collect()).collect();
        let (d, c, t) = (level(&direct, None), level(&case, None), level(&both, None));
        let top = (0..sb.modes.len()).map(|i| (level(&case, Some(i)), i)).fold((0.0, 0), |a, b| if b.0 > a.0 { b } else { a });
        let y = sb.mobility(&sh, w).re;
        let db = |x: f64| 10.0 * x.max(1e-30).log10();
        let r = (note - from) as usize;
        let heard = if r % 16 == 0 || true {
            // (The engine's differentiator expects acceleration weights.)
            let mut hm = piano_core::board::board_modes_heard_at(&sb, &[points[r]; 16], sr);
            piano_core::board::to_acceleration_weights(&mut hm, sr);
            // (And the listening set-up's gain, which the engine puts on
            // every microphone weight.)
            let gain = 10f64.powf(sb.params.mic_gain_db / 20.0);
            let e = piano_core::board::stereo_transfer(&hm, zones.as_ref(), mics, 0, w, sr);
            db(gain * gain * (e[0].norm_sqr() + e[1].norm_sqr()))
        } else {
            0.0
        };
        println!("{note},{:.0},{heard:.1},{:.1},{:.1},{:.1},{:.1},{:.0},{:.2}", np.f0, db(d), db(c), db(t), db(y), sb.modes[top.1].omega / TAU, top.0 / c.max(1e-30));
    }
    Ok(())
}
