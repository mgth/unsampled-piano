//! The instrument's interface: pages of parameters with the per-key laws
//! they shape, presets, and the engine's state. It draws into any egui
//! [`Ui`] and acts through [`PianoControl`], so the standalone player and
//! the plugin wrappers only provide the window and the control.

mod mics;
pub mod mock;
mod model;
pub mod sections;
pub mod shot;
mod simple;
mod sketches;
mod technician;
#[cfg(feature = "passes")]
mod even;
mod widgets;
mod wheel;

use std::path::PathBuf;

use egui::{RichText, Ui};
use piano_core::params::PianoModel;
use piano_params::{PianoControl, Registry};

use sections::{section_of, Section, View, SECTIONS};
pub use widgets::show as format_value;

/// The author's page for support.
const KOFI: &str = "https://ko-fi.com/mgth";

/// Page index of the MIDI map (after the sections).
const MIDI_PAGE: usize = usize::MAX;
/// Page index of the host's own page ([`HostPage`]).
const HOST_PAGE: usize = usize::MAX - 1;
/// Page index of the instrument's model ([`model::ModelView`]).
const MODEL_PAGE: usize = usize::MAX - 2;

/// Width of the column beside the view as it opens (the page chosen, the
/// help under it), the least it narrows to, and the least it leaves the
/// view.
const SIDE_WIDTH: f32 = 460.0;
const SIDE_MIN_WIDTH: f32 = 320.0;
const VIEW_MIN_WIDTH: f32 = 260.0;
/// Height of the help, under the page, before it was first laid out.
const HELP_HEIGHT: f32 = 40.0;

/// The least the help leaves the page above it, and the most of the column
/// it takes; the share of its room, and the least height, the view keeps over
/// the page's figures.
const PAGE_MIN_HEIGHT: f32 = 200.0;
const HELP_SHARE: f32 = 0.5;
const VIEW_SHARE: f32 = 0.45;
const VIEW_MIN_HEIGHT: f32 = 300.0;
/// The least a sketch narrows to so that a page's figures share a row.
const SKETCH_MIN_WIDTH: f32 = 280.0;

/// Takes `wanted` as the height a part of the column gets on the next
/// frame, drawn at once when it changed.
fn fit(ui: &Ui, height: &mut f32, wanted: f32) {
    if (*height - wanted).abs() > 0.5 {
        *height = wanted;
        ui.ctx().request_repaint();
    }
}

/// A page the host adds to the interface, listed last: the standalone
/// player's audio and MIDI settings (a plugin's host handles those).
pub trait HostPage: Send {
    /// Its name in the page list.
    fn title(&self) -> &str;
    /// Draws it into the central panel (scrolled).
    fn show(&mut self, ui: &mut Ui);
}

/// A bar the host adds above the status bar, on every page: the standalone
/// player's MIDI file transport.
pub trait HostBar: Send {
    fn show(&mut self, ui: &mut Ui);
}

pub struct PianoUi {
    registry: Registry,
    /// Section of each registry parameter.
    section: Vec<usize>,
    page: usize,
    search: String,
    /// Parameter whose help is shown (registry index).
    about: Option<usize>,
    /// The help shown under the page, as high as what it tells. Only its
    /// button in the top bar closes and opens it.
    help_open: bool,
    /// The column beside the view as last drawn.
    side_shown: Option<egui::Rect>,
    /// What the help and the page's figures take in height, as last laid
    /// out: each gets that much of the column, as far as it has it.
    help_height: f32,
    /// The page (and whether it is searched) `help_height` was grown on.
    help_page: (usize, bool),
    figures_height: f32,
    figures_shown: Option<egui::Rect>,
    /// The help as last drawn, and its button.
    help_shown: Option<egui::Rect>,
    help_button: Option<egui::Rect>,
    /// The temperament wheel as last drawn (Tuning page).
    wheel_shown: Option<egui::Rect>,
    mics: mics::MicView,
    model: model::ModelView,
    tech: technician::TechView,
    /// Parameter under the pointer (registry index), lighting its part in
    /// the page's sketch on the next frame.
    hovered: Option<usize>,
    /// Key picked on the string or plan sketch (none until one is), which
    /// they show and the 3D view marks.
    key: Option<u8>,
    /// Preset folder (TOML files), when the host has one: either flat, or
    /// `instruments/<family>/*.toml` and `listening/*.toml`. Saving writes
    /// here.
    presets: Option<PathBuf>,
    /// Read-only folders of the same layout listed after it (the presets
    /// installed with the program); a preset of the same name in an earlier
    /// folder hides theirs.
    factory: Vec<PathBuf>,
    preset_name: String,
    /// Last listening preset loaded in each listening group (Microphones,
    /// Room…): the groups combine, each shows its own choice.
    listening_names: std::collections::BTreeMap<String, String>,
    /// The touch chosen (`touch/*.toml`: a velocity law laid over the
    /// instrument, kept when another instrument loads), and the
    /// instrument's own law it replaced.
    touch: Option<(String, PathBuf)>,
    touch_base: Option<piano_core::params::VelocityLaw>,
    /// Result of the last preset action.
    message: Option<Result<String, String>>,
    /// CPU load shown: the peak over the last second (the status gives the
    /// peak since it was last read).
    load: LoadMeter,
    /// Clipping seen (held a few seconds), the limiter's and the
    /// compressor's reductions.
    clip: Hold,
    limiting: LoadMeter,
    compressing: LoadMeter,
    host_page: Option<Box<dyn HostPage>>,
    host_bar: Option<Box<dyn HostBar>>,
}

/// A count held for `HOLD_S` after it was last non-zero.
#[derive(Default)]
struct Hold {
    total: u32,
    last: Option<std::time::Instant>,
}

const HOLD_S: f32 = 3.0;

impl Hold {
    /// Adds this update's count; the count of the episode while it lasts.
    fn update(&mut self, n: u32) -> Option<u32> {
        let now = std::time::Instant::now();
        let held = self.last.is_some_and(|t| now.duration_since(t).as_secs_f32() < HOLD_S);
        if n > 0 {
            self.total = if held { self.total.saturating_add(n) } else { n };
            self.last = Some(now);
            return Some(self.total);
        }
        held.then_some(self.total)
    }
}

#[derive(Default)]
struct LoadMeter {
    peak: f32,
    shown: f32,
    since: Option<std::time::Instant>,
}

impl LoadMeter {
    fn update(&mut self, load: f32) -> f32 {
        self.peak = self.peak.max(load);
        let now = std::time::Instant::now();
        if self.since.is_none_or(|t| now.duration_since(t).as_secs_f32() >= 1.0) {
            (self.shown, self.peak, self.since) = (self.peak, 0.0, Some(now));
        }
        self.shown
    }
}

impl PianoUi {
    pub fn new(presets: Option<PathBuf>) -> Self {
        let registry = Registry::new();
        let section = registry.params().iter().map(|p| section_of(&p.path)).collect();
        Self {
            registry,
            section,
            // The musician's controls, beside the instrument as it plays.
            page: 0,
            search: String::new(),
            about: None,
            help_open: true,
            side_shown: None,
            help_height: HELP_HEIGHT,
            help_page: (0, true),
            figures_height: 0.0,
            figures_shown: None,
            help_shown: None,
            help_button: None,
            wheel_shown: None,
            mics: mics::MicView::default(),
            model: model::ModelView::default(),
            tech: technician::TechView::default(),
            hovered: None,
            key: None,
            presets,
            factory: Vec::new(),
            preset_name: String::new(),
            listening_names: Default::default(),
            touch: None,
            touch_base: None,
            message: None,
            load: LoadMeter::default(),
            clip: Hold::default(),
            limiting: LoadMeter::default(),
            compressing: LoadMeter::default(),
            host_page: None,
            host_bar: None,
        }
    }

    /// Lets the Model page's 3D view draw on the GPU: the host paints
    /// with egui_glow (eframe's glow renderer).
    #[cfg(feature = "gpu")]
    pub fn enable_gpu(&mut self) {
        self.model.enable_gpu();
    }

    /// Shows the Technician page's passes that render the instrument
    /// offline for minutes (Even the treble): the standalone player, where
    /// the processors are the player's own, not a plugin in a host.
    #[cfg(feature = "passes")]
    pub fn enable_passes(&mut self) {
        self.tech.passes = true;
    }

    /// Adds the host's page, listed after the others.
    pub fn set_host_page(&mut self, page: Box<dyn HostPage>) {
        self.host_page = Some(page);
    }

    /// Adds the host's bar, above the status bar.
    pub fn set_host_bar(&mut self, bar: Box<dyn HostBar>) {
        self.host_bar = Some(bar);
    }

    /// Adds read-only preset folders, listed after the one saving writes to
    /// (the same folder twice is listed once).
    pub fn add_preset_dirs(&mut self, dirs: impl IntoIterator<Item = PathBuf>) {
        let same = |a: &PathBuf, b: &PathBuf| a == b || a.canonicalize().ok().is_some_and(|x| b.canonicalize().ok() == Some(x));
        for d in dirs {
            if !self.presets.iter().chain(&self.factory).any(|x| same(x, &d)) {
                self.factory.push(d);
            }
        }
    }

    /// Every preset folder, the one saving writes to first.
    fn preset_roots(&self) -> Vec<PathBuf> {
        self.presets.iter().chain(&self.factory).cloned().collect()
    }

    /// The preset shown as loaded (its file name without `.toml`): in the
    /// menu of the listening group holding a file of that name, else as the
    /// instrument.
    pub fn set_preset_name(&mut self, name: &str) {
        if let Some(path) = merged(self.preset_roots().iter().map(|r| tomls(&r.join("touch")))).into_iter().find(|f| stem(f) == name) {
            self.touch = Some((name.into(), path));
            return;
        }
        for (group, files) in groups(&self.preset_roots(), "listening", "Listening") {
            if files.iter().any(|f| stem(f) == name) {
                self.listening_names.insert(group, name.into());
                return;
            }
        }
        self.preset_name = name.into();
    }

    /// Lays the chosen touch over a model about to load (an instrument, the
    /// defaults), remembering its own velocity law.
    fn with_touch(&mut self, m: PianoModel) -> PianoModel {
        let Some((_, path)) = &self.touch else { return m };
        self.touch_base = Some(m.velocity);
        piano_host::load_listening(path, &m).unwrap_or(m)
    }

    /// Chooses a touch over `model` (None: back to the instrument's own
    /// velocity law).
    fn set_touch(&mut self, control: &mut dyn PianoControl, model: &PianoModel, touch: Option<(String, PathBuf)>) -> Result<String, String> {
        // The instrument's own law, under any touch already laid over it.
        let mut base = *model;
        if let (Some(_), Some(v)) = (&self.touch, self.touch_base) {
            base.velocity = v;
        }
        let msg = match &touch {
            Some((name, path)) => {
                let m = piano_host::load_listening(path, &base)?;
                control.load(m);
                format!("Touch: {name}")
            }
            None => {
                control.load(base);
                "The instrument's own touch".to_string()
            }
        };
        self.touch_base = touch.as_ref().map(|_| base.velocity);
        self.touch = touch;
        Ok(msg)
    }

    /// Shows the help of the parameter at `path`, if it exists.
    pub fn show_help(&mut self, path: &str) {
        self.about = self.registry.params().iter().position(|p| p.path == path);
    }

    /// Opens the page with this title (case-insensitive), "MIDI" or the
    /// host page's.
    pub fn open_page(&mut self, title: &str) {
        if title.eq_ignore_ascii_case("midi") {
            self.page = MIDI_PAGE;
            self.search.clear();
        } else if let Some(mode) = title.strip_prefix("Model").or_else(|| title.strip_prefix("model")) {
            self.page = MODEL_PAGE;
            self.search.clear();
            // "Model", "Model live", "Model editor", then "realistic" for
            // the 3D view's realistic look, "fallboard" to shut it,
            // "front=<0…1>" for how see-through the front above it is,
            // "orbit=yaw,pitch,dist,x,y,z"
            // for its camera and "hide=names,lid,case,frame,mics" (visual
            // checks).
            for word in mode.split_whitespace() {
                match word.to_ascii_lowercase().as_str() {
                    "live" => self.model.mode = model::Mode::Live,
                    "editor" => self.model.mode = model::Mode::Editor,
                    "static" => self.model.mode = model::Mode::Static,
                    "realistic" => self.model.realistic = true,
                    "fallboard" => self.model.fallboard = true,
                    w => {
                        if let Some(v) = w.strip_prefix("orbit=").and_then(|v| v.split(',').map(|x| x.parse().ok()).collect::<Option<Vec<f32>>>()) {
                            self.model.set_orbit(&v);
                        }
                        if let Some(v) = w.strip_prefix("front=").and_then(|v| v.parse().ok()) {
                            self.model.front_clear = v;
                        }
                        for part in w.strip_prefix("hide=").unwrap_or_default().split(',') {
                            self.model.hide(part);
                        }
                    }
                }
            }
        } else if self.host_page.as_ref().is_some_and(|h| h.title().eq_ignore_ascii_case(title)) {
            self.page = HOST_PAGE;
            self.search.clear();
        } else if let Some(i) = SECTIONS.iter().position(|s| s.title.eq_ignore_ascii_case(title)) {
            self.page = i;
            self.search.clear();
        }
    }

    /// Draws the whole interface into `ui` (the window's root).
    pub fn show(&mut self, ui: &mut Ui, control: &mut dyn PianoControl) {
        // A pass over sets its places before the frame's model is taken,
        // whatever page is shown.
        self.tech.finish_passes(control);
        let model = control.model();
        let status = control.status();
        if status.rebuilding {
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(50));
        }

        let learning = control.midi().and_then(|l| l.learning().map(String::from));
        if learning.is_some()
            && ui.input(|i| i.key_pressed(egui::Key::Escape))
            && let Some(l) = control.midi()
        {
            l.cancel();
        }

        egui::Panel::top("piano-top").show(ui, |ui| {
            ui.add_space(4.0);
            // The Help button first, at the right: the only way to close the
            // panel, it must stay in sight. The rest wraps in the room left.
            // (Rows a line high: a separator takes all the height it is given;
            // left to right, as the bar reads, inside the right-to-left row.)
            ui.horizontal(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                    let help = ui.toggle_value(&mut self.help_open, "Help");
                    self.help_button = Some(help.rect);
                    help.on_hover_text("Under the page, what the control last moved or clicked does");
                    let row = egui::vec2(ui.available_width(), ui.spacing().interact_size.y);
                    ui.allocate_ui_with_layout(row, egui::Layout::left_to_right(egui::Align::Center).with_main_wrap(true), |ui| {
                        ui.heading("Unsampled Piano");
                        ui.separator();
                        self.preset_bar(ui, control, &model);
                    });
                });
            });
            if let Some(path) = &learning {
                let label = self.registry.get(path).map_or(path.as_str().into(), |p| widgets::label(p, &model));
                ui.horizontal(|ui| {
                    ui.label(RichText::new(format!("Move a controller over part of its travel for \u{201c}{label}\u{201d}…")).color(widgets::LIVE));
                    if ui.small_button("Cancel").clicked()
                        && let Some(l) = control.midi()
                    {
                        l.cancel();
                    }
                    ui.label(RichText::new("(Esc)").weak());
                });
            }
            ui.add_space(2.0);
        });

        egui::Panel::bottom("piano-status").show(ui, |ui| {
            ui.horizontal(|ui| {
                if status.rebuilding {
                    ui.spinner();
                    ui.label("Rebuilding the instrument…");
                } else if let Some(t) = status.last_build {
                    ui.label(RichText::new(format!("Instrument built in {} ms", t.as_millis())).weak());
                }
                ui.separator();
                ui.label(format!("{} voices", status.voices));
                ui.separator();
                ui.label(format!("CPU {:.0} %", 100.0 * self.load.update(status.load))).on_hover_text("Audio callback time over buffer duration, peak of the last second");
                if let Some(short) = status.short_term_lufs {
                    ui.separator();
                    let show = |v: f32| if v > -70.0 { format!("{v:.1} LUFS") } else { "— LUFS".into() };
                    let integrated = status.integrated_lufs.map_or("nothing yet".into(), show);
                    let meter = ui.add(egui::Label::new(show(short)).sense(egui::Sense::click())).on_hover_text(format!(
                        "Loudness of the output over the last 3 s (EBU R128 short-term). Integrated since the last reset: {integrated}; \
                         click to start it again.\n\nA real piano recorded at one fixed gain sits at −19 to −27 LUFS from loud to soft \
                         pieces, its peaks about 20 dB above. Records and the system's sounds sit at −14 LUFS or louder because they \
                         are compressed and limited: the compressor and the limiter's look-ahead (Player page) do that, when asked."
                    ));
                    if meter.clicked() {
                        control.reset_loudness();
                    }
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.hyperlink_to("Support on Ko-fi", KOFI)
                        .on_hover_text("Unsampled Piano is free software: a coffee keeps it going");
                    widgets::heart(ui);
                });
            });
            // What comes and goes (gain reductions, clipping, warnings) on a
            // row of its own, always there and one line high, even empty:
            // the panels above never move when an indicator comes or goes
            // (a key held in the 3D view stays under the pointer). At the
            // narrowest editor the first row keeps its place; the error, the
            // only long text, is cut to the width left (whole on hover).
            let compressing = self.compressing.update(status.compression_db);
            let limiting = self.limiting.update(status.limiting_db);
            let clipped = self.clip.update(status.clipped);
            let row = ui.spacing().interact_size.y;
            ui.allocate_ui_with_layout(egui::vec2(ui.available_width(), row), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                ui.set_min_height(row);
                let mut first = true;
                if compressing > 0.05 {
                    if !std::mem::replace(&mut first, false) {
                        ui.separator();
                    }
                    ui.label(format!("Compressor -{compressing:.1} dB")).on_hover_text("The compressor's largest gain reduction in the last second, before its make-up gain.");
                }
                if limiting > 0.05 {
                    if !std::mem::replace(&mut first, false) {
                        ui.separator();
                    }
                    ui.label(format!("Limiter -{limiting:.1} dB")).on_hover_text("The output limiter lowered the level by this much in the last second, so that nothing clips.");
                }
                if let Some(n) = clipped {
                    if !std::mem::replace(&mut first, false) {
                        ui.separator();
                    }
                    ui.colored_label(ui.visuals().error_fg_color, "CLIP").on_hover_text(format!(
                        "{n} samples above full scale in the last seconds (peak {:+.1} dBFS): they clip further down the chain. \
                         Lower the output gain, or turn the limiter on (Player page).",
                        20.0 * status.peak.max(1e-6).log10()
                    ));
                }
                if status.doubled_notes > 0 {
                    if !std::mem::replace(&mut first, false) {
                        ui.separator();
                    }
                    ui.colored_label(ui.visuals().warn_fg_color, format!("{} doubled MIDI notes", status.doubled_notes)).on_hover_text(
                        "The same note arrived twice: a keyboard sending on two channels (a second zone), or connected twice. \
                         The piano ignores the doubles; to avoid them, listen to one MIDI channel or turn off the keyboard's second zone.",
                    );
                }
                if let Some(e) = &status.error {
                    if !std::mem::replace(&mut first, false) {
                        ui.separator();
                    }
                    ui.add(egui::Label::new(RichText::new(e).color(ui.visuals().error_fg_color)).truncate()).on_hover_text(e);
                }
            });
        });

        if let Some(bar) = self.host_bar.as_mut() {
            egui::Panel::bottom("piano-host-bar").show(ui, |ui| {
                ui.add_space(2.0);
                bar.show(ui);
                ui.add_space(2.0);
            });
        }

        egui::Panel::left("piano-pages").resizable(false).show(ui, |ui| {
            ui.add_space(6.0);
            ui.add(egui::TextEdit::singleline(&mut self.search).hint_text("Search…").desired_width(140.0));
            ui.add_space(6.0);
            if ui
                .selectable_label(self.page == MODEL_PAGE && self.search.is_empty(), "Model")
                .on_hover_text("The instrument in numbers, what it does now as it plays, or its geometry to edit on the plan")
                .clicked()
            {
                self.page = MODEL_PAGE;
                self.search.clear();
            }
            ui.add_space(6.0);
            for (i, s) in SECTIONS.iter().enumerate() {
                if !self.section.contains(&i) && s.view != View::Technician {
                    continue;
                }
                if ui.selectable_label(self.page == i && self.search.is_empty(), s.title).clicked() {
                    self.page = i;
                    self.search.clear();
                }
            }
            if control.midi().is_some() {
                ui.add_space(6.0);
                if ui.selectable_label(self.page == MIDI_PAGE && self.search.is_empty(), "MIDI").clicked() {
                    self.page = MIDI_PAGE;
                    self.search.clear();
                }
            }
            if let Some(h) = &self.host_page {
                ui.add_space(6.0);
                if ui.selectable_label(self.page == HOST_PAGE && self.search.is_empty(), h.title()).clicked() {
                    self.page = HOST_PAGE;
                    self.search.clear();
                }
            }
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                widgets::kind_mark(ui, true);
                ui.label(RichText::new("live").small().weak());
                widgets::kind_mark(ui, false);
                ui.label(RichText::new("rebuild").small().weak());
            });
        });

        // Beside the view: the page chosen, the help under it. No wider
        // than leaves the view its room.
        let widest = (ui.available_width() - VIEW_MIN_WIDTH).max(SIDE_MIN_WIDTH);
        self.help_shown = None;
        let (about, tech_about) = (self.about, self.tech.about);
        let side = egui::Panel::right("piano-side").resizable(true).default_size(SIDE_WIDTH.min(widest)).size_range(SIDE_MIN_WIDTH..=widest).show(ui, |ui| {
            if self.help_open {
                // As high as the longest help read on this page, so that it
                // reads without scrolling and the rows above keep their room
                // from one help to the next; half the column at most.
                if self.help_page != (self.page, self.search.is_empty()) {
                    self.help_page = (self.page, self.search.is_empty());
                    self.help_height = HELP_HEIGHT;
                }
                let column = ui.available_height();
                let height = self.help_height.min(column * HELP_SHARE).min((column - PAGE_MIN_HEIGHT).max(HELP_HEIGHT));
                let panel = egui::Panel::bottom("piano-about").resizable(false).exact_size(height).frame(egui::Frame::NONE).show(ui, |ui| {
                    egui::ScrollArea::vertical().id_salt("piano-about").auto_shrink(false).min_scrolled_height(0.0).show(ui, |ui| {
                        ui.add_space(6.0);
                        // Laid out in a child the panel does not size itself on:
                        // egui may wrap a text a hair wider than the column (a
                        // heading wrapped after the live mark, a long word), and
                        // the panel would grow by that much with each one.
                        let width = ui.available_width();
                        let mut inner = ui.new_child(egui::UiBuilder::new().max_rect(ui.available_rect_before_wrap()).layout(*ui.layout()));
                        match self.about {
                            _ if self.tech.about.is_some() => {
                                technician::about(&mut inner, self.tech.about.unwrap_or_default(), &model, self.key);
                            }
                            Some(i) => {
                                let p = &self.registry.params()[i];
                                // Its sketch is not drawn twice: the page shows it under the view.
                                let drawn = self.figured().is_some_and(|s| matches!((s.view, sketches::locate(&p.path)), (View::Sketches(list), Some((k, _))) if list.contains(&k)));
                                widgets::about(&mut inner, p, piano_params::get(&model, &p.path), &model, &mut self.key, !drawn);
                            }
                            None => {
                                inner.label(RichText::new("Move a control or click its name to read here what it does.").weak());
                            }
                        }
                        ui.allocate_space(egui::vec2(width, inner.min_rect().height()));
                        let wanted = 6.0 + inner.min_rect().height() + 6.0;
                        if wanted > self.help_height {
                            fit(ui, &mut self.help_height, wanted);
                        }
                    });
                });
                self.help_shown = Some(panel.response.rect);
            }
            egui::CentralPanel::default().frame(egui::Frame::NONE).show(ui, |ui| {
                // A scope of its own: the help opening under it must not
                // shift its widgets' ids (a slider being dragged would let go).
                ui.scope_builder(egui::UiBuilder::new().scope_id(egui::Id::NULL.with("piano-central")), |ui| {
                    // Scrolled across too: a page wider than the column must
                    // not widen it.
                    egui::ScrollArea::both().auto_shrink(false).show(ui, |ui| {
                        ui.add_space(4.0);
                        if self.page == MIDI_PAGE && self.search.is_empty() {
                            self.midi_page(ui, control);
                        } else if self.page == MODEL_PAGE && self.search.is_empty() {
                            self.model_page(ui, control, &model);
                        } else if let (HOST_PAGE, true, Some(h)) = (self.page, self.search.is_empty(), self.host_page.as_mut()) {
                            h.show(ui);
                        } else {
                            self.page(ui, control, &model);
                        }
                    });
                });
            });
        });
        self.side_shown = Some(side.response.rect);

        // The instrument, in sight whatever the page; under it the page's
        // sketches and curves, across the view's width, so that the rows
        // beside keep the column to themselves.
        self.figures_shown = None;
        egui::CentralPanel::default().show(ui, |ui| {
            if let Some(s) = self.figured() {
                // The view's room first, the larger of its share and its
                // least height; the figures have what is left.
                let room = ui.available_height();
                let view = (room * VIEW_SHARE).max(VIEW_MIN_HEIGHT).min(room);
                let height = self.figures_height.min(room - view);
                let panel = egui::Panel::bottom("piano-figures").resizable(false).exact_size(height).frame(egui::Frame::NONE).show(ui, |ui| {
                    let area = egui::ScrollArea::vertical().id_salt("piano-figures").auto_shrink(false).min_scrolled_height(0.0).show(ui, |ui| {
                        ui.add_space(6.0);
                        let drawn: &[sketches::Sketch] = match s.view {
                            View::Sketches(list) => list,
                            _ => &[],
                        };
                        self.figures(ui, drawn, s.curves, control, &model);
                    });
                    fit(ui, &mut self.figures_height, area.content_size.y);
                });
                self.figures_shown = Some(panel.response.rect);
            }
            egui::CentralPanel::default().frame(egui::Frame::NONE).show(ui, |ui| {
                ui.scope_builder(egui::UiBuilder::new().scope_id(egui::Id::NULL.with("piano-view")), |ui| {
                    egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                        let lit = self.hovered.and_then(|i| sketches::locate(&self.registry.params()[i].path)).map_or(&[][..], |(_, parts)| parts);
                        if let Some(page) = self.model.show(ui, control, &model, &self.registry, self.key, lit) {
                            self.open_page(page);
                        }
                    });
                });
            });
        });
        // The help last asked for, a parameter's or a table's, is shown.
        if self.about != about {
            self.tech.about = None;
        } else if self.tech.about != tech_about && self.tech.about.is_some() {
            self.about = None;
        }
        self.tech.end_frame(control);
    }

    /// The section shown when it has sketches or curves: they go under the
    /// view.
    fn figured(&self) -> Option<&'static Section> {
        let s = SECTIONS.get(self.page).filter(|_| self.search.is_empty())?;
        (matches!(s.view, View::Sketches(list) if !list.is_empty()) || !s.curves.is_empty()).then_some(s)
    }

    fn page(&mut self, ui: &mut Ui, control: &mut dyn PianoControl, model: &PianoModel) {
        let values = self.registry.read(model);
        let needle = self.search.to_lowercase();
        let searching = !needle.is_empty();
        let shown: Vec<usize> = (0..self.registry.params().len())
            .filter(|&i| {
                let p = &self.registry.params()[i];
                (if searching {
                    p.path.to_lowercase().contains(&needle) || widgets::label(p, model).to_lowercase().contains(&needle)
                } else {
                    self.section[i] == self.page
                }) && widgets::applies(&p.path, model)
            })
            .collect();

        if !searching {
            let s = &SECTIONS[self.page.min(SECTIONS.len() - 1)];
            ui.heading(s.title);
            if s.view == View::Simple {
                let shown = simple::show(ui, &self.registry, &values, control);
                if let Some(i) = shown.clicked {
                    self.about = Some(i);
                }
                if shown.touched.is_some() {
                    self.about = shown.touched;
                }
                self.hovered = shown.hovered;
                return;
            }
            if s.view == View::Technician {
                self.tech.show(ui, control, model, &mut self.key);
                self.hovered = None;
                return;
            }
            if s.view == View::Mics {
                self.mics.show(ui, control, model);
                ui.add_space(8.0);
            }
            ui.add_space(8.0);
        } else if searching && shown.is_empty() {
            ui.label("No parameter matches.");
        }

        // One grid for the page (aligned columns), a header row per
        // sub-section (the path before the last '.'), switches first.
        let params = self.registry.params();
        let group = |i: usize| params[i].path.rsplit_once('.').map(|(g, _)| g);
        let mut shown = shown;
        shown.sort_by_key(|&i| (group(i), !matches!(params[i].default, piano_params::Value::Bool(_)), &params[i].path));
        widgets::fit_sliders(ui, shown.iter().map(|&i| widgets::label(&params[i], model).into_owned()));
        let mut hovered = None;
        egui::Grid::new(("params", self.page, searching)).num_columns(5).striped(true).spacing([12.0, 4.0]).show(ui, |ui| {
            let mut last = None;
            for (k, &i) in shown.iter().enumerate() {
                let g = group(i);
                if k == 0 || g != last {
                    if k > 0 {
                        ui.end_row();
                    }
                    ui.label(RichText::new(group_title(g)).strong());
                    ui.end_row();
                    last = g;
                }
                let row = widgets::param_row(ui, &params[i], values[i], control);
                if row.label.clicked() {
                    self.about = Some(i);
                }
                // Moving a value shows its help; pointing at the name or
                // the value lights its part in the page's sketch.
                if row.touched {
                    self.about = Some(i);
                }
                if row.label.hovered() || row.pointing {
                    hovered = Some(i);
                }
                ui.end_row();
            }
        });
        self.hovered = hovered;
    }

    /// The Model page: what goes with the view's mode.
    fn model_page(&mut self, ui: &mut Ui, control: &mut dyn PianoControl, model: &PianoModel) {
        ui.heading("Model");
        let values = self.registry.read(model);
        let shown = self.model.side(ui, control, model, &self.registry, &values);
        if let Some(i) = shown.clicked {
            self.about = Some(i);
        }
        if shown.touched.is_some() {
            self.about = shown.touched;
        }
        self.hovered = shown.hovered;
    }

    /// A page's sketches and curves, packed in rows: sketches up to 380 px
    /// wide, curves sharing the width (at least 160 px each).
    fn figures(&mut self, ui: &mut Ui, drawn: &[sketches::Sketch], curves: &[sections::Curve], control: &mut dyn PianoControl, model: &PianoModel) {
        enum Fig<'a> {
            Sketch(sketches::Sketch),
            Curve(&'a sections::Curve),
        }
        let gap = ui.spacing().item_spacing.x;
        let avail = ui.available_width();
        let (ns, n) = (drawn.len() as f32, curves.len() as f32);
        // All in one row where the sketches can narrow to make it; the
        // sketches in a row otherwise, the curves after them.
        let one_row = n > 0.0 && ns * SKETCH_MIN_WIDTH + n * 160.0 + gap * (ns + n - 1.0) <= avail;
        let beside = if one_row { n * (160.0 + gap) } else { 0.0 };
        let sketch_w = ((avail - beside - gap * (ns - 1.0)) / ns.max(1.0)).clamp(SKETCH_MIN_WIDTH.min(avail), 380.0);
        let rest = if one_row { avail - ns * (sketch_w + gap) } else { avail };
        let curve_w = ((rest - gap * (n - 1.0)) / n.max(1.0)).clamp(160.0, 420.0);
        let figs: Vec<(Fig, f32)> = drawn
            .iter()
            .map(|&s| (Fig::Sketch(s), sketch_w))
            .chain(curves.iter().map(|c| (Fig::Curve(c), curve_w)))
            .collect();
        let mut rows: Vec<Vec<&(Fig, f32)>> = vec![vec![]];
        let mut used = 0.0;
        for f in &figs {
            if used > 0.0 && used + gap + f.1 > avail {
                rows.push(vec![]);
                used = 0.0;
            }
            used += if used > 0.0 { gap } else { 0.0 } + f.1;
            rows.last_mut().unwrap().push(f);
        }
        let reference = PianoModel::default();
        // The row pointed at, or else the parameter the help tells of:
        // its sketch is this one, the help not drawing it again.
        let path = self.hovered.or(self.about.filter(|_| self.help_open && self.tech.about.is_none())).map_or(String::new(), |i| self.registry.params()[i].path.clone());
        for row in rows {
            ui.horizontal_top(|ui| {
                for (fig, w) in row {
                    match fig {
                        // The wheel's notes are dragged here.
                        Fig::Sketch(sketches::Sketch::Temperament) => {
                            let lit = sketches::lit_in(sketches::Sketch::Temperament, &path);
                            self.wheel_shown = Some(wheel::edit(ui, control, model, lit, *w).rect);
                        }
                        Fig::Sketch(s) => {
                            sketches::draw(ui, *s, model, &path, &mut self.key, *w)
                                .on_hover_text("Hover a parameter to see where it acts; click its name for details");
                        }
                        Fig::Curve(c) => widgets::curve(ui, c, model, &reference, *w),
                    }
                }
            });
        }
        if !curves.is_empty() {
            ui.label(RichText::new("Faint: default instrument").small().weak());
        }
    }

    /// The controllers mapped, with the values at CC 0 and 127.
    fn midi_page(&mut self, ui: &mut Ui, control: &mut dyn PianoControl) {
        ui.heading("MIDI controllers");
        let model = control.model();
        let Some(learn) = control.midi() else { return };
        ui.label(
            RichText::new(
                "Click the MIDI button of a parameter, then move a knob or fader. Live parameters follow the \
                 controller as you play; the others rebuild the instrument when it stops moving.",
            )
            .weak(),
        );
        ui.add_space(8.0);
        if learn.map().mappings.is_empty() {
            ui.label("No controller mapped yet.");
            return;
        }
        let mut remove = None;
        let mut range = None;
        egui::Grid::new("midi-map").num_columns(5).striped(true).spacing([12.0, 4.0]).show(ui, |ui| {
            ui.label(RichText::new("CC").strong());
            ui.label(RichText::new("Parameter").strong());
            ui.label(RichText::new("At 0").strong());
            ui.label(RichText::new("At 127").strong());
            ui.label("");
            ui.end_row();
            for m in &learn.map().mappings {
                let Some(p) = self.registry.get(&m.path) else { continue };
                ui.label(format!("{}", m.cc));
                ui.horizontal(|ui| {
                    widgets::kind_mark(ui, matches!(p.kind, piano_params::Kind::Live(_)));
                    ui.label(widgets::label(p, &model)).on_hover_text(&m.path);
                });
                let (mut lo, mut hi) = (m.min, m.max);
                let speed = (p.meta.max - p.meta.min).abs() / 300.0;
                let unit = if p.meta.unit.is_empty() { String::new() } else { format!(" {}", p.meta.unit) };
                let a = ui.add(egui::DragValue::new(&mut lo).speed(speed).custom_formatter(|v, _| widgets::show(v)).suffix(&unit));
                let b = ui.add(egui::DragValue::new(&mut hi).speed(speed).custom_formatter(|v, _| widgets::show(v)).suffix(&unit));
                if a.changed() || b.changed() {
                    range = Some((m.path.clone(), lo, hi));
                }
                if ui.small_button("Remove").clicked() {
                    remove = Some(m.path.clone());
                }
                ui.end_row();
            }
        });
        if let Some((path, lo, hi)) = range {
            learn.set_range(&path, lo, hi);
        }
        if let Some(path) = remove {
            learn.unmap(&path);
        }
    }

    fn preset_bar(&mut self, ui: &mut Ui, control: &mut dyn PianoControl, model: &PianoModel) {
        let roots = self.preset_roots();
        if !roots.is_empty() {
            let structured = roots.iter().any(|d| d.join("instruments").is_dir() || d.join("listening").is_dir());
            if structured {
                // Instruments, grouped by family (sub-folders; loose files last).
                let families = groups(&roots, "instruments", "Other");
                egui::ComboBox::from_id_salt("instrument")
                    .selected_text(if self.preset_name.is_empty() { "Instrument…" } else { &self.preset_name })
                    .height(600.0)
                    .show_ui(ui, |ui| {
                        for (family, files) in &families {
                            ui.label(RichText::new(family).strong());
                            for path in files {
                                let n = stem(path);
                                if ui.selectable_label(n == self.preset_name, format!("   {n}")).clicked() {
                                    self.message = Some(match piano_host::load_instrument(path, model) {
                                        Ok(m) => {
                                            control.load(self.with_touch(m));
                                            self.preset_name = n.clone();
                                            Ok(format!("Loaded {}", path.display()))
                                        }
                                        Err(e) => Err(e),
                                    });
                                }
                            }
                        }
                    });
                // Listening: one menu per group (sub-folder: Microphones,
                // Room…); each preset changes only its own part, so the
                // groups combine.
                for (group, files) in &groups(&roots, "listening", "Listening") {
                    let current = self.listening_names.get(group).cloned().unwrap_or_default();
                    egui::ComboBox::from_id_salt(("listening", group.as_str()))
                        .selected_text(if current.is_empty() { format!("{group}…") } else { current.clone() })
                        .show_ui(ui, |ui| {
                            for path in files {
                                let n = stem(path);
                                if ui.selectable_label(n == current, &n).clicked() {
                                    self.message = Some(piano_host::load_listening(path, model).map(|m| {
                                        control.load(m);
                                        self.listening_names.insert(group.clone(), n.clone());
                                        format!("{group}: {}", path.display())
                                    }));
                                }
                            }
                        });
                }
                // Touch: how the velocities become hammer speeds, over any
                // instrument (e.g. MIDI recorded from pianists).
                let touches = merged(roots.iter().map(|r| tomls(&r.join("touch"))));
                if !touches.is_empty() {
                    let current = self.touch.as_ref().map(|t| t.0.clone());
                    let mut chosen = None;
                    egui::ComboBox::from_id_salt("touch")
                        .selected_text(current.clone().unwrap_or_else(|| "Touch…".into()))
                        .show_ui(ui, |ui| {
                            if ui.selectable_label(current.is_none(), "Instrument's own").clicked() {
                                chosen = Some(None);
                            }
                            for path in &touches {
                                let n = stem(path);
                                if ui.selectable_label(current.as_deref() == Some(n.as_str()), &n).clicked() {
                                    chosen = Some(Some((n, path.clone())));
                                }
                            }
                        })
                        .response
                        .on_hover_text("How MIDI velocities become hammer speeds, laid over the instrument (kept when another instrument loads)");
                    if let Some(t) = chosen {
                        self.message = Some(self.set_touch(control, model, t));
                    }
                }
            } else {
                egui::ComboBox::from_id_salt("preset")
                    .selected_text(if self.preset_name.is_empty() { "Preset…" } else { &self.preset_name })
                    .show_ui(ui, |ui| {
                        for path in merged(roots.iter().map(|d| tomls(d))) {
                            let n = stem(&path);
                            if ui.selectable_label(n == self.preset_name, &n).clicked() {
                                self.message = Some(match piano_host::load_preset(&path) {
                                    Ok(m) => {
                                        control.load(m);
                                        self.preset_name = n;
                                        Ok(format!("Loaded {}", path.display()))
                                    }
                                    Err(e) => Err(e),
                                });
                            }
                        }
                    });
            }
        }
        // Saving: into the first folder (an installed preset of the same
        // name stays, hidden by the saved one).
        if let Some(dir) = self.presets.clone() {
            let structured = roots.iter().any(|d| d.join("instruments").is_dir() || d.join("listening").is_dir());
            let target = if structured { dir.join("instruments") } else { dir };
            ui.add(egui::TextEdit::singleline(&mut self.preset_name).hint_text("name").desired_width(120.0));
            let name = self.preset_name.trim().to_string();
            let valid = !name.is_empty() && !name.contains(['/', '\\']);
            let path = target.join(format!("{name}.toml"));
            let exists = valid && path.exists();
            let save = egui::Button::new(if exists { "Overwrite" } else { "Save" });
            if ui.add_enabled(valid, save).on_hover_text("Write the current settings as a preset").clicked() {
                let _ = std::fs::create_dir_all(&target);
                self.message = Some(piano_host::save_preset(model, &path).map(|()| format!("Saved {}", path.display())));
            }
        }
        if ui.button("Defaults").on_hover_text("Back to the default instrument (the listening set-up and the touch stay)").clicked() {
            let m = self.with_touch(piano_host::with_listening(&PianoModel::default(), model));
            control.load(m);
            self.preset_name.clear();
            self.message = None;
        }
        match &self.message {
            Some(Ok(m)) => {
                ui.label(RichText::new(m).weak());
            }
            Some(Err(e)) => {
                ui.colored_label(ui.visuals().error_fg_color, e);
            }
            None => {}
        }
    }
}

/// The presets of `sub` (instruments, listening) over every folder, by
/// group: one per sub-folder name, sorted, then the loose files under
/// `loose`. In each group a name appears once, from the first folder.
fn groups(roots: &[PathBuf], sub: &str, loose: &str) -> Vec<(String, Vec<PathBuf>)> {
    let mut named: std::collections::BTreeMap<String, Vec<Vec<PathBuf>>> = Default::default();
    for root in roots {
        for d in subdirs(&root.join(sub)) {
            named.entry(stem_dir(&d)).or_default().push(tomls(&d));
        }
    }
    let mut out: Vec<(String, Vec<PathBuf>)> = named.into_iter().map(|(g, lists)| (g, merged(lists))).collect();
    let rest = merged(roots.iter().map(|r| tomls(&r.join(sub))));
    if !rest.is_empty() {
        out.push((loose.into(), rest));
    }
    out
}

/// Files of several folders, sorted by name, each name once (the first).
fn merged(lists: impl IntoIterator<Item = Vec<PathBuf>>) -> Vec<PathBuf> {
    let mut seen = std::collections::BTreeMap::new();
    for list in lists {
        for p in list {
            seen.entry(stem(&p)).or_insert(p);
        }
    }
    seen.into_values().collect()
}

fn stem_dir(dir: &std::path::Path) -> String {
    dir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

/// Sub-folders of a folder, sorted.
fn subdirs(dir: &std::path::Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect();
    v.sort();
    v
}

/// The `.toml` files of a folder, sorted.
fn tomls(dir: &std::path::Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "toml") && p.is_file())
        .collect();
    v.sort();
    v
}

fn stem(path: &std::path::Path) -> String {
    path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default()
}

/// "soundboard" → "Soundboard"; top-level fields → "General".
fn group_title(group: Option<&str>) -> String {
    let g = group.unwrap_or("general").replace('_', " ");
    let mut c = g.chars();
    c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The saved folder and a shipped one merge by group, the saved preset
    /// hiding the shipped one of the same name.
    #[test]
    fn preset_folders_merge() {
        let base = std::env::temp_dir().join(format!("piano-ui-presets-{}", std::process::id()));
        let (user, shipped) = (base.join("user"), base.join("shipped"));
        for (dir, file) in [
            (&shipped, "instruments/Grand/concert.toml"),
            (&shipped, "instruments/Grand/studio.toml"),
            (&shipped, "listening/Room/hall.toml"),
            (&user, "instruments/Grand/concert.toml"),
            (&user, "instruments/Upright/mine.toml"),
        ] {
            let path = dir.join(file);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, "").unwrap();
        }
        let mut ui = PianoUi::new(Some(user.clone()));
        ui.add_preset_dirs([shipped.clone(), user.clone()]);
        assert_eq!(ui.preset_roots(), vec![user.clone(), shipped.clone()]);
        let names = groups(&ui.preset_roots(), "instruments", "Other");
        assert_eq!(names[0].0, "Grand");
        assert_eq!(names[0].1, vec![user.join("instruments/Grand/concert.toml"), shipped.join("instruments/Grand/studio.toml")]);
        assert_eq!(names[1].0, "Upright");
        ui.set_preset_name("hall");
        assert_eq!(ui.listening_names.get("Room").map(String::as_str), Some("hall"));
        std::fs::remove_dir_all(&base).unwrap();
    }
}

#[cfg(test)]
mod touch_tests {
    use super::*;
    use crate::mock::MockControl;

    #[test]
    fn a_touch_lies_over_any_instrument() {
        let dir = std::env::temp_dir().join(format!("piano-ui-touch-{}", std::process::id()));
        let touch = dir.join("touch").join("fast.toml");
        std::fs::create_dir_all(touch.parent().unwrap()).unwrap();
        std::fs::write(&touch, "[velocity]\nvmax = 9.0\n").unwrap();
        let mut ui = PianoUi::new(Some(dir.clone()));
        let own = PianoModel::default().velocity;
        let mut control = MockControl::new(PianoModel::default());

        let m = control.model();
        ui.set_touch(&mut control, &m, Some(("fast".into(), touch.clone()))).unwrap();
        assert_eq!(control.model().velocity.vmax, 9.0);
        // The defaults (or another instrument) load with the touch over them.
        let again = ui.with_touch(PianoModel::default());
        assert_eq!((again.velocity.vmax, again.velocity.vmin), (9.0, own.vmin));
        // Back to the instrument's own law.
        let m = control.model();
        ui.set_touch(&mut control, &m, None).unwrap();
        assert_eq!(control.model().velocity, own);
        assert_eq!(ui.with_touch(PianoModel::default()).velocity, own);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}

#[cfg(test)]
mod slider_tests {
    use super::*;
    use crate::mock::MockControl;
    use egui::{Event, PointerButton, Pos2, RawInput, Rect, Vec2};

    fn frame(ui: &mut PianoUi, control: &mut MockControl, ctx: &egui::Context, events: Vec<Event>) {
        frame_at(Vec2::new(1100.0, 800.0), ui, control, ctx, events);
    }

    fn frame_at(size: Vec2, ui: &mut PianoUi, control: &mut MockControl, ctx: &egui::Context, events: Vec<Event>) {
        // A frame every 1/60 s (double clicks are told apart by time).
        let time = Some(ctx.input(|i| i.time) + 1.0 / 60.0);
        let input = RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)), events, time, ..Default::default() };
        ctx.run_ui(input, |root| ui.show(root, control)).drop_without_applying_deltas();
    }

    #[test]
    fn a_slider_lights_its_part_and_opens_its_help() {
        let ctx = egui::Context::default();
        let mut ui = PianoUi::new(None);
        ui.open_page("Hammer");
        let mut control = MockControl::new(PianoModel::default());
        frame(&mut ui, &mut control, &ctx, vec![]);
        frame(&mut ui, &mut control, &ctx, vec![]);
        // Down the middle of the column beside the view until the pointer
        // is on a slider.
        let side = ui.side_shown.expect("the page beside the view");
        let x = side.center().x;
        let at = (side.top() as i32..side.bottom() as i32)
            .step_by(4)
            .map(|y| Pos2::new(x, y as f32))
            .find(|&p| {
                frame(&mut ui, &mut control, &ctx, vec![Event::PointerMoved(p)]);
                frame(&mut ui, &mut control, &ctx, vec![]);
                ui.hovered.is_some()
            })
            .expect("a slider under the pointer");
        let i = ui.hovered.unwrap();
        assert!(ui.about.is_none());
        // Dragging it: the same parameter lit, its help open.
        let button = |pos, pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Default::default() };
        frame(&mut ui, &mut control, &ctx, vec![button(at, true)]);
        for k in 1..=6 {
            frame(&mut ui, &mut control, &ctx, vec![Event::PointerMoved(at + Vec2::new(6.0 * k as f32, 0.0))]);
        }
        assert_eq!((ui.about, ui.hovered), (Some(i), Some(i)));
        frame(&mut ui, &mut control, &ctx, vec![button(at + Vec2::new(36.0, 0.0), false)]);
        assert_ne!(piano_params::get(&control.model(), &ui.registry.params()[i].path), Some(ui.registry.params()[i].default));
    }

    #[test]
    fn the_editor_drags_the_board_longer() {
        let ctx = egui::Context::default();
        let mut ui = PianoUi::new(None);
        ui.open_page("Model editor");
        let mut control = MockControl::new(PianoModel::default());
        frame(&mut ui, &mut control, &ctx, vec![]);
        frame(&mut ui, &mut control, &ctx, vec![]);
        let at = ui.model.handles_shown.iter().find(|h| h.0 == "Board length").expect("the board's handle").1;
        let a = |c: &MockControl| c.model().soundboard.unwrap().a;
        let before = a(&control);
        let button = |pos, pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Default::default() };
        frame(&mut ui, &mut control, &ctx, vec![Event::PointerMoved(at)]);
        frame(&mut ui, &mut control, &ctx, vec![button(at, true)]);
        // Away from the keyboard: up on the plan.
        for k in 1..=5 {
            frame(&mut ui, &mut control, &ctx, vec![Event::PointerMoved(at - Vec2::new(0.0, 6.0 * k as f32))]);
        }
        frame(&mut ui, &mut control, &ctx, vec![button(at - Vec2::new(0.0, 30.0), false)]);
        let after = a(&control);
        assert!(after > before + 0.05, "board length {before} -> {after}");
        // Nothing else moved with it.
        assert_eq!(control.model().soundboard.unwrap().b, PianoModel::default().soundboard.unwrap().b);
    }

    /// In a narrow window the editor's plan narrows with the view: every
    /// handle stays left of the column, where it can be dragged.
    #[test]
    fn a_narrow_editor_keeps_its_handles_in_reach() {
        let ctx = egui::Context::default();
        let mut ui = PianoUi::new(None);
        ui.open_page("Model editor");
        let mut control = MockControl::new(PianoModel::default());
        let size = Vec2::new(760.0, 760.0);
        frame_at(size, &mut ui, &mut control, &ctx, vec![]);
        frame_at(size, &mut ui, &mut control, &ctx, vec![]);
        let side = ui.side_shown.unwrap();
        assert!(!ui.model.handles_shown.is_empty());
        for h in &ui.model.handles_shown {
            assert!(h.1.x < side.left(), "{}: at {:?}, the column from {}", h.0, h.1, side.left());
        }
    }

    /// A slider dragged from its right end, a step at a time: the values
    /// it went through and the help shown while it moved.
    fn drag_left(ui: &mut PianoUi, control: &mut MockControl, ctx: &egui::Context, at: Pos2, path: &str) -> (Vec<f64>, Option<usize>) {
        let value = |c: &MockControl| piano_params::get(&c.model(), path).unwrap().as_f64();
        let button = |pos, pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Default::default() };
        frame(ui, control, ctx, vec![button(at, true)]);
        let mut seen = vec![value(control)];
        let mut about = None;
        for k in 1..=5 {
            frame(ui, control, ctx, vec![Event::PointerMoved(at - Vec2::new(8.0 * k as f32, 0.0))]);
            seen.push(value(control));
            about = ui.about;
        }
        frame(ui, control, ctx, vec![button(at - Vec2::new(40.0, 0.0), false)]);
        (seen, about)
    }

    /// On the Tuning page, E dragged on the wheel to a pure third above C
    /// makes the temperament a custom one, the other notes staying where
    /// they were; a double click brings E back to equal temperament.
    #[test]
    fn the_wheels_notes_drag_into_a_custom_temperament() {
        let ctx = egui::Context::default();
        let mut ui = PianoUi::new(None);
        ui.open_page("Tuning");
        let mut control = MockControl::new(PianoModel { temperament: piano_core::params::TemperamentLaw { kind: 1, key: 2, ..Default::default() }, ..Default::default() });
        let was = wheel::above_c(&control.model().temperament);
        let size = Vec2::new(1600.0, 1600.0);
        let at = |ui: &mut PianoUi, control: &mut MockControl, events| frame_at(size, ui, control, &ctx, events);
        at(&mut ui, &mut control, vec![]);
        at(&mut ui, &mut control, vec![]);
        let (c, r) = wheel::hub(ui.wheel_shown.expect("the wheel on the Tuning page"));
        let on = |cents: f64| c + r * wheel::dir(cents);
        let button = |pos, pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Default::default() };
        let third = 1200.0 * 1.25f64.log2();
        at(&mut ui, &mut control, vec![Event::PointerMoved(on(was[4]))]);
        at(&mut ui, &mut control, vec![button(on(was[4]), true)]);
        for k in 1..=6 {
            at(&mut ui, &mut control, vec![Event::PointerMoved(on(was[4] + (third - was[4]) * k as f64 / 6.0))]);
        }
        at(&mut ui, &mut control, vec![button(on(third), false)]);
        let t = control.model().temperament;
        // Still laid on D, as the page shows it.
        assert_eq!((t.kind, t.key), (8, 2));
        let now = wheel::above_c(&t);
        for pc in 0..12 {
            let (want, tol) = if pc == 4 { (third, 0.1) } else { (was[pc], 1e-9) };
            assert!((now[pc] - want).abs() < tol, "{pc}: {} vs {want}", now[pc]);
        }
        // Double-clicked: back to equal, the others still in place.
        for pressed in [true, false, true, false] {
            at(&mut ui, &mut control, vec![button(on(third), pressed)]);
        }
        // A second gesture: still on D, E (the custom table's third entry
        // from D) back to equal.
        let t = control.model().temperament;
        assert_eq!((t.kind, t.key, t.cents[2]), (8, 2, 0.0));
        assert!((wheel::above_c(&t)[7] - was[7]).abs() < 1e-9);
    }

    /// The note is the one pressed, not the one under the pointer when the
    /// drag is recognised (6 points further): a quick gesture, or one
    /// pressed at the edge of the handle's reach, still takes its note.
    #[test]
    fn a_quick_drag_still_takes_its_note() {
        let size = Vec2::new(1600.0, 1600.0);
        let button = |pos, pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Default::default() };
        // (from the handle, first step): on it, a 30-point jump; at the
        // edge of its reach (10 points out), 8 points along the rim.
        for (off, first) in [(0.0f32, 30.0f32), (10.0, 8.0)] {
            let ctx = egui::Context::default();
            let mut ui = PianoUi::new(None);
            ui.open_page("Tuning");
            let mut control = MockControl::new(PianoModel::default());
            let at = |ui: &mut PianoUi, control: &mut MockControl, events| frame_at(size, ui, control, &ctx, events);
            at(&mut ui, &mut control, vec![]);
            at(&mut ui, &mut control, vec![]);
            for _ in 0..3 { eprintln!("DBG {:?} {:?} {}", ui.wheel_shown, ui.figures_shown, ui.figures_height); at(&mut ui, &mut control, vec![]); }
        let (c, r) = wheel::hub(ui.wheel_shown.expect("the wheel on the Tuning page"));
            // G, pressed, then moved clockwise (sharper).
            let out = wheel::dir(700.0);
            let along = Vec2::new(-out.y, out.x);
            let press = c + (r + off) * out;
            at(&mut ui, &mut control, vec![Event::PointerMoved(press)]);
            at(&mut ui, &mut control, vec![button(press, true)]);
            for k in 1..=4 {
                at(&mut ui, &mut control, vec![Event::PointerMoved(press + along * (first + 4.0 * (k - 1) as f32))]);
            }
            at(&mut ui, &mut control, vec![button(press + along * (first + 12.0), false)]);
            let t = control.model().temperament;
            assert_eq!(t.kind, 8, "pressed {off} points out, first step {first}: no note taken");
            assert!(t.cents[7] > 5.0, "pressed {off} points out, first step {first}: G at {}", t.cents[7]);
            assert!(t.cents.iter().enumerate().all(|(i, &v)| i == 7 || v == 0.0), "{:?}", t.cents);
        }
    }

    /// The interface opens on the instrument playing, in 3D's realistic
    /// look, the Simple page's controls in the column beside it and the
    /// help under them, in the same column: a slider follows the pointer
    /// step by step, its help shown as it moves.
    #[test]
    fn it_opens_on_the_live_view_with_the_controls_beside() {
        let ctx = egui::Context::default();
        let mut ui = PianoUi::new(None);
        assert_eq!((ui.page, ui.model.mode, ui.model.realistic), (0, model::Mode::Live, true));
        assert_eq!(SECTIONS[0].title, "Simple");
        let mut control = MockControl::new(PianoModel::default());
        frame(&mut ui, &mut control, &ctx, vec![]);
        frame(&mut ui, &mut control, &ctx, vec![]);
        let (column, help) = (ui.side_shown.expect("the controls beside the view"), ui.help_shown.expect("the help panel"));
        assert!((column.width() - SIDE_WIDTH).abs() < 2.0 && column.right() <= 1100.0, "the column at the right: {column:?}");
        assert!(help.top() > column.top() + 100.0 && help.bottom() <= column.bottom() + 1.0, "{help:?} under the page in {column:?}");
        // Across the column, inside its margins.
        let inset = |a: f32, b: f32| (0.0..=12.0).contains(&(a - b));
        assert!(inset(help.left(), column.left()) && inset(column.right(), help.right()), "{help:?} across {column:?}");
        assert!(ui.about.is_none());
        // A control's slider, from its right end: the first thing met
        // there, above the help, that lights the control.
        let at = (column.top() as i32..help.top() as i32)
            .step_by(4)
            .find_map(|y| {
                (column.left() as i32..column.right() as i32).rev().step_by(4).map(|x| Pos2::new(x as f32, y as f32)).find(|&p| {
                    frame(&mut ui, &mut control, &ctx, vec![Event::PointerMoved(p)]);
                    ui.hovered.is_some_and(|i| ui.registry.params()[i].path.starts_with("macros."))
                })
            })
            .expect("a control in the column");
        let i = ui.hovered.unwrap();
        let path = ui.registry.params()[i].path.clone();
        let (seen, about) = drag_left(&mut ui, &mut control, &ctx, at, &path);
        for pair in seen.windows(2) {
            assert!(pair[1] <= pair[0] && pair[0] - pair[1] < 0.2, "{path}: {seen:?}");
        }
        assert!(seen[5] < seen[0] - 0.3, "{path}: {seen:?}");
        assert_eq!(about, Some(i));
        // The help grew to what it tells, from the foot of the column.
        let now = ui.help_shown.unwrap();
        assert_eq!((now.left(), now.right(), now.bottom()), (help.left(), help.right(), help.bottom()));
        assert!(now.height() > help.height(), "{now:?} after {help:?}");
    }

    /// Down to the smallest window, with the shipped presets in the bar and
    /// a message after them, the Help button stays in sight; the column
    /// beside the view stays in the window, leaving the view its room, and
    /// the help stays in the column.
    #[test]
    fn narrow_windows_keep_help_and_the_controls_in_reach() {
        let presets = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../presets");
        for width in [760.0, 1000.0, 1100.0] {
            let size = Vec2::new(width, 760.0);
            let ctx = egui::Context::default();
            let mut ui = PianoUi::new(Some(presets.clone()));
            ui.set_preset_name("baroque_415");
            ui.message = Some(Ok("Loaded baroque_415: a long message, as long as a preset's with its listening set-up and touch".into()));
            let mut control = MockControl::new(PianoModel::default());
            for _ in 0..3 {
                frame_at(size, &mut ui, &mut control, &ctx, vec![]);
            }
            let help = ui.help_button.unwrap();
            assert!(help.right() <= width && help.left() >= 0.0, "{width}: Help at {help:?}");
            let (side, panel) = (ui.side_shown.unwrap(), ui.help_shown.unwrap());
            // The bar wraps over a few lines at most.
            assert!(side.top() < 120.0, "{width}: the bar comes down to {}", side.top());
            assert!(side.right() <= width + 1.0 && side.width() >= SIDE_MIN_WIDTH - 1.0, "{width}: the column at {side:?}");
            // Left of the column, the page list (its 140-point search field)
            // and the view, which keeps about its least width (less the
            // panels' margins).
            assert!(side.left() >= 140.0 + VIEW_MIN_WIDTH - 20.0, "{width}: the column at {side:?} leaves the view too little");
            assert!(side.contains_rect(panel.shrink(1.0)) && panel.top() > side.top() + 60.0, "{width}: the help {panel:?} out of the column {side:?}");
        }
    }

    /// The Editor's geometry rows, in the column beside its plan, follow
    /// the column's width: their slider moves step by step as well, its
    /// help shown as it moves.
    #[test]
    fn a_slider_in_the_editor_shows_its_help_as_it_moves() {
        let ctx = egui::Context::default();
        let mut ui = PianoUi::new(None);
        ui.open_page("Model editor");
        let mut control = MockControl::new(PianoModel::default());
        frame(&mut ui, &mut control, &ctx, vec![]);
        frame(&mut ui, &mut control, &ctx, vec![]);
        // From the column's right: a row's slider before its name, above
        // the help.
        let (side, help) = (ui.side_shown.unwrap(), ui.help_shown.unwrap());
        let at = (side.top() as i32..help.top() as i32)
            .step_by(4)
            .find_map(|y| {
                (side.left() as i32..side.right() as i32).rev().step_by(4).map(|x| Pos2::new(x as f32, y as f32)).find(|&p| {
                    frame(&mut ui, &mut control, &ctx, vec![Event::PointerMoved(p)]);
                    ui.hovered.is_some()
                })
            })
            .expect("a slider in the editor");
        let i = ui.hovered.unwrap();
        let path = ui.registry.params()[i].path.clone();
        let (seen, about) = drag_left(&mut ui, &mut control, &ctx, at, &path);
        assert_eq!(about, Some(i));
        assert!(seen.windows(2).all(|p| p[1] <= p[0]) && seen[5] < seen[0], "{path}: {seen:?}");
    }

    /// Whatever it tells, the help stays at the foot of the column, across
    /// it, the page keeping its room above it; and closed, only its button brings it
    /// back.
    /// On a page with figures the rows keep the column: the figures are
    /// under the view, and the help only ever takes room once per page (a
    /// shorter help leaves the rows where they are), half the column at most.
    #[test]
    fn the_rows_keep_their_room_whatever_the_help_and_the_figures() {
        let ctx = egui::Context::default();
        let mut ui = PianoUi::new(None);
        ui.open_page("Tuning");
        let mut control = MockControl::new(PianoModel::default());
        frame(&mut ui, &mut control, &ctx, vec![]);
        frame(&mut ui, &mut control, &ctx, vec![]);
        let side = ui.side_shown.unwrap();
        let figures = ui.figures_shown.expect("the page's figures");
        assert!(figures.right() <= side.left(), "{figures:?} beside {side:?}");
        assert!(figures.top() >= side.top() + VIEW_MIN_HEIGHT - 1.0, "{figures:?} under the view");
        // In a low window the view keeps its height, the figures what is left.
        let low = Vec2::new(760.0, 480.0);
        frame_at(low, &mut ui, &mut control, &ctx, vec![]);
        frame_at(low, &mut ui, &mut control, &ctx, vec![]);
        let (side_low, figures_low) = (ui.side_shown.unwrap(), ui.figures_shown.unwrap());
        assert!(figures_low.top() >= side_low.top() + VIEW_MIN_HEIGHT.min(side_low.height()) - 1.0, "{figures_low:?} in {side_low:?}");
        frame(&mut ui, &mut control, &ctx, vec![]);
        frame(&mut ui, &mut control, &ctx, vec![]);
        // (The column keeps the width the low window left it.)
        let (side, figures) = (ui.side_shown.unwrap(), ui.figures_shown.unwrap());
        let mut top = ui.help_shown.unwrap().top();
        for i in 0..ui.registry.params().len() {
            ui.about = Some(i);
            frame(&mut ui, &mut control, &ctx, vec![]);
            frame(&mut ui, &mut control, &ctx, vec![]);
            let now = ui.help_shown.unwrap();
            assert!(now.top() <= top, "{}: the rows given room back, to jump again", ui.registry.params()[i].path);
            assert!(now.height() <= side.height() * HELP_SHARE + 1.0, "{now:?} in {side:?}");
            assert_eq!(ui.figures_shown, Some(figures));
            top = now.top();
        }
        // Another page starts from its own help again.
        ui.about = None;
        ui.open_page("Simple");
        frame(&mut ui, &mut control, &ctx, vec![]);
        frame(&mut ui, &mut control, &ctx, vec![]);
        assert!(ui.help_shown.unwrap().top() > top);
        assert_eq!(ui.figures_shown, None);
    }

    #[test]
    fn the_help_panel_stays_until_its_button_closes_it() {
        let ctx = egui::Context::default();
        let mut ui = PianoUi::new(None);
        ui.open_page("Simple");
        let mut control = MockControl::new(PianoModel::default());
        frame(&mut ui, &mut control, &ctx, vec![]);
        frame(&mut ui, &mut control, &ctx, vec![]);
        let help = ui.help_shown.expect("open, with nothing to tell yet");
        let side = ui.side_shown.unwrap();
        // Across the column, inside its margins.
        assert!(help.width() <= side.width() && help.width() > side.width() - 24.0, "{help:?} across {side:?}");
        for i in 0..ui.registry.params().len() {
            ui.about = Some(i);
            frame(&mut ui, &mut control, &ctx, vec![]);
            // Twice: a size grown would show on the next frame.
            frame(&mut ui, &mut control, &ctx, vec![]);
            let now = ui.help_shown.unwrap();
            let path = &ui.registry.params()[i].path;
            assert_eq!((now.left(), now.right(), now.bottom()), (help.left(), help.right(), help.bottom()), "{path}");
            assert!(now.top() >= side.top() + PAGE_MIN_HEIGHT, "{path}: {now:?} in {side:?}");
            assert_eq!(ui.side_shown, Some(side), "{path}");
        }
        // Its button, at the right of the top bar.
        let click = |ui: &mut PianoUi, control: &mut MockControl| {
            let at = ui.help_button.expect("the Help button").center();
            let button = |pressed| Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: Default::default() };
            frame(ui, control, &ctx, vec![Event::PointerMoved(at)]);
            frame(ui, control, &ctx, vec![button(true)]);
            frame(ui, control, &ctx, vec![button(false)]);
            frame(ui, control, &ctx, vec![]);
        };
        click(&mut ui, &mut control);
        assert_eq!(ui.help_shown, None);
        // Told about something else meanwhile, it stays closed.
        ui.show_help("macros.tone");
        frame(&mut ui, &mut control, &ctx, vec![]);
        assert_eq!(ui.help_shown, None);
        click(&mut ui, &mut control);
        assert!(ui.help_shown.is_some());
    }

    #[test]
    fn a_musicians_control_moves_and_returns_to_the_preset() {
        let ctx = egui::Context::default();
        let mut ui = PianoUi::new(None);
        ui.open_page("Simple");
        let mut control = MockControl::new(PianoModel::default());
        frame(&mut ui, &mut control, &ctx, vec![]);
        frame(&mut ui, &mut control, &ctx, vec![]);
        // Across the page, in the column beside the view, until the
        // pointer is on a control's slider.
        let side = ui.side_shown.expect("the page beside the view");
        let at = (side.top() as i32..side.bottom() as i32)
            .step_by(4)
            .flat_map(|y| (side.left() as i32..side.right() as i32).step_by(20).map(move |x| Pos2::new(x as f32, y as f32)))
            .find(|&p| {
                frame(&mut ui, &mut control, &ctx, vec![Event::PointerMoved(p)]);
                frame(&mut ui, &mut control, &ctx, vec![]);
                ui.hovered.is_some_and(|i| ui.registry.params()[i].path.starts_with("macros."))
            })
            .expect("a control under the pointer");
        let path = ui.registry.params()[ui.hovered.unwrap()].path.clone();
        let value = |c: &MockControl| piano_params::get(&c.model(), &path).unwrap().as_f64();
        assert_eq!(value(&control), 0.0);
        let button = |pos, pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Default::default() };
        frame(&mut ui, &mut control, &ctx, vec![button(at, true)]);
        for k in 1..=6 {
            frame(&mut ui, &mut control, &ctx, vec![Event::PointerMoved(at + Vec2::new(10.0 * k as f32, 0.0))]);
        }
        let end = at + Vec2::new(60.0, 0.0);
        frame(&mut ui, &mut control, &ctx, vec![button(end, false)]);
        let moved = value(&control);
        assert_ne!(moved, 0.0);
        assert_eq!(ui.about.map(|i| ui.registry.params()[i].path.clone()), Some(path.clone()));
        // A double click puts it back to the preset.
        frame(&mut ui, &mut control, &ctx, vec![]);
        for pressed in [true, false, true, false] {
            frame(&mut ui, &mut control, &ctx, vec![button(end, pressed)]);
        }
        frame(&mut ui, &mut control, &ctx, vec![]);
        assert_eq!(value(&control), 0.0, "moved to {moved}, double-clicked");
    }
}

#[cfg(test)]
mod status_bar_tests {
    use super::*;
    use crate::mock::MockControl;
    use egui::{Pos2, RawInput, Rect, Vec2};
    use piano_params::Status;

    /// The mock with every indicator of the status bar up.
    /// Every indicator up; with an error too if `.1`.
    struct Busy(MockControl, bool);

    impl PianoControl for Busy {
        fn model(&self) -> PianoModel {
            self.0.model()
        }
        fn begin_edit(&mut self, path: &str) {
            self.0.begin_edit(path)
        }
        fn set(&mut self, path: &str, value: piano_params::Value) {
            self.0.set(path, value)
        }
        fn end_edit(&mut self, path: &str) {
            self.0.end_edit(path)
        }
        fn load(&mut self, model: PianoModel) {
            self.0.load(model)
        }
        fn status(&self) -> Status {
            Status {
                last_build: Some(std::time::Duration::from_millis(1234)),
                voices: 188,
                load: 0.99,
                doubled_notes: 1234,
                clipped: 12,
                peak: 2.0,
                limiting_db: 12.3,
                compression_db: 15.4,
                short_term_lufs: Some(-13.2),
                integrated_lufs: Some(-14.1),
                error: self.1.then(|| "compressor.ratio: inf is not a finite number, and a long error goes on and on to the window's edge and beyond it".into()),
                ..Status::default()
            }
        }
    }

    /// The status bar's texts once `ui` has shown three frames at `size`.
    fn bar_texts(ui: &mut PianoUi, control: &mut dyn PianoControl, size: Vec2) -> Vec<(String, Rect)> {
        let ctx = egui::Context::default();
        let mut texts = Vec::new();
        for k in 0..3 {
            let input = RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)), time: Some(k as f64 / 60.0), ..Default::default() };
            let mut out = ctx.run_ui(input, |root| ui.show(root, control));
            out.textures_delta.clear();
            texts = out
                .shapes
                .iter()
                .filter_map(|c| match &c.shape {
                    egui::Shape::Text(t) => Some((t.galley.text().to_string(), t.visual_bounding_rect())),
                    _ => None,
                })
                .collect();
        }
        texts
    }

    /// The indicators coming (or going) never move the rest of the window:
    /// the status bar's first row stays where it was, so the 3D view above
    /// it, and a key held there under the pointer, do not move (review of
    /// #110, remark 42). At the narrowest editor and a wide one.
    #[test]
    fn the_indicators_never_move_the_view() {
        for size in [Vec2::new(760.0, 480.0), Vec2::new(1360.0, 760.0)] {
            let voices = |busy: bool| {
                let texts = if busy {
                    bar_texts(&mut PianoUi::new(None), &mut Busy(MockControl::new(PianoModel::default()), true), size)
                } else {
                    bar_texts(&mut PianoUi::new(None), &mut MockControl::new(PianoModel::default()), size)
                };
                let r = texts.iter().find(|(t, _)| t.ends_with(" voices")).map(|(_, r)| *r);
                (r.expect("the voices count drawn"), texts.iter().any(|(t, _)| t.contains("Limiter -")))
            };
            let (quiet, shown) = voices(false);
            assert!(!shown, "no indicator when quiet");
            let (busy, shown) = voices(true);
            assert!(shown, "the indicators drawn");
            assert_eq!(quiet.min.y, busy.min.y, "{size:?}");
        }
    }

    /// At the plugin editor's narrowest (760 points), every indicator up:
    /// all the status bar's texts lie inside the window and none overlaps
    /// another (review of #110, remark 21).
    #[test]
    fn the_status_bar_fits_the_narrowest_editor() {
        let ctx = egui::Context::default();
        let mut ui = PianoUi::new(None);
        let mut control = Busy(MockControl::new(PianoModel::default()), true);
        let size = Vec2::new(760.0, 480.0);
        let mut texts = Vec::new();
        for k in 0..3 {
            let input = RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)), time: Some(k as f64 / 60.0), ..Default::default() };
            let mut out = ctx.run_ui(input, |root| ui.show(root, &mut control));
            out.textures_delta.clear();
            texts = out
                .shapes
                .iter()
                .filter_map(|c| match &c.shape {
                    egui::Shape::Text(t) => Some((t.galley.text().to_string(), t.visual_bounding_rect())),
                    _ => None,
                })
                .collect();
        }
        let wanted = ["LUFS", "Compressor", "Limiter", "CLIP", "doubled MIDI notes", "Support on Ko-fi"];
        let bar: Vec<_> = texts.iter().filter(|(t, _)| wanted.iter().any(|w| t.contains(w))).collect();
        for w in wanted {
            assert!(bar.iter().any(|(t, _)| t.contains(w)), "{w} not drawn: {bar:?}");
        }
        for (t, r) in &bar {
            assert!(r.max.x <= size.x + 0.5 && r.min.x >= -0.5, "{t:?} at {r:?}");
        }
        for (i, (a, ra)) in bar.iter().enumerate() {
            for (b, rb) in &bar[i + 1..] {
                assert!(!ra.shrink(0.5).intersects(rb.shrink(0.5)), "{a:?} {ra:?} overlaps {b:?} {rb:?}");
            }
        }
    }
}
