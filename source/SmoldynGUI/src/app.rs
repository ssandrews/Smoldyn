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

/// The configuration file's text, as shown in the window.
struct ModelText {
    path: PathBuf,
    lines: Vec<String>,
    error: Option<String>,
}

impl ModelText {
    fn read(path: &Path) -> ModelText {
        match std::fs::read_to_string(path) {
            Ok(text) => ModelText { path: path.to_owned(), lines: text.lines().map(str::to_owned).collect(), error: None },
            Err(e) => ModelText { path: path.to_owned(), lines: Vec::new(), error: Some(e.to_string()) },
        }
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
    /// The tab in the middle of the window: [`VIEW_TAB`], [`PLOT_TAB`] or [`MODEL_TAB`].
    tab: usize,
    viewer: Viewer,
    /// The dialog that asks to replace existing output files, while it is open.
    replace: Option<ReplaceRequest>,
    /// The file whose output files the user has agreed to replace, so the
    /// window doesn't ask again after a Reset.
    replace_allowed: Option<PathBuf>,
}

/// The tab that shows the simulation.
pub const VIEW_TAB: usize = 0;
/// The tab that plots molecule counts over time.
pub const PLOT_TAB: usize = 1;
/// The tab that shows the configuration file.
pub const MODEL_TAB: usize = 2;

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
        };
        if let Some(file) = file {
            app.open(file);
        }
        app
    }

    /// Loads a configuration file.
    pub fn open(&mut self, path: PathBuf) {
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
            if let Some(model) = &self.model {
                self.model = Some(ModelText::read(&model.path)); // show any edits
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
        let Some(copies) = self.settings.examples_copy_folder() else {
            self.note(7, "There is no folder to copy the example to.".into());
            return;
        };
        match crate::examples::copy_example(root, model, &copies) {
            Ok(copy) => {
                self.open(copy.clone());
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
            match (&self.view.status, &view.status) {
                (Status::Loading, Status::Ready) => self.tab = VIEW_TAB,
                (_, Status::Failed(_)) if self.scroll_to_line.is_some() => self.tab = MODEL_TAB, // show the line
                _ => {}
            }
        }
        self.view = view;
        self.log.extend(self.runner.take_log());
        let excess = self.log.len().saturating_sub(MAX_LOG_LINES);
        self.log.drain(..excess);
    }

    /// The selected tab: [`VIEW_TAB`], [`PLOT_TAB`] or [`MODEL_TAB`].
    pub fn tab(&self) -> usize { self.tab }

    /// The molecule counts recorded for the plot.
    pub fn history(&self) -> crate::history::History { self.runner.history().clone() }

    /// The simulation view, with its camera.
    pub fn viewer(&self) -> &Viewer { &self.viewer }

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
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(pal.bg).inner_margin(egui::Margin::same(8)))
            .show(ui, |ui| {
                if self.model.is_some() {
                    // segments, unlike a tab bar, name each choice for screen readers
                    ui.add(SegmentedControl::new(&mut self.tab, ["View", "Plot", "Model"]).size(SegmentedSize::Small));
                    ui.add_space(6.0);
                }
                match self.tab {
                    _ if self.model.is_none() => self.model_panel(ui, &theme),
                    VIEW_TAB => self.view_panel(ui, &theme),
                    PLOT_TAB => self.plot_panel(ui, &theme),
                    _ => self.model_panel(ui, &theme),
                }
            });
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
                Status::Failed(_) => "The file could not be loaded. See the Model tab and the log.".to_string(),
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
                Status::Failed(_) => "The file could not be loaded. See the Model tab and the log.",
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
        if self.replace.is_some() || self.examples_browser.open {
            return; // the dialog has the keyboard
        }
        if ctx.input_mut(|i| i.consume_shortcut(&OPEN)) {
            self.pick_file();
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

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let theme_label = if self.settings.dark { "Light theme" } else { "Dark theme" };
                if ui.add(Button::new(theme_label).outline()).clicked() {
                    self.settings.dark = !self.settings.dark;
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

    fn model_panel(&mut self, ui: &mut egui::Ui, theme: &Theme) {
        let pal = &theme.palette;
        let scroll_to_line = self.scroll_to_line.take();
        let error_line = self.error_line_in(&self.view.status);
        let Some(model) = &self.model else {
            ui.centered_and_justified(|ui| {
                ui.label(RichText::new("Open a Smoldyn configuration file with Open (⌘O), or drop one on this window.").color(pal.text_muted).size(15.0));
            });
            return;
        };
        let name = model.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        Card::new().heading(name).show(ui, |ui| {
            if let Some(error) = &model.error {
                ui.label(RichText::new(format!("Cannot read the file: {error}")).color(pal.danger));
                return;
            }
            ui.label(RichText::new(model.path.display().to_string()).color(pal.text_faint).small());
            ui.add_space(4.0);
            let row_height = ui.fonts_mut(|f| f.row_height(&code_font()));
            let digits = model.lines.len().max(1).to_string().len();
            let mut scroll = egui::ScrollArea::both().auto_shrink([false, false]);
            if let Some(line) = scroll_to_line {
                scroll = scroll.vertical_scroll_offset(line.saturating_sub(4) as f32 * row_height);
            }
            scroll.show_rows(ui, row_height, model.lines.len(), |ui, rows| {
                ui.spacing_mut().item_spacing.y = 0.0;
                for i in rows {
                    let job = highlight(i + 1, digits, &model.lines[i], theme);
                    if error_line == Some(i + 1) {
                        egui::Frame::NONE.fill(pal.danger.gamma_multiply(0.25)).show(ui, |ui| {
                            ui.set_min_width(ui.available_width());
                            ui.label(job);
                        });
                    } else {
                        ui.label(job);
                    }
                }
            });
        });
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

/// Lays out one configuration-file line after its line number: comments
/// faint, the statement name in the accent color, and the rest as normal text.
fn highlight(number: usize, digits: usize, line: &str, theme: &Theme) -> egui::text::LayoutJob {
    let pal = &theme.palette;
    let font = code_font();
    let mut job = egui::text::LayoutJob::default();
    let mut add = |text: &str, color: Color32| {
        job.append(text, 0.0, egui::TextFormat { font_id: font.clone(), color, ..Default::default() });
    };
    add(&format!("{number:>digits$}   "), pal.text_faint);
    let (code, comment) = match line.find('#') {
        Some(i) => (&line[..i], &line[i..]),
        None => (line, ""),
    };
    let indent = code.len() - code.trim_start().len();
    let rest = code.trim_start();
    let word_end = rest.find(char::is_whitespace).unwrap_or(rest.len());
    add(&code[..indent], pal.text);
    add(&rest[..word_end], pal.blue);
    add(&rest[word_end..], pal.text);
    if !comment.is_empty() {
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
