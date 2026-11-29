//! The coupled modes of partial `k` of each key of a preset: frequency,
//! T60 and output weight of each.
//!   key_partials <preset.toml> [from] [to] [k]

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let model = piano_host::load_preset(std::path::Path::new(&args.next().ok_or("preset?")?))?;
    let from: u8 = args.next().and_then(|v| v.parse().ok()).unwrap_or(60);
    let to: u8 = args.next().and_then(|v| v.parse().ok()).unwrap_or(108);
    let k: u32 = args.next().and_then(|v| v.parse().ok()).unwrap_or(1);
    // The board as the engine builds it: the musician's controls applied,
    // the microphones resolved, held and gripped by the preset's strings.
    let model = model.with_macros();
    let model = piano_core::params::PianoModel { soundboard: model.soundboard.map(|s| s.resolved()), ..model };
    let sb = model.board().ok_or("no board")?;
    let modes = piano_core::board::board_modes(&sb, 48_000.0);
    for note in from..=to {
        let nm = piano_core::note_model::NoteModel::build(&model, Some(&sb), Some(&modes), note, 48_000.0, piano_core::engine::MAX_MODES);
        print!("{note}");
        for (m, _) in nm.modes.iter().zip(&nm.phys).filter(|(_, p)| p.k == k) {
            print!("  {:.1}Hz/{:.2}s/{:.0}dB", m.freq_hz, 6.91 / m.sigma, 20.0 * m.out_re.hypot(m.out_im).log10());
        }
        println!();
    }
    Ok(())
}
