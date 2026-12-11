//! The Technician page: what a technician sets key by key so that the
//! instrument is even ([`piano_core::params::Technician`]). Each table shows
//! across the keyboard as bars around its law (0 %); the key picked, on a
//! strip or by playing it, is set with a slider. Every value goes through
//! [`PianoControl::set`] as `technician.<table>[<note>]`, and rebuilds the
//! instrument as the other laws do.

use egui::{Color32, Pos2, Rect, RichText, Sense, Stroke, Ui, Vec2};
use piano_core::params::PianoModel;
use piano_params::{PianoControl, Value, KEY_TABLES};

use crate::widgets::{self, note_name};

const LOWEST: u8 = 21;
const HIGHEST: u8 = 108;
/// Velocity of the Play button.
const PLAY_VELOCITY: u8 = 80;
/// Ticks of the values a pass is still looking for.
pub(crate) const PENDING: Color32 = Color32::from_rgb(235, 140, 30);

pub struct TechView {
    /// Picks the key last struck on the keyboard.
    follow: bool,
    /// Keys down at the last look (follow).
    down: [bool; 128],
    /// The key the Play button holds down.
    playing: Option<u8>,
    /// Table whose help is shown (index in [`KEY_TABLES`]).
    pub about: Option<usize>,
    /// Drawn this frame: a key the Play button holds is let go otherwise.
    drawn: bool,
    /// Shows the passes that render offline (the player, not a plugin).
    pub passes: bool,
    #[cfg(feature = "passes")]
    even: crate::even::EvenPass,
}

impl Default for TechView {
    fn default() -> Self {
        Self {
            follow: true,
            down: [false; 128],
            playing: None,
            about: None,
            drawn: false,
            passes: false,
            #[cfg(feature = "passes")]
            even: Default::default(),
        }
    }
}

impl TechView {
    /// Draws the page. `key` is the interface's picked key (the strings'
    /// sketch and the 3D view share it); with none, C4 is shown.
    pub fn show(&mut self, ui: &mut Ui, control: &mut dyn PianoControl, model: &PianoModel, key: &mut Option<u8>) {
        self.drawn = true;
        let observed = control.observe();
        // The key last struck on the keyboard (or from the interface).
        if let Some(o) = &observed {
            let mut struck = None;
            for n in LOWEST..=HIGHEST {
                let k = &o.keys[n as usize];
                let d = k.down || k.hammer;
                if d && !self.down[n as usize] {
                    struck = Some(n);
                }
                self.down[n as usize] = d;
            }
            if self.follow && struck.is_some() {
                *key = struck;
            }
            if self.follow {
                ui.ctx().request_repaint_after(std::time::Duration::from_millis(50));
            }
        }
        let note = key.unwrap_or(60).clamp(LOWEST, HIGHEST);

        ui.label(
            RichText::new(
                "What a technician sets key by key so that the instrument is even. Each value is a deviation from the law of \
                 the whole keyboard, 0 being the law on every table: the strike point in millimetres (+1 mm one millimetre \
                 further from the agraffe), the other three in per cent (+10 % ten per cent more). Pick a key on a strip, or \
                 play it on the keyboard, set its value and listen.",
            )
            .weak(),
        );
        ui.add_space(6.0);

        // The key edited.
        let mut picked = note;
        ui.horizontal(|ui| {
            ui.label(RichText::new("Key").strong());
            if ui.add_enabled(picked > LOWEST, egui::Button::new("<")).on_hover_text("The key below").clicked() {
                picked -= 1;
            }
            ui.add(
                egui::DragValue::new(&mut picked)
                    .range(LOWEST..=HIGHEST)
                    .speed(0.2)
                    .custom_formatter(|v, _| format!("{} ({v:.0})", note_name(v.round() as u8)))
                    .custom_parser(parse_note),
            )
            .on_hover_text("Drag, or type a note (C4, F#2) or a MIDI number");
            if ui.add_enabled(picked < HIGHEST, egui::Button::new(">")).on_hover_text("The key above").clicked() {
                picked += 1;
            }
            ui.separator();
            let follows = ui.add_enabled(observed.is_some(), egui::Checkbox::new(&mut self.follow, "Follow the keyboard"));
            if observed.is_some() {
                follows.on_hover_text("Each key struck on the keyboard becomes the key edited");
            } else {
                follows.on_disabled_hover_text("The host does not report the keys played");
            }
            ui.separator();
            let play = ui.add(egui::Button::new("Play").sense(Sense::click_and_drag())).on_hover_text(format!(
                "Strikes the key (velocity {PLAY_VELOCITY}) while held; after a change, wait for the instrument to be rebuilt"
            ));
            let held = play.is_pointer_button_down_on().then_some(picked);
            if held != self.playing {
                self.release(control);
                if let Some(n) = held {
                    control.play(n, PLAY_VELOCITY);
                    self.playing = Some(n);
                }
            }
        });
        if picked != note || key.is_none() {
            *key = Some(picked);
        }
        let note = picked;
        ui.add_space(8.0);

        let width = ui.available_width().clamp(300.0, 1100.0);
        for (i, t) in KEY_TABLES.iter().enumerate() {
            let table = t.table(model);
            let set = table.0.iter().filter(|&&v| v != 0.0).count();
            ui.horizontal(|ui| {
                widgets::kind_mark(ui, false);
                let name = ui.add(egui::Label::new(RichText::new(t.label).strong()).sense(Sense::click()));
                let name = name.on_hover_ui(|ui| {
                    ui.set_max_width(340.0);
                    if let Some(h) = piano_params::help(&t.path()) {
                        ui.label(h.what);
                        ui.add_space(4.0);
                    }
                    ui.label(RichText::new(format!("{}[<MIDI note>]", t.path())).monospace().weak());
                    ui.label(RichText::new("Click for details in the help panel").small().weak());
                });
                if name.clicked() {
                    self.about = Some(i);
                }
                ui.label(RichText::new(if set == 0 { "the law on every key".to_string() } else { format!("{set} of 88 keys set") }).weak());
            });
            // A pass running on this table: the places as they stand.
            #[cfg(feature = "passes")]
            let pending = if self.passes && t.name == "strike" { self.even.places() } else { Vec::new() };
            #[cfg(not(feature = "passes"))]
            let pending = Vec::new();
            if let Some(n) = strip(ui, t, model, note, width, &pending) {
                *key = Some(n);
            }
            // The key's value.
            ui.horizontal(|ui| {
                ui.label(RichText::new(note_name(note)).monospace());
                let path = t.key_path(note);
                let v = table.at(note);
                let mut shown = t.shown(v);
                // The room left by the note, the value, the two resets.
                ui.spacing_mut().slider_width = (width - 270.0).clamp(80.0, 240.0);
                let r = ui.add(
                    egui::Slider::new(&mut shown, t.shown(t.min)..=t.shown(t.max))
                        .clamping(egui::SliderClamping::Edits)
                        .suffix(format!(" {}", t.unit))
                        .custom_formatter(|v, _| if v.abs() < 0.05 { "0".into() } else { format!("{v:+.1}") }),
                );
                let r = r.on_hover_text(format!("{} on {}, beside the law", capitalised(t.acts_on), note_name(note)));
                widgets::edit(&r, &path, Value::Float(t.stored(shown)), control);
                let reset = widgets::reset_button(ui, v != 0.0).on_hover_text(format!("{} back to the law", note_name(note)));
                if reset.clicked() {
                    widgets::set_once(&path, Value::Float(0.0), control);
                }
                if r.drag_started() || r.changed() || reset.clicked() {
                    self.about = Some(i);
                }
                ui.add_space(12.0);
                if ui.add_enabled(set > 0, egui::Button::new("Reset all keys").small()).on_hover_text("Every key back to the law").clicked() {
                    for n in LOWEST..=HIGHEST {
                        if table.at(n) != 0.0 {
                            widgets::set_once(&t.key_path(n), Value::Float(0.0), control);
                        }
                    }
                    self.about = Some(i);
                }
            });
            #[cfg(feature = "passes")]
            if self.passes && t.name == "strike" {
                self.even.show(ui, control, model);
            }
            ui.add_space(10.0);
        }
    }

    /// Sets what a pass that has just ended found, whatever page is shown:
    /// called every frame before the frame's model is taken.
    pub fn finish_passes(&mut self, control: &mut dyn PianoControl) {
        #[cfg(feature = "passes")]
        self.even.finish(control);
        #[cfg(not(feature = "passes"))]
        let _ = control;
    }

    /// Lets go of the key the Play button holds.
    pub fn release(&mut self, control: &mut dyn PianoControl) {
        if let Some(n) = self.playing.take() {
            control.play(n, 0);
        }
    }

    /// At the end of a frame: a key held by a page no longer shown is let go.
    pub fn end_frame(&mut self, control: &mut dyn PianoControl) {
        if !std::mem::take(&mut self.drawn) {
            self.release(control);
        }
    }
}

/// The help panel's text for table `i` of [`KEY_TABLES`].
pub fn about(ui: &mut Ui, i: usize, model: &PianoModel, key: Option<u8>) {
    let Some(t) = KEY_TABLES.get(i) else { return };
    ui.horizontal_wrapped(|ui| {
        widgets::kind_mark(ui, false);
        ui.heading(t.label);
    });
    ui.label(RichText::new(format!("{}[<MIDI note>]", t.path())).monospace().weak());
    let table = t.table(model);
    let set = table.0.iter().filter(|&&v| v != 0.0).count();
    let now = match key {
        Some(n) => format!("{}: {}, ", note_name(n), t.format(table.at(n))),
        None => String::new(),
    };
    ui.label(RichText::new(format!("{now}{set} of 88 keys set (range {} to {})", t.format(t.min), t.format(t.max))).weak());
    ui.add_space(8.0);
    let Some(h) = piano_params::help(&t.path()) else { return };
    ui.label(h.what);
    ui.add_space(8.0);
    egui::CollapsingHeader::new("Under the hood").id_salt("about-how").default_open(true).show(ui, |ui| {
        ui.label(h.how);
    });
}

/// One table across the keyboard, bars from the law (0 %) to each key's
/// value, the key edited outlined; `pending`: values a pass is still
/// looking for (key, value), drawn as ticks over the bars. Returns the key
/// clicked or dragged over.
fn strip(ui: &mut Ui, t: &piano_params::KeyTable, model: &PianoModel, note: u8, width: f32, pending: &[(u8, f64)]) -> Option<u8> {
    let table = t.table(model);
    let (resp, painter) = ui.allocate_painter(Vec2::new(width, 74.0), Sense::click_and_drag());
    let rect = resp.rect;
    let vis = ui.visuals();
    let weak = vis.weak_text_color();
    let accent = vis.selection.stroke.color;
    painter.rect_stroke(rect, 2.0, Stroke::new(1.0, vis.widgets.noninteractive.bg_stroke.color), egui::StrokeKind::Inside);
    // Bars above, octave names below.
    let names = 12.0;
    let bars = Rect::from_min_max(rect.min + Vec2::new(30.0, 4.0), Pos2::new(rect.right() - 4.0, rect.bottom() - names));
    let keys = (HIGHEST - LOWEST + 1) as f32;
    let w = bars.width() / keys;
    let x_of = |n: u8| bars.left() + (n - LOWEST) as f32 * w;
    let y_of = |v: f64| {
        let f = ((v - t.min) / (t.max - t.min)).clamp(0.0, 1.0) as f32;
        bars.bottom() - f * bars.height()
    };
    let zero = y_of(0.0);
    let black = |n: u8| matches!(n % 12, 1 | 3 | 6 | 8 | 10);
    let shade = if vis.dark_mode { Color32::from_white_alpha(10) } else { Color32::from_black_alpha(14) };
    for n in LOWEST..=HIGHEST {
        let col = Rect::from_min_max(Pos2::new(x_of(n), bars.top()), Pos2::new(x_of(n) + w, bars.bottom()));
        if black(n) {
            painter.rect_filled(col, 0.0, shade);
        }
        let v = table.at(n);
        if v != 0.0 {
            let y = y_of(v);
            let bar = Rect::from_min_max(Pos2::new(col.left() + 0.5, y.min(zero)), Pos2::new(col.right() - 0.5, y.max(zero).max(y.min(zero) + 1.0)));
            painter.rect_filled(bar, 0.0, if n == note { accent } else { accent.gamma_multiply(0.7) });
            // Beyond the range: a mark at the edge.
            if v < t.min || v > t.max {
                let edge = if v > t.max { bars.top() } else { bars.bottom() - 2.0 };
                painter.rect_filled(Rect::from_min_size(Pos2::new(col.left(), edge), Vec2::new(w, 2.0)), 0.0, vis.warn_fg_color);
            }
        }
        if n % 12 == 0 {
            painter.text(Pos2::new(col.left(), rect.bottom() - 1.0), egui::Align2::LEFT_BOTTOM, note_name(n), egui::FontId::proportional(9.0), weak);
        }
    }
    painter.line_segment([Pos2::new(bars.left(), zero), Pos2::new(bars.right(), zero)], Stroke::new(1.0, weak));
    for &(n, v) in pending.iter().filter(|(n, _)| (LOWEST..=HIGHEST).contains(n)) {
        let y = y_of(v);
        painter.rect_filled(Rect::from_min_max(Pos2::new(x_of(n), y - 1.5), Pos2::new(x_of(n) + w, y + 1.5)), 0.0, PENDING);
    }
    let font = egui::FontId::proportional(9.0);
    painter.text(Pos2::new(rect.left() + 3.0, bars.top()), egui::Align2::LEFT_TOP, t.format(t.max), font.clone(), weak);
    painter.text(Pos2::new(rect.left() + 3.0, zero), egui::Align2::LEFT_CENTER, "0", font.clone(), weak);
    painter.text(Pos2::new(rect.left() + 3.0, bars.bottom()), egui::Align2::LEFT_BOTTOM, t.format(t.min), font, weak);
    // The key edited.
    let sel = Rect::from_min_max(Pos2::new(x_of(note), bars.top()), Pos2::new(x_of(note) + w, bars.bottom()));
    painter.rect_stroke(sel.expand(1.0), 1.0, Stroke::new(1.5, accent), egui::StrokeKind::Outside);

    let at = |p: Pos2| (((p.x - bars.left()) / w).floor() as i32).clamp(0, (keys - 1.0) as i32) as u8 + LOWEST;
    if let Some(p) = resp.hover_pos() {
        let n = at(p);
        resp.clone().on_hover_text_at_pointer(format!("{}: {} (click to edit it)", note_name(n), t.format(table.at(n))));
    }
    let pointed = resp.interact_pointer_pos().filter(|_| resp.clicked() || resp.dragged());
    pointed.map(at)
}

fn capitalised(s: &str) -> String {
    let mut c = s.chars();
    c.next().map_or_else(String::new, |f| f.to_uppercase().chain(c).collect())
}

/// "C4", "F#2", "Bb0" or a MIDI number.
fn parse_note(s: &str) -> Option<f64> {
    let s = s.trim();
    if let Ok(n) = s.parse::<f64>() {
        return Some(n);
    }
    // The formatter's own text, "C4 (60)".
    let s = s.split_whitespace().next()?;
    let mut chars = s.chars();
    let class = match chars.next()?.to_ascii_uppercase() {
        'C' => 0,
        'D' => 2,
        'E' => 4,
        'F' => 5,
        'G' => 7,
        'A' => 9,
        'B' => 11,
        _ => return None,
    };
    let rest: String = chars.collect();
    let (shift, octave) = match rest.chars().next() {
        Some('#') => (1, &rest[1..]),
        Some('b') if rest.len() > 1 => (-1, &rest[1..]),
        _ => (0, &rest[..]),
    };
    let octave: i32 = octave.parse().ok()?;
    Some(((octave + 1) * 12 + class + shift) as f64)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mock::MockControl;

    #[test]
    fn notes_are_typed_by_name() {
        assert_eq!(parse_note("C4"), Some(60.0));
        assert_eq!(parse_note("A0"), Some(21.0));
        assert_eq!(parse_note("f#2"), Some(42.0));
        assert_eq!(parse_note("Bb3"), Some(58.0));
        assert_eq!(parse_note("C8 (108)"), Some(108.0));
        assert_eq!(parse_note("64"), Some(64.0));
        assert_eq!(parse_note("H2"), None);
        for n in LOWEST..=HIGHEST {
            assert_eq!(parse_note(&note_name(n)), Some(n as f64), "{}", note_name(n));
        }
    }

    /// The page draws over a model with keys set, and a key's value set
    /// through the control lands in its table alone.
    #[test]
    fn the_page_draws_and_its_keys_are_set() {
        let mut model = PianoModel::default();
        model.technician.voicing.set(60, 0.25);
        model.technician.unison.set(108, 3.0);
        let mut control = MockControl::new(model);
        let mut view = TechView::default();
        let mut key = None;
        let ctx = egui::Context::default();
        for _ in 0..3 {
            // The frame's font atlas is never uploaded here: drop it knowingly.
            ctx.run_ui(Default::default(), |ui| {
                egui::CentralPanel::default().show_inside(ui, |ui| view.show(ui, &mut control, &model, &mut key));
            })
            .textures_delta
            .clear();
            view.end_frame(&mut control);
        }
        assert!(key.is_some_and(|k| (LOWEST..=HIGHEST).contains(&k)));
        let blow = KEY_TABLES.iter().find(|t| t.name == "blow").unwrap();
        widgets::set_once(&blow.key_path(64), Value::Float(-0.05), &mut control);
        let m = control.model();
        assert!((m.technician.blow.at(64) + 0.05).abs() < 1e-7);
        assert_eq!(m.technician.voicing.at(60), 0.25);
        assert!(m.technician.strike.is_flat());
        assert!(control.status().rebuilding, "a key's value rebuilds the instrument");
    }
}
