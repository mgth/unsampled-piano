//! The Technician page's "Even the treble": the hammers from C6 to C8
//! placed by the strike point's pass ([`piano_technician::strike::even_treble`],
//! the compare tool's `--strike none --strike-target even`), run in the
//! background at the lowest priority while the instrument keeps playing.
//! The places found go through [`PianoControl::set`] as any key's value,
//! once the pass is over and only if the instrument has not changed
//! meanwhile.

use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use egui::{RichText, Ui};
use piano_core::params::{KeyTable as Table, PianoModel};
use piano_params::{KeyTable, PianoControl, Value};
use piano_technician::render::{bench_model, HIGH};
use piano_technician::strike::{even_treble, idx, with_strike, Placed, TREBLE_FROM};
use piano_technician::Progress;

use crate::widgets::{self, note_name};

const HELP: &str = "Places the hammers from C6 to C8 so that partials 2 and 3 stand evenly against the first along the \
     treble, at mf and ff: trial places on every key (±2 mm by 0.5, ±1 mm from C7, never nearer the agraffe than 1/17 \
     of the string), one chosen per key along the keyboard, kept only where a render bears it out. The same pass as \
     the compare tool's --strike none --strike-target even. Heard on the compare tool's bench (close microphones, a \
     studio, fixed velocities, a flat equaliser): the listening chosen here plays no part. About 500 notes rendered \
     in the background at the lowest priority, a minute or more; you can keep playing. It starts from the law on every \
     treble key, so that the same instrument always gets the same places (what was set there by hand is replaced); the \
     keys below C6 are left as they are. Fitted on measures, which cannot judge levels: listen before keeping it.";

struct Job {
    progress: Arc<Progress>,
    result: Arc<Mutex<Option<Result<Placed, String>>>>,
    /// The instrument as it was when the pass started.
    from: PianoModel,
    started: Instant,
}

#[derive(Default)]
pub struct EvenPass {
    job: Option<Job>,
    /// What the last pass did.
    said: Option<String>,
    /// The instrument the treble was last evened for, as the bench hears
    /// it with the strike table left out ([`heard`]).
    evened: Option<PianoModel>,
    /// The last model looked at, and whether it still is the one evened.
    seen: Option<(PianoModel, bool)>,
}

/// What the pass depends on: the instrument as the bench hears it, the
/// strike table left out (its places are what the pass sets).
fn heard(m: &PianoModel) -> Option<PianoModel> {
    let mut m = *m;
    m.technician.strike = Table::FLAT;
    bench_model(&m).ok()
}

/// Threads of the pass: a quarter of the machine, at most four.
fn threads() -> usize {
    std::thread::available_parallelism().map_or(1, |n| (n.get() / 4).clamp(1, 4))
}

impl EvenPass {
    pub fn show(&mut self, ui: &mut Ui, control: &mut dyn PianoControl, model: &PianoModel, table: &KeyTable) {
        self.finish(control, table);
        ui.horizontal(|ui| {
            if let Some(job) = &self.job {
                let secs = job.started.elapsed().as_secs();
                let bar = egui::ProgressBar::new(job.progress.fraction()).desired_width(220.0).text(format!("{}  {}:{:02}", job.progress.stage(), secs / 60, secs % 60));
                ui.add(bar).on_hover_text(
                    "Rendering the treble offline at the lowest priority. The orange ticks on the strip are the places as they \
                     stand: the best tried so far at each key, then the choice along the keyboard, then what a render bore out. \
                     They are set on the instrument once the pass is over.",
                );
                if ui.button("Stop").on_hover_text("Stops the pass; nothing is set").clicked() {
                    job.progress.cancel.store(true, Ordering::Relaxed);
                }
                ui.ctx().request_repaint_after(std::time::Duration::from_millis(250));
            } else {
                if ui.button("Even the treble (C6–C8)").on_hover_text(HELP).clicked() {
                    self.start(ui.ctx(), control.model());
                }
                if let Some(s) = &self.said {
                    ui.label(RichText::new(s).weak());
                }
            }
        });
        if self.job.is_none() && self.stale(model) {
            ui.label(RichText::new("The instrument has changed since the treble was evened: run it again to follow it.").weak().italics());
        }
    }

    /// The places of the pass running, as they stand.
    pub fn places(&self) -> Vec<(u8, f64)> {
        self.job.as_ref().map_or_else(Vec::new, |j| j.progress.places())
    }

    fn start(&mut self, ctx: &egui::Context, from: PianoModel) {
        let progress = Arc::new(Progress::default());
        let result = Arc::new(Mutex::new(None));
        let (p, r, ctx) = (progress.clone(), result.clone(), ctx.clone());
        let spawned = std::thread::Builder::new().name("even-treble".into()).spawn(move || {
            piano_technician::jobs::low_priority();
            let out = even_treble(&from, threads(), &p);
            *r.lock().unwrap() = Some(out);
            ctx.request_repaint();
        });
        match spawned {
            Ok(_) => {
                self.said = None;
                self.job = Some(Job { progress, result, from, started: Instant::now() });
            }
            Err(e) => self.said = Some(format!("Could not start: {e}")),
        }
    }

    /// Sets the places found once the pass is over, if the instrument is
    /// still the one it heard.
    fn finish(&mut self, control: &mut dyn PianoControl, table: &KeyTable) {
        let Some(job) = &self.job else { return };
        let Some(out) = job.result.lock().unwrap().take() else { return };
        let job = self.job.take().unwrap();
        let secs = job.started.elapsed().as_secs_f64();
        self.said = Some(match out {
            Err(_) if job.progress.cancel.load(Ordering::Relaxed) => "Stopped: nothing set.".into(),
            Err(e) => format!("Failed: {e}"),
            Ok(_) if control.model() != job.from => "The instrument changed during the pass: nothing set. Run it again.".into(),
            Ok(placed) => {
                let now = job.from.technician.strike;
                for n in TREBLE_FROM..=HIGH {
                    let v = placed.x[idx(n)];
                    if v != now.at(n) {
                        widgets::set_once(&table.key_path(n), Value::Float(v), control);
                    }
                }
                self.evened = heard(&with_strike(&job.from, &placed.x));
                self.seen = None;
                let far = placed.keys.iter().filter(|k| k.mm.abs() >= 2.0).map(|k| note_name(k.midi)).collect::<Vec<_>>();
                let outside = placed.law_outside.iter().map(|&(k, b)| format!("{} at 1/{:.1}", note_name(k), 1.0 / b)).collect::<Vec<_>>();
                format!(
                    "{} of {} keys placed off the law; the treble's unevenness {:.0} → {:.0} ({secs:.0} s).{}{}",
                    placed.moved,
                    placed.keys.len(),
                    placed.cost_before,
                    placed.cost_after,
                    if far.is_empty() { String::new() } else { format!(" At the 2 mm bound: {} (more than a hammer's place mends).", far.join(", ")) },
                    if outside.is_empty() {
                        String::new()
                    } else {
                        format!(" The law strikes {} of the string, outside a real grand's 1/12 to 1/17: the law's to fix (strike_ratio_top).", outside.join(", "))
                    }
                )
            }
        });
    }

    /// Whether the instrument has changed since the treble was evened.
    fn stale(&mut self, model: &PianoModel) -> bool {
        let Some(evened) = &self.evened else { return false };
        if let Some((m, s)) = &self.seen
            && m == model
        {
            return *s;
        }
        let s = heard(model).as_ref() != Some(evened);
        self.seen = Some((*model, s));
        s
    }
}

impl Drop for EvenPass {
    fn drop(&mut self) {
        if let Some(job) = &self.job {
            job.progress.cancel.store(true, Ordering::Relaxed);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mock::MockControl;
    use piano_technician::strike::KeyPlaced;

    /// A pass over, its outcome injected (no render): what it sets.
    fn over(pass: &mut EvenPass, from: PianoModel, x: [f64; 88]) {
        let keys = (TREBLE_FROM..=HIGH).map(|k| KeyPlaced { midi: k, mm: x[idx(k)], cost_before: 2.0, cost_after: 1.0, trials: Vec::new() }).collect();
        let placed = Placed { x, law_outside: Vec::new(), keys, moved: 2, cost_before: 50.0, cost_after: 25.0 };
        pass.job = Some(Job { progress: Arc::default(), result: Arc::new(Mutex::new(Some(Ok(placed)))), from, started: Instant::now() });
    }

    #[test]
    fn the_places_found_are_set_on_the_instrument_heard_and_only_on_it() {
        let table = piano_params::KEY_TABLES.iter().find(|t| t.name == "strike").unwrap();
        let mut model = PianoModel::default();
        model.technician.strike.set(60, 0.5);
        let mut x: [f64; 88] = std::array::from_fn(|i| model.technician.strike.at(21 + i as u8));
        x[idx(86)] = 2.0;
        x[idx(100)] = -1.0;

        let mut control = MockControl::new(model);
        let mut pass = EvenPass::default();
        over(&mut pass, model, x);
        pass.finish(&mut control, table);
        let m = control.model();
        assert_eq!((m.technician.strike.at(86), m.technician.strike.at(100), m.technician.strike.at(60)), (2.0, -1.0, 0.5));
        assert!(pass.said.as_deref().is_some_and(|s| s.contains("2 of 25 keys")), "{:?}", pass.said);
        assert!(!pass.stale(&m), "evened for this instrument");
        let mut listened = m;
        listened.room.enabled = !m.room.enabled;
        assert!(!pass.stale(&listened), "the listening plays no part");
        let mut retouched = m;
        retouched.technician.strike.set(90, 1.0);
        assert!(!pass.stale(&retouched), "nor the strike table itself");
        let mut changed = m;
        changed.technician.voicing.set(90, 0.1);
        assert!(pass.stale(&changed), "another table does");

        // The instrument changed during the pass: nothing set.
        let mut edited = model;
        edited.technician.voicing.set(90, 0.1);
        let mut control = MockControl::new(edited);
        let mut pass = EvenPass::default();
        over(&mut pass, model, x);
        pass.finish(&mut control, table);
        assert_eq!(control.model().technician.strike.at(100), 0.0);
        assert!(pass.said.as_deref().is_some_and(|s| s.contains("nothing set")));
    }
}
