//! The player's "Even the treble" from the command line, to check it
//! against the compare tool's `--strike none --strike-target even`:
//!
//! ```text
//! cargo run --release -p piano-technician --example even_treble -- \
//!     <instrument.toml> [<listening or touch preset>...] [--threads N]
//! ```
//!
//! The files after the instrument are laid over it, wherever they lie (a
//! listening set-up or a touch; the pass hears neither, as the button).
//! Prints the strike table it finds, as the preset's `[technician]` holds it.

use piano_technician::strike::{even_treble, idx};
use piano_technician::Progress;
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

fn main() -> Result<(), String> {
    let mut args = std::env::args().skip(1);
    let mut files: Vec<PathBuf> = Vec::new();
    let mut threads = 4;
    while let Some(a) = args.next() {
        if a == "--threads" {
            threads = args.next().and_then(|n| n.parse().ok()).ok_or("--threads N")?;
        } else {
            files.push(a.into());
        }
    }
    let (first, rest) = files.split_first().ok_or("usage: even_treble <instrument.toml> [<listening preset>...] [--threads N]")?;
    let mut model = piano_host::load_preset(first)?;
    for f in rest {
        model = piano_host::load_listening(f, &model)?;
    }
    let progress = Progress::default();
    let start = Instant::now();
    let placed = std::thread::scope(|s| {
        let job = s.spawn(|| {
            piano_technician::jobs::low_priority();
            even_treble(&model, threads, &progress)
        });
        while !job.is_finished() {
            std::thread::sleep(Duration::from_millis(200));
            if start.elapsed().as_secs() % 15 == 0 && start.elapsed().subsec_millis() < 200 {
                eprintln!("{:3.0} %  {} ({} notes)", 100.0 * progress.fraction(), progress.stage(), progress.done.load(Ordering::Relaxed));
            }
        }
        job.join().expect("the pass")
    })?;
    eprintln!("{} keys judged, {} moved; cost {:.0} -> {:.0}; {:.0} s", placed.keys.len(), placed.moved, placed.cost_before, placed.cost_after, start.elapsed().as_secs_f64());
    let values: Vec<String> = (21u8..=108).filter(|&k| placed.x[idx(k)] != 0.0).map(|k| format!("[{k}, {:?}]", placed.x[idx(k)])).collect();
    println!("strike = [{}]", values.join(", "));
    Ok(())
}
