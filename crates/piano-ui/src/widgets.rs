//! A parameter row (slider with edit gestures, reset, live/rebuild mark) and
//! a per-key curve.

use egui::{Color32, Pos2, RichText, Sense, Stroke, Ui, Vec2};
use piano_core::params::PianoModel;
use piano_params::{Kind, Param, PianoControl, Value};

use crate::sections::Curve;

/// The name `p` is shown with: the custom temperament's entries count
/// from the note it is laid on, and take that note's name.
pub fn label<'a>(p: &'a Param, model: &PianoModel) -> std::borrow::Cow<'a, str> {
    let entry = p.path.strip_prefix("temperament.cents[").and_then(|r| r.strip_suffix(']')).and_then(|j| j.parse::<usize>().ok());
    match entry {
        Some(j) if j < 12 => {
            let note = (j + model.temperament.key.rem_euclid(12) as usize) % 12;
            format!("Custom temperament: {}", crate::wheel::NAMES[note]).into()
        }
        _ => p.meta.label.as_str().into(),
    }
}

/// What a parameter's row takes beside its name and its slider: the value's
/// box, reset, live mark, MIDI button and the spacing between the columns.
const ROW_REST: f32 = 180.0;

/// Sets the sliders of the rows named `labels` as wide as the column leaves
/// them after the longest name.
pub(crate) fn fit_sliders(ui: &mut Ui, labels: impl Iterator<Item = String>) {
    let font = egui::TextStyle::Body.resolve(ui.style());
    let name_w = labels.map(|l| ui.painter().layout_no_wrap(l, font.clone(), egui::Color32::WHITE).size().x).fold(0.0, f32::max);
    ui.spacing_mut().slider_width = (ui.available_width() - name_w - ROW_REST).clamp(60.0, 240.0);
}

/// One grid row: label, value, reset, kind. Edits go to `control` as a
/// gesture (a drag is one begin/end pair; typed values are a whole one).
/// Returns what the name and the value did (see [`Row`]).
pub fn param_row(ui: &mut Ui, p: &Param, value: Option<Value>, control: &mut dyn PianoControl) -> Row {
    let m = &p.meta;
    let modified = value.is_some_and(|v| v != p.default);
    let text = RichText::new(label(p, &control.model()));
    let label = ui.add(egui::Label::new(if modified { text.color(ui.visuals().strong_text_color()) } else { text }).sense(Sense::click()));
    let label = label.on_hover_ui(|ui| {
        ui.set_max_width(340.0);
        if let Some(h) = piano_params::help(&p.path) {
            ui.label(h.what);
            ui.add_space(4.0);
        }
        ui.label(RichText::new(&p.path).monospace().weak());
        ui.label(RichText::new(format!("Default: {}", show(p.default.as_f64()))).weak());
        if !m.curated {
            ui.label(RichText::new("Range guessed from the default value").weak());
        }
        ui.label(RichText::new("Click for details in the help panel").small().weak());
    });
    let Some(mut v) = value else {
        ui.label(RichText::new("off in this model").weak());
        for _ in 0..3 {
            ui.label("");
        }
        return Row { label, pointing: false, touched: false };
    };
    let mut picked = false;
    let r = match (&mut v, choices(&p.path)) {
        // A choice among names: a list, one gesture per pick.
        (Value::Int(x), Some(names)) => {
            let shown = choice_index(&p.path, *x, names.len());
            let mut chosen = shown;
            let r = egui::ComboBox::from_id_salt(&p.path)
                .width(200.0)
                .selected_text(names[shown])
                .show_ui(ui, |ui| {
                    for (k, name) in names.iter().enumerate() {
                        ui.selectable_value(&mut chosen, k, *name);
                    }
                })
                .response;
            if chosen != shown {
                *x = chosen as i64;
                set_once(&p.path, Value::Int(*x), control);
                picked = true;
            }
            r
        }
        // On/off, a flag or a number 0 or 1: a switch, one gesture per
        // click (sent by `edit`).
        (Value::Bool(on), _) => switch(ui, on),
        (Value::Float(x), _) if is_switch(&p.path) => {
            let mut on = *x >= 0.5;
            let r = switch(ui, &mut on);
            *x = if on { 1.0 } else { 0.0 };
            r
        }
        (Value::Float(x), _) => ui.add(
            egui::Slider::new(x, m.min..=m.max)
                .logarithmic(m.log)
                .clamping(egui::SliderClamping::Never)
                .suffix(if m.unit.is_empty() { String::new() } else { format!(" {}", m.unit) })
                .custom_formatter(|v, _| show(v)),
        ),
        (Value::Int(x), None) => ui.add(
            egui::Slider::new(x, m.min as i64..=m.max as i64)
                .clamping(egui::SliderClamping::Never)
                .suffix(if m.unit.is_empty() { String::new() } else { format!(" {}", m.unit) }),
        ),
    };
    edit(&r, &p.path, v, control);
    let reset = reset_button(ui, v != p.default).on_hover_text("Back to the default");
    if reset.clicked() {
        set_once(&p.path, p.default, control);
    }
    kind_mark(ui, matches!(p.kind, Kind::Live(_)));
    midi_button(ui, p, control);
    Row {
        label,
        pointing: r.hovered() || r.dragged() || r.has_focus(),
        touched: r.drag_started() || r.changed() || r.clicked() || reset.clicked() || picked,
    }
}

/// Note classes from C, as the temperaments name them.
const NOTE_CLASSES: [&str; 12] = ["C", "C#", "D", "Eb", "E", "F", "F#", "G", "G#", "A", "Bb", "B"];

/// The names of an integer parameter's values, when it is a choice.
fn choices(path: &str) -> Option<&'static [&'static str]> {
    match path {
        "temperament.kind" => Some(&piano_core::params::TemperamentLaw::NAMES),
        "temperament.key" => Some(&NOTE_CLASSES),
        _ => None,
    }
}

fn switch(ui: &mut Ui, on: &mut bool) -> egui::Response {
    let text = if *on { "On" } else { "Off" };
    ui.checkbox(on, text)
}

/// Numbers that are a switch: 0 off, 1 on.
fn is_switch(path: &str) -> bool {
    matches!(path, "limiter" | "eq.enabled" | "compressor.enabled")
}

/// The name shown for a value: the key wraps around the octave, an unknown
/// temperament is equal.
fn choice_index(path: &str, v: i64, n: usize) -> usize {
    if path == "temperament.key" { v.rem_euclid(12) as usize } else { usize::try_from(v).ok().filter(|&i| i < n).unwrap_or(0) }
}

/// Parameters shown only where they act: the key a temperament is laid
/// on with an unequal one, the custom temperament's cents with it.
pub(crate) fn applies(path: &str, model: &PianoModel) -> bool {
    let kind = model.temperament.kind;
    match path {
        "temperament.key" => (1..=8).contains(&kind),
        p if p.starts_with("temperament.cents") => kind == 8,
        p => p.strip_prefix("soundboard.mics[").and_then(|r| r.split_once("].")).is_none_or(|(i, field)| {
            // The registry holds every slot: only this set-up's are shown.
            let mic = i.parse::<usize>().ok().and_then(|i| model.soundboard.as_ref()?.mics.as_slice().get(i).copied());
            mic.is_some_and(|m| (!field.starts_with("aim[") || m.aim.is_some()) && (!field.starts_with("aim_upright[") || m.aim_upright.is_some()))
        }),
    }
}

/// Sends what a slider did to `control` as a gesture: a drag is one
/// begin/end pair, a typed or clicked value a whole one.
pub(crate) fn edit(r: &egui::Response, path: &str, v: Value, control: &mut dyn PianoControl) {
    // A value that is not finite (typed "inf" or "NaN" in a slider that
    // does not clamp) never leaves: a host would clamp it to an end of the
    // range and record it (review of #110, remark 43).
    if !v.as_f64().is_finite() {
        return;
    }
    if r.drag_started() {
        control.begin_edit(path);
    }
    if r.changed() {
        if r.dragged() || r.drag_started() || r.drag_stopped() {
            control.set(path, v);
        } else {
            set_once(path, v, control);
        }
    }
    if r.drag_stopped() {
        control.end_edit(path);
    }
}

/// One value set as a whole gesture (a reset, a typed value).
pub(crate) fn set_once(path: &str, v: Value, control: &mut dyn PianoControl) {
    if !v.as_f64().is_finite() {
        return;
    }
    control.begin_edit(path);
    control.set(path, v);
    control.end_edit(path);
}

/// What a parameter row's widgets did this frame.
pub struct Row {
    /// The name (clicked: the help).
    pub label: egui::Response,
    /// The pointer is on the value, or moving it.
    pub pointing: bool,
    /// The value was touched: dragged, clicked, typed or reset.
    pub touched: bool,
}

/// The help of a parameter: where it acts, what it does on the piano, then
/// how the model implements it. Its sketch is left out (`sketched` false)
/// where the page already shows it.
pub fn about(ui: &mut Ui, p: &Param, value: Option<Value>, model: &PianoModel, key: &mut Option<u8>, sketched: bool) {
    // Wrapped: a long name must not widen the panel, and the pages with it.
    ui.horizontal_wrapped(|ui| {
        kind_mark(ui, matches!(p.kind, Kind::Live(_)));
        ui.heading(label(p, model));
    });
    ui.label(RichText::new(&p.path).monospace().weak());
    let unit = if p.meta.unit.is_empty() { String::new() } else { format!(" {}", p.meta.unit) };
    let now = value.map_or("off in this model".into(), |v| format!("{}{unit}", show(v.as_f64())));
    ui.label(RichText::new(format!("{now} (default {}{unit})", show(p.default.as_f64()))).weak());
    ui.add_space(8.0);
    if let Some((sketch, _)) = crate::sketches::locate(&p.path).filter(|_| sketched) {
        crate::sketches::draw(ui, sketch, model, &p.path, key, ui.available_width().min(440.0));
        ui.add_space(8.0);
    }
    let Some(h) = piano_params::help(&p.path) else { return };
    ui.label(h.what);
    ui.add_space(8.0);
    egui::CollapsingHeader::new("Under the hood").id_salt("about-how").default_open(true).show(ui, |ui| {
        ui.label(h.how);
    });
}

/// The controller mapped to `p` ("CC 21"); click to learn one (again to
/// cancel), right-click to remove it.
pub(crate) fn midi_button(ui: &mut Ui, p: &Param, control: &mut dyn PianoControl) {
    let learnable = control.midi_learnable(&p.path);
    let Some(learn) = control.midi().filter(|_| learnable) else {
        ui.label("");
        return;
    };
    let cc = learn.map().for_path(&p.path).map(|m| m.cc);
    let waiting = learn.learning() == Some(p.path.as_str());
    let text = match (waiting, cc) {
        (true, _) => RichText::new("…").color(LIVE),
        (false, Some(cc)) => RichText::new(format!("CC {cc}")),
        (false, None) => RichText::new("MIDI").weak(),
    };
    let r = ui.add(egui::Button::new(text.small()).selected(waiting).frame(waiting || cc.is_some()));
    let r = r.on_hover_text(match cc {
        Some(_) => "Click to learn another controller, right-click to remove",
        None => "Click, then move a knob or fader over part of its travel",
    });
    if r.clicked() {
        if waiting { learn.cancel() } else { learn.learn(&p.path) }
    }
    if cc.is_some() {
        r.context_menu(|ui| {
            if ui.button("Remove the controller").clicked() {
                learn.unmap(&p.path);
            }
        });
    }
}

/// A circular arrow, drawn rather than a glyph (the plugin's fonts lack
/// one); empty space of the same size when hidden, to keep the column.
pub(crate) fn reset_button(ui: &mut Ui, visible: bool) -> egui::Response {
    let size = Vec2::splat(ui.spacing().interact_size.y);
    let sense = if visible { Sense::click() } else { Sense::hover() };
    let (rect, resp) = ui.allocate_exact_size(size, sense);
    if !visible || !ui.is_rect_visible(rect) {
        return resp;
    }
    let style = ui.style().interact(&resp);
    if resp.hovered() {
        ui.painter().rect_filled(rect, 3.0, style.bg_fill);
    }
    let stroke = Stroke::new(1.5, style.fg_stroke.color);
    let (c, r) = (rect.center(), 0.28 * rect.height());
    // ↺: three quarters of a circle turning anticlockwise, from the left
    // through the bottom and the right, up to the top.
    let (from, to) = (std::f32::consts::PI, -std::f32::consts::FRAC_PI_2);
    let points: Vec<Pos2> = (0..=24)
        .map(|i| from + (to - from) * i as f32 / 24.0)
        .map(|a| c + r * Vec2::angled(a))
        .collect();
    ui.painter().add(egui::Shape::line(points, stroke));
    // Arrowhead at the end (the top), pointing left along the arc.
    let tip = c + r * Vec2::angled(to);
    let h = 0.55 * r;
    ui.painter().add(egui::Shape::convex_polygon(
        vec![tip + Vec2::new(-h, 0.0), tip + Vec2::new(0.4 * h, -0.8 * h), tip + Vec2::new(0.4 * h, 0.8 * h)],
        style.fg_stroke.color,
        Stroke::NONE,
    ));
    resp
}

/// A small heart, drawn (the fonts lack one), in Ko-fi's red.
pub fn heart(ui: &mut Ui) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(12.0), Sense::hover());
    let (c, p) = (rect.center(), ui.painter());
    let red = Color32::from_rgb(255, 94, 91);
    p.circle_filled(c + Vec2::new(-2.6, -1.6), 2.9, red);
    p.circle_filled(c + Vec2::new(2.6, -1.6), 2.9, red);
    p.add(egui::Shape::convex_polygon(vec![c + Vec2::new(-5.3, -0.6), c + Vec2::new(5.3, -0.6), c + Vec2::new(0.0, 5.2)], red, Stroke::NONE));
}

/// Filled green dot: applied while playing; hollow: rebuilds the instrument.
pub fn kind_mark(ui: &mut Ui, live: bool) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(12.0), Sense::hover());
    let c = rect.center();
    if live {
        ui.painter().circle_filled(c, 4.0, LIVE);
    } else {
        ui.painter().circle_stroke(c, 3.5, Stroke::new(1.0, ui.visuals().weak_text_color()));
    }
    resp.on_hover_text(if live { "Applied while playing" } else { "Rebuilds the instrument" })
}

pub const LIVE: Color32 = Color32::from_rgb(90, 190, 110);

/// Four significant digits; scientific outside 1e-3…1e5.
pub fn show(v: f64) -> String {
    let a = v.abs();
    if v == 0.0 {
        "0".into()
    } else if !(1e-3..1e5).contains(&a) {
        format!("{v:.3e}")
    } else {
        let decimals = (3 - a.log10().floor() as i32).max(0) as usize;
        let s = format!("{v:.decimals$}");
        if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.').into() } else { s }
    }
}

pub fn note_name(n: u8) -> String {
    const NAMES: [&str; 12] = ["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"];
    format!("{}{}", NAMES[n as usize % 12], n as i32 / 12 - 1)
}

/// The law of `model` across its x range, over the default model's (faint).
pub fn curve(ui: &mut Ui, c: &Curve, model: &PianoModel, reference: &PianoModel, width: f32) {
    let ys = |m: &PianoModel| -> Vec<f64> { (c.x.0..=c.x.1).map(|x| (c.f)(m, x)).collect() };
    let (cur, def) = (ys(model), ys(reference));
    let tf = |y: f64| if c.log { y.max(1e-300).log10() } else { y };
    let (lo, hi) = cur.iter().chain(&def).map(|&y| tf(y)).filter(|y| y.is_finite()).fold((f64::MAX, f64::MIN), |(lo, hi), y| (lo.min(y), hi.max(y)));
    let (lo, hi) = if hi - lo < 1e-12 { (lo - 0.5, hi + 0.5) } else { (lo, hi) };

    ui.vertical(|ui| {
        ui.label(RichText::new(if c.unit.is_empty() { c.title.to_string() } else { format!("{} ({})", c.title, c.unit) }).small());
        let (resp, painter) = ui.allocate_painter(Vec2::new(width, 110.0), Sense::hover());
        let rect = resp.rect;
        let vis = ui.visuals();
        painter.rect_stroke(rect, 2.0, Stroke::new(1.0, vis.widgets.noninteractive.bg_stroke.color), egui::StrokeKind::Inside);
        let inner = rect.shrink(4.0);
        let n = cur.len().max(2) - 1;
        let pt = |i: usize, y: f64| {
            let fx = i as f32 / n as f32;
            let fy = ((tf(y) - lo) / (hi - lo)) as f32;
            Pos2::new(inner.left() + fx * inner.width(), inner.bottom() - fy * inner.height())
        };
        let line = |ys: &[f64]| ys.iter().enumerate().map(|(i, &y)| pt(i, y)).filter(|p| p.y.is_finite()).collect::<Vec<_>>();
        painter.add(egui::Shape::line(line(&def), Stroke::new(1.0, vis.weak_text_color())));
        painter.add(egui::Shape::line(line(&cur), Stroke::new(1.5, vis.selection.stroke.color)));
        let font = egui::FontId::proportional(10.0);
        let txt = vis.weak_text_color();
        let back = |t: f64| if c.log { 10f64.powf(t) } else { t };
        painter.text(inner.left_top(), egui::Align2::LEFT_TOP, show(back(hi)), font.clone(), txt);
        painter.text(inner.left_bottom(), egui::Align2::LEFT_BOTTOM, show(back(lo)), font.clone(), txt);
        if let Some(pos) = resp.hover_pos() {
            let i = (((pos.x - inner.left()) / inner.width()).clamp(0.0, 1.0) * n as f32).round() as usize;
            let x = c.x.0 + i as u8;
            let p = pt(i, cur[i]);
            painter.line_segment([Pos2::new(p.x, inner.top()), Pos2::new(p.x, inner.bottom())], Stroke::new(1.0, txt));
            painter.circle_filled(p, 3.0, vis.selection.stroke.color);
            let xs = if c.x == (1, 127) { format!("vel {x}") } else { note_name(x) };
            let label = format!("{xs}: {}", show(cur[i]));
            let anchor = if p.x > inner.center().x { egui::Align2::RIGHT_TOP } else { egui::Align2::LEFT_TOP };
            painter.text(Pos2::new(p.x + if p.x > inner.center().x { -4.0 } else { 4.0 }, inner.top()), anchor, label, font, vis.text_color());
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formatting() {
        assert_eq!(show(0.012), "0.012");
        assert_eq!(show(440.0), "440");
        assert_eq!(show(1.0e-7), "1.000e-7");
        assert_eq!(show(-3.708095), "-3.708");
        assert_eq!(note_name(60), "C4");
        assert_eq!(note_name(21), "A0");
    }

    /// The custom temperament's sliders take the names of the notes they
    /// tune, counted from the key it is laid on.
    #[test]
    fn custom_entries_follow_the_key() {
        let reg = piano_params::Registry::new();
        let name = |path: &str, key: i32| {
            let model = PianoModel { temperament: piano_core::params::TemperamentLaw { kind: 8, key, ..Default::default() }, ..Default::default() };
            label(reg.get(path).unwrap(), &model).into_owned()
        };
        assert_eq!(name("temperament.cents[0]", 0), reg.get("temperament.cents[0]").unwrap().meta.label);
        assert_eq!(name("temperament.cents[0]", 2), "Custom temperament: D");
        assert_eq!(name("temperament.cents[2]", 2), "Custom temperament: E");
        assert_eq!(name("temperament.cents[11]", 2), "Custom temperament: C#");
        assert_eq!(name("temperament.key", 2), "Temperament laid on");
    }

    /// Every name, label and help text shown has its glyphs in the
    /// interface's fonts (♯, ♭ or ∝ would be empty boxes).
    #[test]
    fn shown_texts_have_their_glyphs() {
        let ctx = egui::Context::default();
        // The frame's font atlas is never uploaded here: drop it knowingly.
        ctx.run_ui(Default::default(), |_| {}).textures_delta.clear();
        let reg = piano_params::Registry::new();
        let mut texts: Vec<String> = reg.params().iter().map(|p| p.meta.label.clone()).collect();
        for p in reg.params() {
            if let Some(h) = piano_params::help(&p.path) {
                texts.extend([h.what.to_string(), h.how.to_string()]);
            }
        }
        // The Model page's numbers.
        texts.push("1.70 × 1.30 m, open 45°".into());
        texts.extend(NOTE_CLASSES.iter().chain(piano_core::params::TemperamentLaw::NAMES.iter()).map(|s| s.to_string()));
        let font = egui::FontId::proportional(14.0);
        let missing: std::collections::BTreeSet<char> =
            ctx.fonts_mut(|f| texts.iter().flat_map(|t| t.chars()).filter(|&c| !f.has_glyph(&font, c)).collect());
        assert!(missing.is_empty(), "no glyph for {missing:?}");
    }

    #[test]
    fn temperaments_are_chosen_by_name() {
        let kinds = choices("temperament.kind").unwrap();
        assert_eq!(kinds[choice_index("temperament.kind", 3, kinds.len())], "Vallotti");
        // Any other value plays equal temperament, and is shown so.
        assert_eq!(kinds[choice_index("temperament.kind", 42, kinds.len())], "Equal");
        let keys = choices("temperament.key").unwrap();
        assert_eq!(keys[choice_index("temperament.key", -3, 12)], "A");
        assert!(choices("temperament.cents[0]").is_none());
        let mut m = PianoModel::default();
        assert!(!applies("temperament.cents[4]", &m) && !applies("temperament.key", &m));
        m.temperament.kind = 3;
        assert!(!applies("temperament.cents[4]", &m) && applies("temperament.key", &m));
        m.temperament.kind = 8;
        assert!(applies("temperament.cents[4]", &m));
    }
}

#[cfg(test)]
mod finite_tests {
    use super::*;
    use piano_params::Status;

    /// Records what reaches the control.
    #[derive(Default)]
    struct Seen(Vec<(String, Value)>, usize);

    impl PianoControl for Seen {
        fn model(&self) -> PianoModel {
            PianoModel::default()
        }
        fn begin_edit(&mut self, _path: &str) {
            self.1 += 1;
        }
        fn set(&mut self, path: &str, value: Value) {
            self.0.push((path.into(), value));
        }
        fn end_edit(&mut self, _path: &str) {}
        fn load(&mut self, _model: PianoModel) {}
        fn status(&self) -> Status {
            Status::default()
        }
    }

    /// A value typed that is not finite reaches neither the controller nor
    /// a plugin host; a finite one does (review of #110, remark 43).
    #[test]
    fn a_value_that_is_not_finite_never_leaves_the_editor() {
        let mut seen = Seen::default();
        for v in [f64::INFINITY, f64::NEG_INFINITY, f64::NAN] {
            set_once("compressor.makeup_db", Value::Float(v), &mut seen);
        }
        assert!(seen.0.is_empty() && seen.1 == 0, "{:?}", seen.0);
        set_once("compressor.makeup_db", Value::Float(6.0), &mut seen);
        assert_eq!(seen.0, vec![("compressor.makeup_db".to_string(), Value::Float(6.0))]);
    }
}
