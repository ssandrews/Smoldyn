//! The main window.

use crate::examples::Category;
use crate::runner::{Command, MAX_LOG_LINES, Runner, Status, View};
use crate::settings::Settings;
use crate::sim::{LogLine, ParamKind};
use crate::viewer::{Viewer, color};
use egui::{Color32, Key, KeyboardShortcut, Modifiers, RichText};
use elegance::{Accent, Badge, BadgeTone, Button, Card, Checkbox, Menu, MenuItem, Modal, ProgressBar, SegmentedControl, SegmentedSize, Theme, glyphs};
use std::path::{Path, PathBuf};

const OPEN: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::O);
const RESET: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::R);
const SAVE: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::S);
const SAVE_AS: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND.plus(Modifiers::SHIFT), Key::S);

/// The configuration file, as edited in the window.
struct ModelText {
    path: PathBuf,
    /// The text in the editor.
    text: String,
    /// The file's text as last read or saved, to tell whether there are unsaved edits.
    saved: String,
    /// The text the simulation was loaded from, so an error's line is
    /// highlighted only while the lines are where they were.
    loaded: String,
    /// Why the file couldn't be read.
    error: Option<String>,
}

impl ModelText {
    fn read(path: &Path) -> ModelText {
        let (text, error) = match std::fs::read_to_string(path) {
            Ok(text) => (text, None),
            Err(e) => (String::new(), Some(e.to_string())),
        };
        ModelText { path: path.to_owned(), saved: text.clone(), loaded: text.clone(), text, error }
    }

    /// Whether the editor has changes that aren't saved.
    fn modified(&self) -> bool { self.text != self.saved }

    fn name(&self) -> String { self.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default() }
}

/// What to do once the user has answered whether to save unsaved edits.
#[derive(Clone, Debug, PartialEq)]
pub enum Then {
    /// Open this file.
    Open(PathBuf),
    /// Open a copy of an example: the examples folder, and the model in it.
    OpenExample(PathBuf, PathBuf),
    /// Close the window.
    Close,
}

/// The answers to the unsaved-edits dialog.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SaveAnswer {
    Save,
    Discard,
    Cancel,
}

/// An action that is waiting for the user to save or discard unsaved edits.
struct UnsavedRequest {
    then: Then,
    /// Bound to the dialog; false once it is dismissed.
    open: bool,
}

/// The speed limits the Speed slider offers, in time steps per second. The
/// slider's last position, after these, is full speed.
pub const SPEEDS: [f64; 10] = [1.0, 2.0, 5.0, 10.0, 20.0, 50.0, 100.0, 200.0, 500.0, 1000.0];

/// The Speed slider's position for a speed limit.
fn speed_index(speed: Option<f64>) -> usize {
    match speed {
        None => SPEEDS.len(),
        Some(s) => (0..SPEEDS.len()).min_by(|&a, &b| (SPEEDS[a].ln() - s.ln()).abs().total_cmp(&(SPEEDS[b].ln() - s.ln()).abs())).unwrap_or(0),
    }
}

/// Most files listed by name in the replace-files dialog.
const LISTED_FILES: usize = 8;

/// A Run or Step that is waiting for permission to replace existing output files.
struct ReplaceRequest {
    command: Command,
    files: Vec<PathBuf>,
    /// Bound to the dialog; false once it is dismissed.
    open: bool,
}

/// The state of the Examples dialog.
#[derive(Default)]
struct ExamplesBrowser {
    open: bool,
    /// The selected category's index.
    category: usize,
    search: String,
}

/// The Smoldyn window: open a configuration file, run it, and watch its
/// progress and log.
pub struct SmoldynApp {
    runner: Runner,
    view: View,
    log: Vec<LogLine>,
    model: Option<ModelText>,
    /// Theme, log and plot choices, and recent files.
    settings: Settings,
    /// Where settings are saved; `None` keeps them for this session only.
    settings_path: Option<PathBuf>,
    /// The settings as last saved, to save only changes.
    saved_settings: Settings,
    /// Smoldyn's examples folder and its models, found when the Examples menu is first opened.
    examples: Option<Option<(PathBuf, Vec<Category>)>>,
    /// The Examples dialog's state.
    examples_browser: ExamplesBrowser,
    title: String,
    /// A line of the file to scroll to once, such as the line with an error.
    scroll_to_line: Option<usize>,
    /// The tab on the right of the window: [`VIEW_TAB`] or [`PLOT_TAB`].
    tab: usize,
    viewer: Viewer,
    /// The dialog that asks to replace existing output files, while it is open.
    replace: Option<ReplaceRequest>,
    /// The file whose output files the user has agreed to replace, so the
    /// window doesn't ask again after a Reset.
    replace_allowed: Option<PathBuf>,
    /// The dialog that asks to save unsaved edits, while it is open.
    unsaved: Option<UnsavedRequest>,
    /// Set once the window may close without asking about unsaved edits.
    closing: bool,
    /// The speed limit last sent to the simulation thread.
    sent_speed: Option<Option<f64>>,
}

/// The tab that shows the simulation.
pub const VIEW_TAB: usize = 0;
/// The tab that plots molecule counts over time.
pub const PLOT_TAB: usize = 1;

impl SmoldynApp {
    /// Creates the window's state, loading `file` if given. Settings start
    /// at their defaults and aren't saved.
    pub fn new(ctx: &egui::Context, file: Option<PathBuf>) -> SmoldynApp { SmoldynApp::build(ctx, file, None) }

    /// As [`SmoldynApp::new`], with settings read from and saved to `settings_path`.
    pub fn with_settings_file(ctx: &egui::Context, file: Option<PathBuf>, settings_path: PathBuf) -> SmoldynApp {
        SmoldynApp::build(ctx, file, Some(settings_path))
    }

    fn build(ctx: &egui::Context, file: Option<PathBuf>, settings_path: Option<PathBuf>) -> SmoldynApp {
        let repaint_ctx = ctx.clone();
        let settings = settings_path.as_deref().map(Settings::load).unwrap_or_default();
        let mut app = SmoldynApp {
            runner: Runner::start(move || repaint_ctx.request_repaint()),
            view: View::default(),
            log: Vec::new(),
            model: None,
            saved_settings: settings.clone(),
            settings,
            settings_path,
            examples: None,
            examples_browser: ExamplesBrowser::default(),
            title: String::new(),
            scroll_to_line: None,
            tab: VIEW_TAB,
            viewer: Viewer::default(),
            replace: None,
            replace_allowed: None,
            unsaved: None,
            closing: false,
            sent_speed: None,
        };
        if let Some(file) = file {
            app.open(file);
        }
        app
    }

    /// Loads a configuration file. If the editor has unsaved edits, a
    /// dialog asks whether to save them first.
    pub fn open(&mut self, path: PathBuf) {
        if !self.ask_to_save(Then::Open(path.clone())) {
            self.open_now(path);
        }
    }

    fn open_now(&mut self, path: PathBuf) {
        self.replace = None;
        self.replace_allowed = None;
        if path.is_file() {
            self.settings.add_recent(&path);
        }
        self.model = Some(ModelText::read(&path));
        self.log.clear();
        self.runner.send(Command::Load(path));
    }

    /// Sends a command to the simulation, as the toolbar buttons do. A Run or
    /// Step that would replace existing output files opens a dialog instead,
    /// and is sent only if the user agrees.
    pub fn command(&mut self, command: Command) {
        if matches!(command, Command::Run | Command::Step) {
            let files = self.files_to_replace();
            if !files.is_empty() {
                self.replace = Some(ReplaceRequest { command, files, open: true });
                return;
            }
        }
        if matches!(command, Command::Reset) {
            // Reset reads the file, so it runs the edits only once they're saved
            if self.model.as_ref().is_some_and(ModelText::modified) && !self.save() {
                return;
            }
            if let Some(model) = &mut self.model {
                if let Ok(text) = std::fs::read_to_string(&model.path) {
                    // show changes made in another program
                    if text != model.saved {
                        model.text = text.clone();
                        model.saved = text;
                    }
                }
                model.loaded = model.text.clone();
            }
            self.log.clear();
        }
        self.runner.send(command);
    }

    /// The existing files that running now would replace, unless the user has
    /// already agreed to replace this model's files. Files are only replaced
    /// at the first time step.
    fn files_to_replace(&self) -> Vec<PathBuf> {
        if self.view.status != Status::Ready || self.view.steps > 0 || self.replace_allowed.is_some() && self.replace_allowed == self.view.path {
            return Vec::new();
        }
        self.view.output_files.iter().filter(|f| !f.append && f.path.is_file()).map(|f| f.path.clone()).collect()
    }

    /// The existing output files the open dialog asks to replace, if it is open.
    pub fn replace_dialog(&self) -> Option<&[PathBuf]> { self.replace.as_ref().map(|r| r.files.as_slice()) }

    /// Answers the replace-files dialog, as its buttons do: replaces the files
    /// and runs, or cancels.
    pub fn answer_replace(&mut self, replace: bool) {
        let Some(request) = self.replace.take() else { return };
        if replace {
            self.replace_allowed = self.view.path.clone();
            self.runner.send(request.command);
        }
    }

    /// The settings in use.
    pub fn settings(&self) -> &Settings { &self.settings }

    /// Opens a copy of an example model, made in the examples copy folder so
    /// its output files don't go into Smoldyn's examples. `root` is the
    /// examples folder that holds `model`.
    pub fn open_example(&mut self, root: &Path, model: &Path) {
        if self.ask_to_save(Then::OpenExample(root.to_owned(), model.to_owned())) {
            return;
        }
        let Some(copies) = self.settings.examples_copy_folder() else {
            self.note(7, "There is no folder to copy the example to.".into());
            return;
        };
        match crate::examples::copy_example(root, model, &copies) {
            Ok(copy) => {
                self.open_now(copy.clone());
                let folder = copy.parent().unwrap_or(&copies).display();
                self.note(2, format!("Opened a copy of the example, in {folder}"));
            }
            Err(e) => self.note(7, format!("Could not copy the example to {}: {e}", copies.display())),
        }
    }

    /// Saves the plot's molecule counts as comma-separated values.
    pub fn export_counts(&self, path: &Path) -> std::io::Result<()> { std::fs::write(path, self.runner.history().to_csv()) }

    /// Adds a line of the window's own to the log.
    fn note(&mut self, importance: i32, text: String) { self.log.push(LogLine { importance, text }); }

    /// The latest simulation state shown in the window.
    pub fn view(&self) -> &View { &self.view }

    /// The log lines shown in the window, including hidden details.
    pub fn log(&self) -> &[LogLine] { &self.log }

    /// Takes new state from the simulation thread. `show` does this each frame.
    pub fn refresh(&mut self) {
        let view = self.runner.view();
        if view.status != self.view.status {
            self.scroll_to_line = self.error_line_in(&view.status);
            if self.scroll_to_line.is_some() {
                self.settings.show_model = true; // show the line in error
            }
            if (&self.view.status, &view.status) == (&Status::Loading, &Status::Ready) {
                self.tab = VIEW_TAB;
            }
        }
        self.view = view;
        self.log.extend(self.runner.take_log());
        let excess = self.log.len().saturating_sub(MAX_LOG_LINES);
        self.log.drain(..excess);
    }

    /// The selected tab: [`VIEW_TAB`] or [`PLOT_TAB`].
    pub fn tab(&self) -> usize { self.tab }

    /// The molecule counts recorded for the plot.
    pub fn history(&self) -> crate::history::History { self.runner.history().clone() }

    /// The simulation view, with its camera.
    pub fn viewer(&self) -> &Viewer { &self.viewer }

    /// The editor's text.
    pub fn model_text(&self) -> Option<&str> { self.model.as_ref().map(|m| m.text.as_str()) }

    /// Replaces the editor's text, as typing does.
    pub fn set_model_text(&mut self, text: &str) {
        if let Some(model) = &mut self.model {
            model.text = text.to_owned();
        }
    }

    /// Whether the editor has edits that aren't saved.
    pub fn is_modified(&self) -> bool { self.model.as_ref().is_some_and(ModelText::modified) }

    /// Saves the editor's text to the file. Returns whether it was saved.
    pub fn save(&mut self) -> bool {
        let Some(model) = &mut self.model else { return false };
        if model.error.is_some() {
            return false; // nothing was read, so saving would empty the file
        }
        match std::fs::write(&model.path, &model.text) {
            Ok(()) => {
                model.saved = model.text.clone();
                let name = model.name();
                let note = if self.view.path.is_some() { format!("Saved {name}. Reset runs the changes.") } else { format!("Saved {name}.") };
                self.note(2, note);
                true
            }
            Err(e) => {
                let path = model.path.display().to_string();
                self.note(7, format!("Could not save {path}: {e}"));
                false
            }
        }
    }

    /// Saves the editor's text to another file and opens that file.
    pub fn save_as(&mut self, path: PathBuf) -> bool {
        let Some(model) = &self.model else { return false };
        match std::fs::write(&path, &model.text) {
            Ok(()) => {
                self.open_now(path.clone());
                self.note(2, format!("Saved {} and opened it.", path.display()));
                true
            }
            Err(e) => {
                self.note(7, format!("Could not save {}: {e}", path.display()));
                false
            }
        }
    }

    /// If the editor has unsaved edits, opens the dialog that asks whether to
    /// save them before `then`, and returns true.
    fn ask_to_save(&mut self, then: Then) -> bool {
        if !self.is_modified() {
            return false;
        }
        self.unsaved = Some(UnsavedRequest { then, open: true });
        true
    }

    /// What the open unsaved-edits dialog will do once answered, if it is open.
    pub fn unsaved_dialog(&self) -> Option<&Then> { self.unsaved.as_ref().map(|r| &r.then) }

    /// Answers the unsaved-edits dialog, as its buttons do.
    pub fn answer_unsaved(&mut self, ctx: &egui::Context, answer: SaveAnswer) {
        let Some(request) = self.unsaved.take() else { return };
        match answer {
            SaveAnswer::Cancel => return,
            SaveAnswer::Save if !self.save() => return,
            _ => {}
        }
        if let Some(model) = &mut self.model {
            model.text = model.saved.clone(); // discarded, so later questions aren't asked
        }
        match request.then {
            Then::Open(path) => self.open_now(path),
            Then::OpenExample(root, model) => self.open_example(&root, &model),
            Then::Close => {
                self.closing = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
    }

    /// The line of the shown file, counting from 1, that a failure is in.
    fn error_line_in(&self, status: &Status) -> Option<usize> {
        let (Status::Failed(message), Some(model)) = (status, &self.model) else { return None };
        let line = error_line(message)?;
        // the error may be in another file that this one reads
        match message.lines().find_map(|l| l.trim().strip_prefix("file: ")) {
            Some(file) if Path::new(file.trim()) != model.path => None,
            _ => Some(line),
        }
    }

    /// Draws the window.
    pub fn show(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let theme = if self.settings.dark { Theme::slate() } else { Theme::frost() };
        theme.clone().install(&ctx);
        self.refresh();
        if self.sent_speed != Some(self.settings.speed) {
            self.sent_speed = Some(self.settings.speed);
            self.runner.send(Command::SetSpeed(self.settings.speed));
        }
        self.handle_input(&ctx);
        self.update_title(&ctx);

        let pal = &theme.palette;
        egui::Panel::top("toolbar")
            .frame(egui::Frame::NONE.fill(pal.card).inner_margin(egui::Margin::symmetric(10, 6)))
            .show(ui, |ui| self.toolbar(ui, &theme));
        egui::Panel::bottom("log")
            .resizable(true)
            .default_size(220.0)
            .min_size(80.0)
            .frame(egui::Frame::NONE.fill(pal.bg).inner_margin(egui::Margin::same(8)))
            .show(ui, |ui| self.log_panel(ui, &theme));
        egui::Panel::left("info")
            .resizable(true)
            .default_size(290.0)
            .min_size(220.0)
            .frame(egui::Frame::NONE.fill(pal.bg).inner_margin(egui::Margin::same(8)))
            .show(ui, |ui| self.info_panel(ui, &theme));
        if self.model.is_some() && self.settings.show_model {
            egui::Panel::left("model")
                .resizable(true)
                .default_size(400.0)
                .min_size(200.0)
                .frame(egui::Frame::NONE.fill(pal.bg).inner_margin(egui::Margin { left: 0, right: 8, top: 8, bottom: 8 }))
                .show(ui, |ui| self.model_panel(ui, &theme));
        }
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(pal.bg).inner_margin(egui::Margin { left: 0, right: 8, top: 8, bottom: 8 }))
            .show(ui, |ui| {
                if self.model.is_none() {
                    ui.centered_and_justified(|ui| {
                        ui.label(RichText::new("Open a Smoldyn configuration file with Open (⌘O), or drop one on this window.").color(pal.text_muted).size(15.0));
                    });
                    return;
                }
                // segments, unlike a tab bar, name each choice for screen readers
                ui.add(SegmentedControl::new(&mut self.tab, ["View", "Plot"]).size(SegmentedSize::Small));
                ui.add_space(6.0);
                match self.tab {
                    PLOT_TAB => self.plot_panel(ui, &theme),
                    _ => self.view_panel(ui, &theme),
                }
            });
        self.unsaved_dialog_window(&ctx, &theme);
        self.replace_files_dialog(&ctx, &theme);
        self.examples_dialog(&ctx, &theme);
        self.save_settings();
    }

    fn save_settings(&mut self) {
        if self.settings == self.saved_settings {
            return;
        }
        self.saved_settings = self.settings.clone();
        if let Some(path) = &self.settings_path
            && let Err(e) = self.settings.save(path)
        {
            self.note(6, format!("Could not save settings to {}: {e}", path.display()));
        }
    }

    /// Asks whether to replace existing output files before running.
    fn replace_files_dialog(&mut self, ctx: &egui::Context, theme: &Theme) {
        let Some(request) = self.replace.as_mut() else { return };
        let pal = &theme.palette;
        let folder = self.view.path.as_deref().and_then(Path::parent).map(Path::to_path_buf);
        let model = self.view.path.as_deref().and_then(Path::file_name).map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let count = request.files.len();
        let heading = if count == 1 { "Replace an existing output file?".to_string() } else { format!("Replace {count} existing output files?") };
        let files = request.files.clone();
        let mut answer = None;
        Modal::new("replace-files", &mut request.open)
            .heading(heading)
            .header_icon("!")
            .header_accent(Accent::Amber)
            .max_width(480.0)
            .footer(|ui| {
                if ui.add(Button::new("Replace").accent(Accent::Red)).clicked() {
                    answer = Some(true);
                }
                if ui.add(Button::new("Cancel").outline()).clicked() {
                    answer = Some(false);
                }
            })
            .show(ctx, |ui| {
                let these = if count == 1 { "this file, which already exists" } else { "these files, which already exist" };
                ui.label(RichText::new(format!("Running {model} will replace {these}:")).color(pal.text));
                ui.add_space(6.0);
                for file in files.iter().take(LISTED_FILES) {
                    // name files by their place in the model's folder, where most are
                    let shown = folder.as_deref().and_then(|d| file.strip_prefix(d).ok()).unwrap_or(file);
                    ui.label(RichText::new(shown.display().to_string()).font(code_font()).color(pal.text))
                        .on_hover_text(file.display().to_string());
                }
                if count > LISTED_FILES {
                    ui.label(RichText::new(format!("and {} more", count - LISTED_FILES)).color(pal.text_muted));
                }
                ui.add_space(6.0);
                ui.label(RichText::new("You won't be asked again for this model until you open a file.").color(pal.text_muted).small());
            });
        match answer {
            Some(replace) => self.answer_replace(replace),
            None if !request.open => self.replace = None, // closed with Esc, ×, or the backdrop
            None => {}
        }
    }

    fn view_panel(&mut self, ui: &mut egui::Ui, theme: &Theme) {
        let Some(scene) = self.view.scene.clone() else {
            let message = match &self.view.status {
                Status::Loading => "Loading…".to_string(),
                Status::Failed(_) => "The file could not be loaded. The model shows the line in error, and the log has details.".to_string(),
                _ => String::new(),
            };
            ui.centered_and_justified(|ui| ui.label(RichText::new(message).color(theme.palette.text_muted)));
            return;
        };
        let molecules = self.view.molecules.clone();
        egui::Frame::NONE.corner_radius(8.0).show(ui, |ui| {
            self.viewer.show(ui, &scene, &molecules, self.view.time);
        });
    }

    /// Plots the number of molecules of each species over time.
    fn plot_panel(&mut self, ui: &mut egui::Ui, theme: &Theme) {
        let pal = &theme.palette;
        // copy the lines out, so the simulation thread isn't kept waiting while drawing
        let (load, stride, mut lines) = {
            let history = self.runner.history();
            let lines: Vec<(String, Vec<[f64; 2]>)> = history
                .species
                .iter()
                .zip(&history.counts)
                .map(|(name, counts)| (name.clone(), history.times.iter().zip(counts).map(|(&t, &n)| [t, n]).collect()))
                .collect();
            (history.load, history.stride(), lines)
        };
        if lines.is_empty() || lines[0].1.is_empty() {
            let message = match &self.view.status {
                Status::Loading => "Loading…",
                Status::Failed(_) => "The file could not be loaded. The model shows the line in error, and the log has details.",
                _ => "This model has no species to plot.",
            };
            ui.centered_and_justified(|ui| ui.label(RichText::new(message).color(pal.text_muted)));
            return;
        }
        // end the lines at the latest state, which is newer than the last sample while running
        if lines.len() == self.view.species.len() && lines[0].1.last().is_some_and(|p| p[0] < self.view.time) {
            for ((_, points), (_, count)) in lines.iter_mut().zip(&self.view.species) {
                points.push([self.view.time, *count as f64]);
            }
        }

        ui.horizontal(|ui| {
            ui.add(Checkbox::new(&mut self.settings.log_counts, "Log scale"));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.add(Button::icon_text(glyphs::DOWNLOAD, "Export CSV").outline()).on_hover_text("Save the counts as comma-separated values").clicked() {
                    self.pick_export_file();
                }
                ui.add_space(8.0);
                let every = if stride == 1 { "every time step".to_string() } else { format!("every {stride} time steps") };
                ui.label(RichText::new(format!("Counts recorded {every}")).color(pal.text_faint).small());
            });
        });
        ui.add_space(4.0);

        let log = self.settings.log_counts;
        let colors = series_colors(&self.view, ui.visuals().extreme_bg_color, pal);
        let mut plot = egui_plot::Plot::new(("counts", load)) // a new plot, fitted afresh, for each load
            .include_y(0.0)
            .grid_color(pal.text_faint.gamma_multiply(0.45))
            .legend(egui_plot::Legend::default().position(egui_plot::Corner::RightTop))
            .x_axis_label("Time")
            .y_axis_label(if log { "Molecules (log scale)" } else { "Molecules" })
            .label_formatter(move |hover| match hover {
                egui_plot::HoverPosition::NearDataPoint { plot_name, position, .. } => {
                    let count = if log { 10f64.powf(position.y).round() } else { position.y };
                    Some(format!("{plot_name}\ntime {}\n{} molecules", number(position.x), number(count)))
                }
                _ => None,
            });
        if log {
            plot = plot
                .y_grid_spacer(egui_plot::uniform_grid_spacer(|input| {
                    let step = input.base_step_size.max(1.0).ceil();
                    [step, step * 5.0, step * 25.0]
                }))
                .y_axis_formatter(|mark, _| if (mark.value - mark.value.round()).abs() < 1e-9 { number(10f64.powf(mark.value).round()) } else { String::new() });
        }
        plot.show(ui, |plot_ui| {
            for (i, (name, points)) in lines.into_iter().enumerate() {
                let color = colors.get(i).copied().unwrap_or(pal.text);
                // a log axis can't show 0, so the line breaks there; the pieces share a name, so one legend entry
                let pieces: Vec<Vec<[f64; 2]>> = if log {
                    points.split(|p| p[1] <= 0.0).filter(|piece| !piece.is_empty()).map(|piece| piece.iter().map(|&[t, n]| [t, n.log10()]).collect()).collect()
                } else {
                    vec![points]
                };
                for piece in pieces {
                    plot_ui.line(egui_plot::Line::new(name.clone(), piece).color(color).width(1.5).allow_band(false));
                }
            }
        });
    }

    fn handle_input(&mut self, ctx: &egui::Context) {
        if ctx.input(|i| i.viewport().close_requested()) && !self.closing && self.is_modified() {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.ask_to_save(Then::Close);
        }
        if self.replace.is_some() || self.unsaved.is_some() || self.examples_browser.open {
            return; // the dialog has the keyboard
        }
        if ctx.input_mut(|i| i.consume_shortcut(&OPEN)) {
            self.pick_file();
        }
        // the longer shortcut first, as ⌘S also matches ⇧⌘S
        if ctx.input_mut(|i| i.consume_shortcut(&SAVE_AS)) && self.model.is_some() {
            self.pick_save_as_file();
        }
        if ctx.input_mut(|i| i.consume_shortcut(&SAVE)) && self.model.is_some() {
            self.save();
        }
        if ctx.input_mut(|i| i.consume_shortcut(&RESET)) && self.view.path.is_some() {
            self.command(Command::Reset);
        }
        if !ctx.egui_wants_keyboard_input() {
            if ctx.input(|i| i.key_pressed(Key::Space)) {
                self.run_or_pause();
            }
            if ctx.input(|i| i.key_pressed(Key::ArrowRight)) && self.view.status.can_step() {
                self.command(Command::Step);
            }
        }
        let dropped = ctx.input(|i| i.raw.dropped_files.first().map(|f| f.path().to_path_buf()));
        if let Some(path) = dropped {
            self.open(path);
        }
    }

    fn update_title(&mut self, ctx: &egui::Context) {
        let title = match self.view.path.as_deref().and_then(Path::file_name) {
            Some(name) => format!("Smoldyn — {}", name.to_string_lossy()),
            None => "Smoldyn".to_string(),
        };
        if title != self.title {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title.clone()));
            self.title = title;
        }
    }

    fn pick_file(&mut self) {
        let mut dialog = rfd::FileDialog::new()
            .set_title("Open a Smoldyn configuration file")
            .add_filter("Smoldyn configuration", &["txt"])
            .add_filter("All files", &["*"]);
        if let Some(dir) = self.view.path.as_deref().and_then(Path::parent) {
            dialog = dialog.set_directory(dir);
        }
        if let Some(path) = dialog.pick_file() {
            self.open(path);
        }
    }

    fn pick_save_as_file(&mut self) {
        let Some(model) = &self.model else { return };
        let mut dialog = rfd::FileDialog::new().set_title("Save the configuration file as").set_file_name(model.name()).add_filter("Smoldyn configuration", &["txt"]);
        if let Some(dir) = model.path.parent() {
            dialog = dialog.set_directory(dir);
        }
        if let Some(path) = dialog.save_file() {
            self.save_as(path);
        }
    }

    /// Asks whether to save unsaved edits before opening another file or closing.
    fn unsaved_dialog_window(&mut self, ctx: &egui::Context, theme: &Theme) {
        let Some(request) = self.unsaved.as_mut() else { return };
        let name = self.model.as_ref().map(ModelText::name).unwrap_or_default();
        let action = match request.then {
            Then::Close => "closing the window",
            _ => "opening another file",
        };
        let mut answer = None;
        Modal::new("unsaved-edits", &mut request.open)
            .heading(format!("Save the changes to {name}?"))
            .header_icon("!")
            .header_accent(Accent::Amber)
            .max_width(440.0)
            .footer(|ui| {
                if ui.add(Button::new("Save").accent(Accent::Blue)).clicked() {
                    answer = Some(SaveAnswer::Save);
                }
                if ui.add(Button::new("Don't Save").outline()).clicked() {
                    answer = Some(SaveAnswer::Discard);
                }
                if ui.add(Button::new("Cancel").outline()).clicked() {
                    answer = Some(SaveAnswer::Cancel);
                }
            })
            .show(ctx, |ui| {
                ui.label(RichText::new(format!("The model has edits that aren't saved. They will be lost if you don't save them before {action}.")).color(theme.palette.text));
            });
        match answer {
            Some(answer) => self.answer_unsaved(ctx, answer),
            None if !request.open => self.unsaved = None, // closed with Esc, ×, or the backdrop
            None => {}
        }
    }

    fn pick_export_file(&mut self) {
        let stem = self.view.path.as_deref().and_then(Path::file_stem).map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "smoldyn".into());
        let mut dialog = rfd::FileDialog::new().set_title("Export molecule counts").set_file_name(format!("{stem}_counts.csv")).add_filter("Comma-separated values", &["csv"]);
        if let Some(dir) = self.view.path.as_deref().and_then(Path::parent) {
            dialog = dialog.set_directory(dir);
        }
        if let Some(path) = dialog.save_file() {
            match self.export_counts(&path) {
                Ok(()) => self.note(2, format!("Saved the molecule counts in {}", path.display())),
                Err(e) => self.note(7, format!("Could not save {}: {e}", path.display())),
            }
        }
    }

    fn recent_menu(&mut self, ui: &mut egui::Ui) {
        let mut chosen = None;
        let mut clear = false;
        let trigger = ui.add(Button::icon_text(glyphs::FILE_TEXT, "Recent").outline()).on_hover_text("Open a recent file");
        Menu::new("recent").min_width(220.0).show_below(&trigger, |ui| {
            if self.settings.recent.is_empty() {
                ui.add(MenuItem::new("No recent files").enabled(false));
            }
            for path in &self.settings.recent {
                let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                let item = ui.add(MenuItem::new(name).enabled(path.is_file()));
                if item.on_hover_text(path.display().to_string()).clicked() {
                    chosen = Some(path.clone());
                }
            }
            if !self.settings.recent.is_empty() {
                ui.separator();
                clear = ui.add(MenuItem::new("Clear the list")).clicked();
            }
        });
        if clear {
            self.settings.recent.clear();
        }
        if let Some(path) = chosen {
            self.open(path);
        }
    }

    /// The Examples dialog: a search box, the categories, and the chosen
    /// category's models (or every model that matches the search).
    fn examples_dialog(&mut self, ctx: &egui::Context, theme: &Theme) {
        if !self.examples_browser.open {
            return;
        }
        let pal = &theme.palette;
        let examples = self.examples.get_or_insert_with(|| crate::examples::examples_folder().map(|root| {
            let categories = crate::examples::scan(&root);
            (root, categories)
        }));
        let browser = &mut self.examples_browser;
        let mut chosen = None;
        Modal::new("examples", &mut browser.open)
            .heading("Examples")
            .subtitle("Opens a copy of the example's folder, so its output files stay out of Smoldyn's examples.")
            .max_width(760.0)
            .show(ctx, |ui| {
                let Some((root, categories)) = examples else {
                    ui.label(RichText::new("Smoldyn's examples folder was not found. Set SMOLDYN_EXAMPLES to its location.").color(pal.text_muted));
                    return;
                };
                ui.add(egui::TextEdit::singleline(&mut browser.search).hint_text("Search all examples").desired_width(f32::INFINITY));
                ui.add_space(6.0);
                let search = browser.search.trim().to_lowercase();
                ui.horizontal_top(|ui| {
                    ui.vertical(|ui| {
                        ui.set_width(160.0);
                        egui::ScrollArea::vertical().id_salt("categories").max_height(400.0).auto_shrink([false, false]).show(ui, |ui| {
                            for (k, category) in categories.iter().enumerate() {
                                if ui.selectable_label(search.is_empty() && browser.category == k, &category.name).clicked() {
                                    browser.category = k;
                                    browser.search.clear();
                                }
                            }
                        });
                    });
                    ui.separator();
                    egui::ScrollArea::vertical().id_salt("models").max_height(400.0).auto_shrink([false, false]).show(ui, |ui| ui.vertical(|ui| {
                        let shown: Vec<&crate::examples::Category> = if search.is_empty() { categories.get(browser.category).into_iter().collect() } else { categories.iter().collect() };
                        let matches = |model: &Path| search.is_empty() || model.strip_prefix(&*root).unwrap_or(model).to_string_lossy().to_lowercase().contains(&search);
                        let mut any = false;
                        for category in shown {
                            let groups = std::iter::once((String::new(), &category.models)).chain(category.folders.iter().map(|(f, m)| (f.clone(), m)));
                            for (folder, models) in groups {
                                let models: Vec<&PathBuf> = models.iter().filter(|m| matches(m)).collect();
                                if models.is_empty() {
                                    continue;
                                }
                                any = true;
                                let heading = match (search.is_empty(), folder.is_empty()) {
                                    (true, _) => folder,
                                    (false, true) => category.name.clone(),
                                    (false, false) => format!("{} / {folder}", category.name),
                                };
                                if !heading.is_empty() {
                                    ui.add_space(4.0);
                                    ui.label(RichText::new(heading).color(pal.text_faint).small());
                                }
                                for model in models {
                                    let name = model.file_name().unwrap_or_default().to_string_lossy();
                                    if ui.selectable_label(false, name).on_hover_text(model.display().to_string()).clicked() {
                                        chosen = Some((root.clone(), model.clone()));
                                    }
                                }
                            }
                        }
                        if !any {
                            ui.label(RichText::new("No examples match.").color(pal.text_muted));
                        }
                    }));
                });
            });
        if let Some((root, model)) = chosen {
            self.examples_browser.open = false;
            self.open_example(&root, &model);
        }
    }

    fn run_or_pause(&mut self) {
        match self.view.status {
            Status::Running => self.command(Command::Pause),
            ref s if s.can_step() => self.command(Command::Run),
            _ => {}
        }
    }

    fn toolbar(&mut self, ui: &mut egui::Ui, theme: &Theme) {
        ui.horizontal(|ui| {
            ui.label(RichText::new("Smoldyn").strong().size(17.0).color(theme.palette.text));
            ui.add_space(12.0);
            if ui.add(Button::icon_text(glyphs::FOLDER_OPEN, "Open").outline()).on_hover_text("Open a configuration file (⌘O)").clicked() {
                self.pick_file();
            }
            self.recent_menu(ui);
            let examples = ui.add(Button::icon_text(glyphs::FOLDER, "Examples").outline());
            if examples.on_hover_text("Open a copy of one of Smoldyn's examples").clicked() {
                self.examples_browser.open = true;
            }
            ui.add_space(8.0);

            let status = self.view.status.clone();
            let running = status == Status::Running;
            let (glyph, label, accent) = if running { (glyphs::PAUSE, "Pause", Accent::Amber) } else { (glyphs::PLAY, "Run", Accent::Green) };
            let mut run = Button::icon_text(glyph, label).accent(accent).min_width(84.0);
            if !status.can_step() {
                run = run.outline().enabled(false); // a filled accent looks clickable even when disabled
            }
            let run = ui.add(run);
            if run.on_hover_text("Run or pause the simulation (Space)").clicked() {
                self.run_or_pause();
            }
            let step = ui.add(Button::icon_text(glyphs::CHEVRON_RIGHT, "Step").outline().enabled(status.can_step()));
            if step.on_hover_text("Run one time step (→)").clicked() {
                self.command(Command::Step);
            }
            let reset = ui.add(Button::icon_text(glyphs::REFRESH, "Reset").outline().enabled(self.view.path.is_some()));
            if reset.on_hover_text("Reload the file and start over (⌘R)").clicked() {
                self.command(Command::Reset);
            }
            ui.add_space(12.0);
            let mut index = speed_index(self.settings.speed);
            let hint = "Run at full speed, or slowly enough to watch: at most this many time steps per second";
            ui.label(RichText::new("Speed").color(theme.palette.text_muted)).on_hover_text(hint);
            ui.add(elegance::Slider::new(&mut index, 0..=SPEEDS.len()).step(1.0).show_value(false).desired_width(110.0)).on_hover_text(hint);
            self.settings.speed = SPEEDS.get(index).copied();
            let value = self.settings.speed.map_or("Full".to_string(), |s| format!("{s} steps/s"));
            ui.add_sized([86.0, ui.available_height()], egui::Label::new(RichText::new(value).color(theme.palette.text)).halign(egui::Align::LEFT));

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let theme_label = if self.settings.dark { "Light theme" } else { "Dark theme" };
                if ui.add(Button::new(theme_label).outline()).clicked() {
                    self.settings.dark = !self.settings.dark;
                }
                let (model_label, model_hint) = if self.settings.show_model { ("Hide model", "Hide the model editor, to give the view more room") } else { ("Show model", "Show the model editor") };
                if ui.add(Button::new(model_label).outline().enabled(self.model.is_some())).on_hover_text(model_hint).clicked() {
                    self.settings.show_model = !self.settings.show_model;
                }
                ui.add_space(8.0);
                let (text, tone) = status_badge(&status);
                ui.add(Badge::new(text, tone));
            });
        });
    }

    fn info_panel(&mut self, ui: &mut egui::Ui, theme: &Theme) {
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            self.info_cards(ui, theme);
            if !self.view.parameters.is_empty() {
                ui.add_space(8.0);
                self.parameters_card(ui, theme);
            }
        });
    }

    /// The Simulation and Molecules cards.
    fn info_cards(&self, ui: &mut egui::Ui, theme: &Theme) {
        let pal = &theme.palette;
        let v = &self.view;
        {
            Card::new().heading("Simulation").show(ui, |ui| {
                if v.path.is_none() {
                    ui.label(RichText::new("No file loaded").color(pal.text_muted));
                    return;
                }
                if let Status::Failed(message) | Status::Finished(message) = &v.status {
                    let color = if matches!(v.status, Status::Failed(_)) { pal.danger } else { pal.success };
                    ui.label(RichText::new(message).color(color));
                    ui.add_space(4.0);
                }
                if v.dimension == 0 {
                    return; // nothing loaded to describe
                }
                ui.add(ProgressBar::new(v.progress()).accent(Accent::Blue));
                ui.add_space(6.0);
                egui::Grid::new("sim-info").num_columns(2).spacing([16.0, 4.0]).show(ui, |ui| {
                    row(ui, pal, "Time", format!("{} of {}", number(v.time), number(v.stop)));
                    row(ui, pal, "Time step", number(v.dt));
                    row(ui, pal, "Steps", v.steps.to_string());
                    if v.status == Status::Running {
                        row(ui, pal, "Speed", format!("{:.0} steps/s", v.steps_per_second));
                    }
                    row(ui, pal, "Dimensions", v.dimension.to_string());
                    let size: Vec<String> = v.low.iter().zip(&v.high).map(|(l, h)| format!("{}–{}", number(*l), number(*h))).collect();
                    row(ui, pal, "System", size.join(" × "));
                });
            });
            if !v.species.is_empty() {
                ui.add_space(8.0);
                Card::new().heading("Molecules").show(ui, |ui| {
                    egui::Grid::new("species").num_columns(2).spacing([16.0, 3.0]).striped(false).show(ui, |ui| {
                        for (i, (name, count)) in v.species.iter().enumerate() {
                            ui.horizontal(|ui| {
                                // the color its molecules are drawn in, in the state most are in
                                let state = v.usual_states.get(i).copied().unwrap_or(0);
                                let style = v.scene.as_ref().and_then(|s| s.style(i as u32 + 1, state));
                                let (rect, _) = ui.allocate_exact_size(egui::vec2(12.0, 12.0), egui::Sense::hover());
                                if let Some(style) = style.filter(|s| s.size > 0.0) {
                                    let [r, g, b] = style.color;
                                    ui.painter().circle(rect.center(), 5.0, color([r, g, b, 1.0]), egui::Stroke::new(1.0, pal.border));
                                }
                                ui.label(RichText::new(name).color(pal.text));
                            });
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                ui.label(RichText::new(count.to_string()).monospace().color(pal.text));
                            });
                            ui.end_row();
                        }
                    });
                });
            }
        }
    }

    /// Sliders for the diffusion coefficients and reaction rates. Changes
    /// take effect at the next time step; Reset returns to the file's values.
    fn parameters_card(&mut self, ui: &mut egui::Ui, theme: &Theme) {
        let pal = &theme.palette;
        let mut changes = Vec::new();
        let editable = self.view.status.can_step();
        Card::new().heading("Parameters").show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            if !editable {
                ui.label(RichText::new("Reset to change parameters.").color(pal.text_muted).small());
            }
            ui.add_enabled_ui(editable, |ui| {
                let groups = [("Diffusion coefficients", true), ("Reaction rates", false)];
                for (heading, diffusion) in groups {
                    let params: Vec<_> = self.view.parameters.iter().filter(|p| (p.kind == ParamKind::Diffusion) == diffusion).collect();
                    if params.is_empty() {
                        continue;
                    }
                    ui.add_space(2.0);
                    ui.label(RichText::new(heading).color(pal.text_muted).small());
                    for p in params {
                        let changed = p.value != p.initial;
                        let mut label = RichText::new(&p.name).color(if changed { pal.amber } else { pal.text });
                        if changed {
                            label = label.strong();
                        }
                        let tip = match p.kind {
                            ParamKind::Diffusion => format!("Diffusion coefficient of {} in solution; {} in the file", p.name, number(p.initial)),
                            ParamKind::Rate(order) => format!("Rate constant of reaction {}, order {order}; {} in the file", p.name, number(p.initial)),
                        };
                        ui.label(label).on_hover_text(&tip);
                        let mut value = p.value;
                        let range = if p.initial > 0.0 { p.initial / 100.0..=p.initial * 100.0 } else { 0.0..=1.0 };
                        ui.spacing_mut().slider_width = (ui.available_width() - 80.0).max(60.0);
                        let slider = egui::Slider::new(&mut value, range)
                            .logarithmic(true)
                            .clamping(egui::SliderClamping::Never)
                            .custom_formatter(|v, _| number(v))
                            .custom_parser(|text| text.trim().parse::<f64>().ok());
                        if ui.add(slider).on_hover_text(&tip).changed() && value >= 0.0 && value.is_finite() {
                            changes.push(Command::SetParameter { kind: p.kind, name: p.name.clone(), value });
                        }
                    }
                }
                let changed: Vec<_> = self.view.parameters.iter().filter(|p| p.value != p.initial).collect();
                if !changed.is_empty() {
                    ui.add_space(6.0);
                    if ui.add(Button::new("Restore the file's values").outline()).clicked() {
                        changes.extend(changed.into_iter().map(|p| Command::SetParameter { kind: p.kind, name: p.name.clone(), value: p.initial }));
                    }
                }
            });
        });
        for change in changes {
            self.command(change);
        }
    }

    /// The editor for the configuration file, with line numbers.
    fn model_panel(&mut self, ui: &mut egui::Ui, theme: &Theme) {
        let pal = &theme.palette;
        let scroll_to_line = self.scroll_to_line.take();
        let error_line = self.error_line_in(&self.view.status).filter(|_| self.model.as_ref().is_some_and(|m| m.text == m.loaded));
        let Some(model) = &mut self.model else { return };
        let (mut save, mut save_as) = (false, false);
        let modified = model.modified();
        ui.horizontal(|ui| {
            ui.set_min_height(30.0); // the buttons' height, so the name is centered beside them
            ui.label(RichText::new(model.name()).strong().color(pal.text));
            if modified {
                ui.add(Badge::new("Edited", BadgeTone::Warning));
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let can_save = model.error.is_none();
                save_as = ui.add(Button::new("Save As…").outline().enabled(can_save)).on_hover_text("Save the model in another file and open it (⇧⌘S)").clicked();
                save = ui.add(Button::icon_text(glyphs::CHECK, "Save").outline().enabled(can_save && modified)).on_hover_text("Save the model (⌘S); Reset then runs it").clicked();
            });
        });
        let path = model.path.display().to_string();
        ui.add(egui::Label::new(RichText::new(&path).color(pal.text_faint).small()).truncate()).on_hover_text(path);
        ui.add_space(4.0);
        if let Some(error) = &model.error {
            ui.label(RichText::new(format!("Cannot read the file: {error}")).color(pal.danger));
            return;
        }

        let font = code_font();
        let row_height = ui.fonts_mut(|f| f.row_height(&font));
        let digit_width = ui.fonts_mut(|f| f.glyph_width(&font, '0'));
        let digits = (model.text.lines().count().max(1).ilog10() + 1) as f32;
        let gutter = ((digits + 2.0) * digit_width).ceil().min(120.0);
        let mut layouter = |ui: &egui::Ui, text: &dyn egui::TextBuffer, _wrap_width: f32| ui.fonts_mut(|f| f.layout_job(highlight(text.as_str(), theme)));
        egui::Frame::NONE.fill(pal.card).corner_radius(6.0).inner_margin(egui::Margin::same(4)).show(ui, |ui| {
            let mut scroll = egui::ScrollArea::both().id_salt("model-editor").auto_shrink([false, false]);
            if let Some(line) = scroll_to_line {
                scroll = scroll.vertical_scroll_offset(line.saturating_sub(4) as f32 * row_height);
            }
            scroll.show(ui, |ui| {
                let behind = ui.painter().add(egui::Shape::Noop); // for the error line's highlight
                let output = egui::TextEdit::multiline(&mut model.text)
                    .id_salt("model-text")
                    .code_editor()
                    .font(font.clone())
                    .frame(egui::Frame::NONE.inner_margin(egui::Margin { left: gutter as i8, right: 8, top: 2, bottom: 2 })) // the frame's margin, not .margin(), applies
                    .desired_width(f32::INFINITY)
                    .min_size(ui.available_size())
                    .layouter(&mut layouter)
                    .show(ui);
                let painter = ui.painter();
                let left = output.response.rect.left();
                for (i, row) in output.galley.rows.iter().enumerate() {
                    let top = output.galley_pos.y + row.rect().top();
                    if error_line == Some(i + 1) {
                        let band = egui::Rect::from_x_y_ranges(left..=output.response.rect.right(), top..=top + row_height);
                        painter.set(behind, egui::Shape::rect_filled(band, 0.0, pal.danger.gamma_multiply(0.25)));
                    }
                    painter.text(egui::pos2(left + gutter - digit_width, top), egui::Align2::RIGHT_TOP, (i + 1).to_string(), font.clone(), pal.text_faint);
                }
            });
        });
        if save {
            self.save();
        }
        if save_as {
            self.pick_save_as_file();
        }
    }

    fn log_panel(&mut self, ui: &mut egui::Ui, theme: &Theme) {
        let pal = &theme.palette;
        ui.horizontal(|ui| {
            ui.label(RichText::new("Log").strong().color(pal.text));
            ui.add_space(8.0);
            ui.add(Checkbox::new(&mut self.settings.show_details, "Show details"));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.add(Button::new("Clear").outline()).clicked() {
                    self.log.clear();
                }
            });
        });
        ui.add_space(4.0);
        let shown: Vec<&LogLine> = self.log.iter().filter(|l| self.settings.show_details || !l.is_detail()).collect();
        let row_height = ui.fonts_mut(|f| f.row_height(&code_font()));
        egui::Frame::NONE.fill(pal.card).corner_radius(6.0).inner_margin(egui::Margin::same(6)).show(ui, |ui| {
            egui::ScrollArea::both()
                .auto_shrink([false, false])
                .stick_to_bottom(true)
                .show_rows(ui, row_height, shown.len(), |ui, rows| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    for line in &shown[rows] {
                        let color = if line.is_error() {
                            pal.danger
                        } else if line.is_warning() {
                            pal.warning
                        } else if line.is_detail() {
                            pal.text_faint
                        } else {
                            pal.text_muted
                        };
                        ui.label(RichText::new(&line.text).font(code_font()).color(color));
                    }
                });
        });
    }
}

impl eframe::App for SmoldynApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) { self.show(ui); }
}

/// The plot color of each species: its drawing color in the state most of its
/// molecules are in, lightened or darkened until it shows on the plot's
/// background. A species whose color is too close to an earlier species'
/// color gets a theme color instead.
fn series_colors(view: &View, background: Color32, pal: &elegance::Palette) -> Vec<Color32> {
    let fallback = [pal.blue, pal.red, pal.green, pal.amber, pal.purple, pal.text_muted];
    let toward = if luminance(background) < 0.5 { Color32::WHITE } else { Color32::BLACK };
    let mut chosen: Vec<Color32> = Vec::new();
    for i in 0..view.species.len() {
        let state = view.usual_states.get(i).copied().unwrap_or(0);
        let own = view.scene.as_ref().and_then(|s| s.style(i as u32 + 1, state)).map(|s| color([s.color[0], s.color[1], s.color[2], 1.0]));
        let visible = |c: Color32| (luminance(c) - luminance(background)).abs() > 0.15;
        let distinct = |c: Color32, chosen: &[Color32]| chosen.iter().all(|&d| distance(c, d) > 60.0);
        let own = own.map(|c| (0..=7).map(|k| c.lerp_to_gamma(toward, k as f32 * 0.1)).find(|&c| visible(c)).unwrap_or(c));
        let pick = match own {
            Some(c) if distinct(c, &chosen) => c,
            _ => fallback.iter().copied().find(|&c| distinct(c, &chosen)).unwrap_or(fallback[i % fallback.len()]),
        };
        chosen.push(pick);
    }
    chosen
}

/// Relative luminance, from 0 (black) to 1 (white).
fn luminance(c: Color32) -> f32 {
    let lin = |v: u8| egui::ecolor::linear_f32_from_gamma_u8(v);
    0.2126 * lin(c.r()) + 0.7152 * lin(c.g()) + 0.0722 * lin(c.b())
}

/// Distance between two colors, in 8-bit RGB units.
fn distance(a: Color32, b: Color32) -> f32 {
    let d = |x: u8, y: u8| (x as f32 - y as f32).powi(2);
    (d(a.r(), b.r()) + d(a.g(), b.g()) + d(a.b(), b.b())).sqrt()
}

fn status_badge(status: &Status) -> (&'static str, BadgeTone) {
    match status {
        Status::Empty => ("No file", BadgeTone::Neutral),
        Status::Loading => ("Loading", BadgeTone::Info),
        Status::Ready => ("Ready", BadgeTone::Info),
        Status::Running => ("Running", BadgeTone::Ok),
        Status::Paused => ("Paused", BadgeTone::Warning),
        Status::Finished(_) => ("Finished", BadgeTone::Ok),
        Status::Failed(_) => ("Error", BadgeTone::Danger),
    }
}

fn row(ui: &mut egui::Ui, pal: &elegance::Palette, label: &str, value: String) {
    ui.label(RichText::new(label).color(pal.text_muted));
    ui.label(RichText::new(value).color(pal.text));
    ui.end_row();
}

/// Formats a number compactly: up to 6 significant digits, no trailing zeros.
pub fn number(x: f64) -> String {
    if x == 0.0 || !x.is_finite() {
        return format!("{x}");
    }
    let magnitude = x.abs().log10().floor() as i32;
    if !(-4..6).contains(&magnitude) {
        let s = format!("{x:.5e}");
        let (mantissa, exponent) = s.split_once('e').unwrap_or((&s, "0"));
        let mantissa = if mantissa.contains('.') { mantissa.trim_end_matches('0').trim_end_matches('.') } else { mantissa };
        return format!("{mantissa}e{exponent}");
    }
    let decimals = (5 - magnitude).max(0) as usize;
    let s = format!("{x:.decimals$}");
    if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.').to_string() } else { s }
}

/// The font for configuration files and the log.
fn code_font() -> egui::FontId { egui::FontId::monospace(13.0) }

/// Finds the line number in a Smoldyn load error, such as "Error reading file
/// in line 6".
fn error_line(message: &str) -> Option<usize> {
    let rest = &message[message.find("in line ")? + "in line ".len()..];
    let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
    digits.parse().ok().filter(|&n| n > 0)
}

/// Lays out a configuration file: comments faint, statement names in the
/// accent color, and the rest as normal text. Lines don't wrap.
fn highlight(text: &str, theme: &Theme) -> egui::text::LayoutJob {
    let pal = &theme.palette;
    let font = code_font();
    let mut job = egui::text::LayoutJob::default();
    let mut add = |text: &str, color: Color32| {
        if !text.is_empty() {
            job.append(text, 0.0, egui::TextFormat { font_id: font.clone(), color, ..Default::default() });
        }
    };
    for line in text.split_inclusive('\n') {
        let (code, comment) = match line.find('#') {
            Some(i) => (&line[..i], &line[i..]),
            None => (line, ""),
        };
        let indent = code.len() - code.trim_start().len();
        let rest = &code[indent..];
        let word_end = rest.find(char::is_whitespace).unwrap_or(rest.len());
        add(&code[..indent], pal.text);
        add(&rest[..word_end], pal.blue);
        add(&rest[word_end..], pal.text);
        add(comment, pal.text_faint);
    }
    job
}

#[cfg(test)]
mod tests {
    use super::{error_line, number};

    #[test]
    fn error_lines_are_found() {
        assert_eq!(error_line("Error reading file in line 6\nline: difc Q 1"), Some(6));
        assert_eq!(error_line("Error reading file in line 123"), Some(123));
        assert_eq!(error_line("Simulation terminated during diffusion"), None);
        assert_eq!(error_line("in line x"), None);
    }

    #[test]
    fn numbers_are_compact() {
        assert_eq!(number(0.0), "0");
        assert_eq!(number(0.5), "0.5");
        assert_eq!(number(100.0), "100");
        assert_eq!(number(0.01), "0.01");
        assert_eq!(number(12.3456789), "12.3457");
        assert_eq!(number(1e-6), "1e-6");
        assert_eq!(number(1.5e7), "1.5e7");
        assert_eq!(number(-2.0), "-2");
    }
}
