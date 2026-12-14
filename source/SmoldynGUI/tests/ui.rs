//! Tests of the window, drawn off screen with egui_kittest. Screenshots are
//! saved in Cargo's test folder, target/tmp/screenshots, for checking by eye.

use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use smoldyn_gui::SmoldynApp;
use smoldyn_gui::app::{PLOT_TAB, SaveAnswer, Then, VIEW_TAB};
use smoldyn_gui::runner::{Command, Status};
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

/// Only one simulation can exist at a time, so tests take turns.
static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

fn turn() -> MutexGuard<'static, ()> { ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner()) }

const MODEL: &str = "\
# Two species in a box; A turns into B
dim 2
boundaries 0 0 10 r
boundaries 1 0 10 r
species A B
difc A 1      # diffusion coefficient
difc B 1
color A red
color B blue
time_start 0
time_stop 2
time_step 0.01
random_seed 3
mol 200 A u u
reaction r1 A -> B 1
end_file
";

fn window(file: Option<PathBuf>) -> Harness<'static, SmoldynApp> { window_sized(file, 780.0) }

fn window_sized(file: Option<PathBuf>, height: f32) -> Harness<'static, SmoldynApp> {
    let app = SmoldynApp::new(&egui::Context::default(), None);
    let mut harness = Harness::builder()
        .with_size(egui::vec2(1200.0, height))
        .with_pixels_per_point(1.0)
        .with_step_dt(1.0 / 60.0) // real frame times, so two quick clicks are a double-click
        .build_ui_state(|ui, app: &mut SmoldynApp| app.show(ui), app);
    // the app requests repaints from its simulation thread, so it needs the harness's context
    let ctx = harness.ctx.clone();
    drop(std::mem::replace(harness.state_mut(), SmoldynApp::new(&ctx, None)));
    if let Some(file) = file {
        harness.state_mut().open(file);
    }
    harness.run_steps(2);
    harness
}

/// A window whose settings are read from and saved to `settings`.
fn window_with_settings(settings: PathBuf) -> Harness<'static, SmoldynApp> {
    let mut harness = window(None);
    let ctx = harness.ctx.clone();
    drop(std::mem::replace(harness.state_mut(), SmoldynApp::with_settings_file(&ctx, None, settings)));
    harness.run_steps(2);
    harness
}

/// Steps the window until `done`, or panics after a while.
fn wait_for(harness: &mut Harness<'static, SmoldynApp>, what: &str, done: impl Fn(&SmoldynApp) -> bool) {
    let start = Instant::now();
    loop {
        harness.step();
        if done(harness.state()) {
            harness.run_steps(2); // let the layout settle
            return;
        }
        assert!(start.elapsed() < Duration::from_secs(30), "timed out waiting for {what}: {:?}", harness.state().view());
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn screenshot(harness: &mut Harness<'static, SmoldynApp>, name: &str) {
    let image = harness.render().expect("render the window");
    assert!(image.width() >= 1000 && image.height() >= 700);
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("screenshots");
    std::fs::create_dir_all(&dir).unwrap();
    image.save(dir.join(format!("{name}.png"))).unwrap();
}

fn model_file(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("smoldyn-gui-ui-{tag}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("twospecies.txt");
    std::fs::write(&path, MODEL).unwrap();
    path
}

#[test]
fn empty_window_invites_opening_a_file() {
    let _turn = turn();
    let mut harness = window(None);
    harness.get_by_label_contains("drop one on this window");
    harness.get_by_label("No file");
    screenshot(&mut harness, "empty");
}

#[test]
fn open_run_to_the_end_and_reset() {
    let _turn = turn();
    let path = model_file("run");
    let mut harness = window(Some(path));
    wait_for(&mut harness, "loading", |app| app.view().status == Status::Ready);
    harness.get_by_label("Ready");
    assert_eq!(harness.state().tab(), VIEW_TAB);
    harness.get_by_label("200"); // molecules of A
    harness.get_by_label("twospecies.txt"); // the editor's heading
    assert_eq!(harness.state().model_text(), Some(MODEL));
    screenshot(&mut harness, "loaded");
    let narrow = harness.state().viewer().rect().width();
    harness.get_by_label("Hide model").click();
    harness.run_steps(3);
    assert!(harness.query_by_label("twospecies.txt").is_none(), "the editor is hidden");
    assert!(harness.state().viewer().rect().width() > narrow + 200.0, "the view takes its room");
    screenshot(&mut harness, "model-hidden");
    harness.get_by_label("Show model").click();
    harness.run_steps(3);
    harness.get_by_label("twospecies.txt");

    harness.get_by_label("Step").click();
    wait_for(&mut harness, "a step", |app| app.view().steps == 1);
    harness.get_by_label("Paused");

    harness.get_by_label("Run").click();
    wait_for(&mut harness, "the end", |app| matches!(app.view().status, Status::Finished(_)));
    harness.get_by_label("Finished");
    harness.get_by_label("Simulation complete");
    assert_eq!(harness.state().view().steps, 200);
    assert!(harness.state().log().iter().any(|l| l.text.contains("SIMULATION PARAMETERS")));
    screenshot(&mut harness, "finished");

    harness.get_by_label("Plot").click();
    harness.run_steps(3);
    assert_eq!(harness.state().tab(), PLOT_TAB);
    let history = harness.state().history();
    assert_eq!((history.len(), history.counts[0][0]), (201, 200.0));
    harness.get_by_label("Counts recorded every time step");
    screenshot(&mut harness, "plot");
    let image = harness.render().unwrap();
    let reddish = image.pixels().filter(|p| p[0] > 150 && p[1] < 90 && p[2] < 90).count();
    assert!(reddish > 300, "species A's red line is drawn: {reddish} pixels");
    harness.get_by_label("Log scale").click();
    harness.run_steps(3);
    screenshot(&mut harness, "plot-log");
    harness.get_by_label("View").click();
    harness.run_steps(2);

    harness.get_by_label("Reset").click();
    wait_for(&mut harness, "reset", |app| app.view().status == Status::Ready && app.view().steps == 0);
    harness.get_by_label("Ready");
}

#[test]
fn asks_before_replacing_output_files() {
    let _turn = turn();
    let path = model_file("replace");
    let text = MODEL.replace("end_file", "output_files counts.txt notyet.txt\nappend_files log.txt\ncmd a molcount counts.txt\nend_file");
    std::fs::write(&path, text).unwrap();
    let folder = path.parent().unwrap().to_path_buf();
    let _ = std::fs::remove_file(folder.join("notyet.txt"));
    std::fs::write(folder.join("counts.txt"), "precious\n").unwrap();
    std::fs::write(folder.join("log.txt"), "kept\n").unwrap(); // appended to, so not asked about
    let mut harness = window(Some(path.clone()));
    wait_for(&mut harness, "loading", |app| app.view().status == Status::Ready);

    // Cancel leaves the file alone and doesn't run
    harness.get_by_label("Run").click();
    harness.run_steps(3);
    assert_eq!(harness.state().replace_dialog(), Some(&[folder.join("counts.txt")][..]));
    assert!(harness.query_all_by_label("Replace an existing output file?").next().is_some(), "the dialog's heading");
    harness.get_by_label("counts.txt");
    screenshot(&mut harness, "replace");
    // the dialog has the keyboard: Space presses its close button, which cancels
    harness.key_press(egui::Key::Space);
    harness.run_steps(3);
    assert!(harness.state().replace_dialog().is_none());
    assert_eq!(harness.state().view().status, Status::Ready);
    harness.get_by_label("Run").click();
    harness.run_steps(3);
    assert!(harness.state().replace_dialog().is_some());
    harness.get_by_label("Cancel").click();
    harness.run_steps(3);
    assert!(harness.state().replace_dialog().is_none());
    std::thread::sleep(Duration::from_millis(200));
    harness.run_steps(2);
    assert_eq!(harness.state().view().status, Status::Ready);
    assert_eq!(std::fs::read_to_string(folder.join("counts.txt")).unwrap(), "precious\n");

    // Replace runs, and replaces the file
    harness.key_press(egui::Key::ArrowRight);
    harness.run_steps(3);
    assert!(harness.state().replace_dialog().is_some(), "Step asks too");
    harness.get_by_label("Replace").click();
    wait_for(&mut harness, "a step", |app| app.view().steps == 1);
    assert!(harness.state().replace_dialog().is_none());
    harness.state_mut().command(Command::Run);
    wait_for(&mut harness, "the end", |app| matches!(app.view().status, Status::Finished(_)));
    let counts = std::fs::read_to_string(folder.join("counts.txt")).unwrap();
    assert!(counts.starts_with("2 "), "replaced by the count at the end: {counts}");
    assert!(std::fs::read_to_string(folder.join("log.txt")).unwrap().starts_with("kept\n"));

    // not asked again for the same model after Reset, but asked again after opening it
    harness.state_mut().command(Command::Reset);
    wait_for(&mut harness, "reset", |app| app.view().status == Status::Ready && app.view().steps == 0);
    harness.state_mut().command(Command::Step);
    wait_for(&mut harness, "a step", |app| app.view().steps == 1);
    assert!(harness.state().replace_dialog().is_none());
    harness.state_mut().open(path);
    wait_for(&mut harness, "loading", |app| app.view().status == Status::Ready && app.view().steps == 0);
    harness.state_mut().command(Command::Run);
    assert!(harness.state().replace_dialog().is_some());
    harness.state_mut().answer_replace(false);
    assert!(harness.state().replace_dialog().is_none());
}

#[test]
fn space_runs_and_pauses() {
    let _turn = turn();
    let path = model_file("space");
    std::fs::write(&path, MODEL.replace("time_stop 2", "time_stop 100000")).unwrap();
    let mut harness = window(Some(path));
    wait_for(&mut harness, "loading", |app| app.view().status == Status::Ready);
    harness.key_press(egui::Key::Space);
    wait_for(&mut harness, "running", |app| app.view().status == Status::Running && app.view().steps > 10);
    harness.get_by_label("Pause");
    screenshot(&mut harness, "running");
    harness.key_press(egui::Key::Space);
    wait_for(&mut harness, "paused", |app| app.view().status == Status::Paused);
    harness.get_by_label("Run");

    harness.get_by_label("Light theme").click();
    harness.run_steps(3);
    harness.get_by_label("Dark theme");
    screenshot(&mut harness, "light");

    // a long run: the plot's history is thinned, evenly, and still starts at 0
    harness.key_press(egui::Key::Space);
    wait_for(&mut harness, "a long run", |app| app.view().steps > 6000);
    harness.key_press(egui::Key::Space);
    wait_for(&mut harness, "paused", |app| app.view().status == Status::Paused);
    let history = harness.state().history();
    assert!(history.stride() >= 2 && history.len() < smoldyn_gui::history::MAX_SAMPLES, "stride {} with {} samples", history.stride(), history.len());
    assert_eq!(history.times[0], 0.0);
    let gap = history.times[1] - history.times[0];
    assert!(history.times.windows(2).all(|w| (w[1] - w[0] - gap).abs() < 1e-6), "evenly spaced");
    assert!((gap - 0.01 * history.stride() as f64).abs() < 1e-9);
    harness.get_by_label("Plot").click();
    harness.run_steps(3);
    harness.get_by_label_contains(&format!("every {} time steps", history.stride()));
    screenshot(&mut harness, "plot-light");
}

#[test]
fn errors_in_the_file_are_shown() {
    let _turn = turn();
    let mut harness = window(Some(model_file("error-good")));
    wait_for(&mut harness, "loading", |app| app.view().status == Status::Ready);
    harness.get_by_label("Hide model").click(); // a load error shows the editor again
    harness.run_steps(2);
    let path = model_file("error");
    std::fs::write(&path, "dim 2\nboundaries 0 0 10\nboundaries 1 0 10\nspecies A\nmol 10 A u u\ndifc Q 1\nend_file\n").unwrap();
    harness.state_mut().open(path);
    wait_for(&mut harness, "failure", |app| matches!(app.view().status, Status::Failed(_)));
    harness.get_by_label("Error");
    harness.get_by_label("Hide model");
    // the bad line shows in the editor and in the error message
    assert!(harness.query_all_by_label_contains("difc Q 1").count() >= 2);
    assert!(harness.get_by_label("Run").accesskit_node().is_disabled());
    screenshot(&mut harness, "error");
}


/// Copies a model from tests/models to a temporary folder, so running it
/// writes nothing here.
fn fixture(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("smoldyn-gui-ui-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(format!("{name}.txt"));
    std::fs::copy(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/models").join(format!("{name}.txt")), &path).unwrap();
    path
}

/// Runs a loaded simulation until at least `steps` time steps, then pauses.
/// A fast simulation may finish first.
fn run_for(harness: &mut Harness<'static, SmoldynApp>, steps: u64) {
    harness.get_by_label("Run").click();
    wait_for(harness, "running", |app| app.view().steps >= steps);
    harness.state_mut().command(Command::Pause);
    wait_for(harness, "paused", |app| matches!(app.view().status, Status::Paused | Status::Finished(_)));
}

#[test]
fn views_in_one_two_and_three_dimensions() {
    let _turn = turn();
    for name in ["view1d", "view2d", "view3d"] {
        let mut harness = window(Some(fixture(name)));
        wait_for(&mut harness, "loading", |app| app.view().status == Status::Ready);
        assert_eq!(harness.state().tab(), VIEW_TAB);
        let scene = harness.state().view().scene.clone().expect("a scene");
        assert!(!scene.surfaces.is_empty());
        screenshot(&mut harness, name);
        run_for(&mut harness, 100);
        screenshot(&mut harness, &format!("{name}-running"));
    }
}

/// One big red molecule in the middle of a white system.
const DOT: &str = "dim 2\nboundaries 0 0 10\nboundaries 1 0 10\nspecies A\ncolor A 1 0 0\ndisplay_size A 1\n\
graphics opengl_good\nbackground_color 1 1 1\nframe_thickness 0\ntime_start 0\ntime_stop 1\ntime_step 0.01\nmol 1 A 5 5\nend_file\n";

fn is_red(image: &image::RgbaImage, at: egui::Pos2) -> bool {
    let p = image.get_pixel(at.x.round() as u32, at.y.round() as u32);
    // spheres are lighter in the middle, so red here means clearly more red than anything else
    p[0] > 150 && p[0] as i32 - p[1] as i32 > 80 && p[0] as i32 - p[2] as i32 > 80
}

fn is_white(image: &image::RgbaImage, at: egui::Pos2) -> bool {
    let p = image.get_pixel(at.x.round() as u32, at.y.round() as u32);
    p[0] > 240 && p[1] > 240 && p[2] > 240
}

#[test]
fn molecules_are_drawn_where_they_are_and_the_view_pans() {
    let _turn = turn();
    let path = model_file("dot");
    std::fs::write(&path, DOT).unwrap();
    let mut harness = window(Some(path));
    wait_for(&mut harness, "loading", |app| app.view().status == Status::Ready);
    harness.run_steps(2);
    let rect = harness.state().viewer().rect();
    // the system fits in 90% of the view, so 1 system unit is this many points
    let radius = rect.width().min(rect.height()) * 0.9 / 10.0;
    let center = rect.center();
    let image = harness.render().unwrap();
    assert!(is_red(&image, center), "the molecule at (5, 5) is in the middle");
    assert!(is_red(&image, center + egui::vec2(0.6 * radius, 0.0)), "its radius is its display size");
    assert!(is_white(&image, center + egui::vec2(1.6 * radius, 0.0)), "the background is the model's");
    assert!(is_white(&image, center - egui::vec2(0.0, 1.6 * radius)));

    // dragging moves the view
    let shift = egui::vec2(radius * 2.5, 0.0);
    harness.hover_at(center);
    harness.drag_at(center);
    harness.step();
    for i in 1..=5 {
        harness.hover_at(center + shift * (i as f32 / 5.0));
        harness.step();
    }
    harness.drop_at(center + shift);
    harness.run_steps(2);
    let image = harness.render().unwrap();
    assert!(is_red(&image, center + shift), "the molecule moved with the drag");
    assert!(is_white(&image, center));

    // double-clicking returns to the starting view
    harness.hover_at(center);
    harness.step();
    for _ in 0..2 {
        for pressed in [true, false] {
            harness.event(egui::Event::PointerButton { pos: center, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() });
            harness.step();
        }
    }
    harness.run_steps(3);
    assert_eq!(harness.state().viewer().camera().unwrap().center, [5.0, 5.0, 0.0]);
    harness.remove_cursor(); // the drawn cursor would cover the middle
    harness.run_steps(2);
    let image = harness.render().unwrap();
    assert!(is_red(&image, center), "back in the middle");
}

#[test]
fn dragging_turns_the_3d_view() {
    let _turn = turn();
    let mut harness = window(Some(fixture("view3d")));
    wait_for(&mut harness, "loading", |app| app.view().status == Status::Ready);
    harness.run_steps(2);
    let before = harness.state().viewer().camera().unwrap();
    let center = harness.state().viewer().rect().center();
    harness.hover_at(center);
    harness.drag_at(center);
    harness.step();
    for i in 1..=4 {
        harness.hover_at(center + egui::vec2(25.0 * i as f32, 0.0));
        harness.step();
    }
    harness.drop_at(center + egui::vec2(100.0, 0.0));
    harness.run_steps(2);
    let after = harness.state().viewer().camera().unwrap();
    assert!((after.yaw - before.yaw - 0.8).abs() < 0.05, "turned by 100 points: {} -> {}", before.yaw, after.yaw);
    assert_eq!(after.pitch, before.pitch);
    assert_eq!(after.center, before.center, "turning doesn't move the center");
    screenshot(&mut harness, "view3d-turned");
}

#[test]
fn settings_recent_files_examples_and_export() {
    let _turn = turn();
    let dir = std::env::temp_dir().join(format!("smoldyn-gui-ui-settings-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let settings = dir.join("settings.json");
    let copies = dir.join("copies");
    std::fs::write(&settings, format!("{{\"examples_copy\": {:?}, \"speed\": 10.0}}", copies)).unwrap();

    // an example opens as a copy, through the menus
    let mut harness = window_with_settings(settings.clone());
    harness.get_by_label("10 steps/s"); // the saved speed limit
    harness.get_by_label("Examples").click();
    harness.run_steps(2);
    harness.get_by_label("S2_config").click();
    harness.run_steps(2);
    screenshot(&mut harness, "examples");
    harness.get_by_role(egui::accesskit::Role::TextInput).click();
    harness.run_steps(2);
    harness.get_by_role(egui::accesskit::Role::TextInput).type_text("bireactA");
    harness.run_steps(2);
    screenshot(&mut harness, "examples-search");
    harness.get_by_label("bireactAB.txt").click();
    wait_for(&mut harness, "loading", |app| app.view().status == Status::Ready);
    assert!(harness.query_by_label("S2_config").is_none(), "the dialog closes");
    let copy = copies.join("S8_reactions/bireact/bireactAB.txt");
    assert_eq!(harness.state().view().path.as_deref(), Some(copy.as_path()));
    assert!(harness.state().log().iter().any(|l| l.text.starts_with("Opened a copy of the example")));

    // run a little, then export the counts
    harness.state_mut().command(Command::Step);
    harness.run_steps(3);
    harness.get_by_label("Replace").click(); // the copied example came with its old output file
    wait_for(&mut harness, "a step", |app| app.view().steps == 1);
    let csv = dir.join("counts.csv");
    harness.state().export_counts(&csv).unwrap();
    let text = std::fs::read_to_string(&csv).unwrap();
    let rows: Vec<&str> = text.lines().collect();
    assert!(rows[0].starts_with("time,As,Bs,Cs,"), "{}", rows[0]);
    assert_eq!(rows.len(), 3, "a sample at the start and after the step: {text}");

    // settings are saved as they change
    harness.get_by_label("Light theme").click();
    harness.run_steps(2);
    let saved = smoldyn_gui::settings::Settings::load(&settings);
    assert!(!saved.dark);
    assert_eq!(saved.recent, vec![copy.clone()]);
    drop(harness);

    // and read by the next window, whose Recent menu reopens the file
    let mut harness = window_with_settings(settings);
    assert!(!harness.state().settings().dark);
    harness.get_by_label("Recent").click();
    harness.run_steps(2);
    screenshot(&mut harness, "recent-menu");
    harness.get_by_label("bireactAB.txt").click();
    wait_for(&mut harness, "loading", |app| app.view().status == Status::Ready);
    assert_eq!(harness.state().view().path.as_deref(), Some(copy.as_path()));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn parameters_card_shows_and_restores_changes() {
    use smoldyn_gui::sim::ParamKind;
    let _turn = turn();
    let mut harness = window_sized(Some(model_file("params")), 1000.0);
    wait_for(&mut harness, "loading", |app| app.view().status == Status::Ready);
    harness.get_by_label("Parameters");
    harness.get_by_label("Diffusion coefficients");
    harness.get_by_label("Reaction rates");
    harness.get_by_label("r1");
    assert!(harness.query_by_label("Restore the file's values").is_none());

    harness.state_mut().command(Command::SetParameter { kind: ParamKind::Rate(1), name: "r1".into(), value: 4.0 });
    wait_for(&mut harness, "the change", |app| app.view().parameters.iter().any(|p| p.name == "r1" && p.value == 4.0));
    screenshot(&mut harness, "parameters");
    harness.get_by_label("Restore the file's values").click();
    wait_for(&mut harness, "the restore", |app| app.view().parameters.iter().all(|p| p.value == p.initial));
    assert!(harness.query_by_label("Restore the file's values").is_none());
}

#[test]
fn the_model_is_edited_saved_and_rerun() {
    let _turn = turn();
    let path = model_file("edit");
    let mut harness = window(Some(path.clone()));
    wait_for(&mut harness, "loading", |app| app.view().status == Status::Ready);
    assert!(!harness.state().is_modified());
    assert!(harness.get_by_label("Save").accesskit_node().is_disabled(), "nothing to save");

    // typing into the editor
    harness.get_by_role(egui::accesskit::Role::MultilineTextInput).click();
    harness.run_steps(2);
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::ArrowDown); // to the end
    harness.run_steps(1);
    harness.get_by_role(egui::accesskit::Role::MultilineTextInput).type_text("# typed\n");
    harness.run_steps(2);
    assert!(harness.state().model_text().unwrap().ends_with("end_file\n# typed\n"), "{:?}", harness.state().model_text());
    assert!(harness.state().is_modified());
    harness.get_by_label("Edited");
    screenshot(&mut harness, "edited");
    assert_eq!(std::fs::read_to_string(&path).unwrap(), MODEL, "not saved yet");

    // Save writes the file
    harness.get_by_label("Save").click();
    harness.run_steps(2);
    assert!(!harness.state().is_modified());
    assert!(harness.query_by_label("Edited").is_none());
    assert_eq!(std::fs::read_to_string(&path).unwrap(), format!("{MODEL}# typed\n"));
    assert!(harness.state().log().iter().any(|l| l.text == "Saved twospecies.txt. Reset runs the changes."));

    // Reset saves edits first, then runs them
    let edited = MODEL.replace("mol 200 A", "mol 50 A");
    harness.state_mut().set_model_text(&edited);
    harness.state_mut().command(Command::Reset);
    wait_for(&mut harness, "reloading", |app| app.view().status == Status::Ready && app.view().species.first().is_some_and(|s| s.1 == 50));
    assert_eq!(std::fs::read_to_string(&path).unwrap(), edited);
    assert!(!harness.state().is_modified());

    // opening another file with unsaved edits asks first
    let other = model_file("edit-other");
    harness.state_mut().set_model_text("dim 1\n");
    harness.state_mut().open(other.clone());
    harness.run_steps(2);
    assert_eq!(harness.state().unsaved_dialog(), Some(&Then::Open(other.clone())));
    harness.get_by_label("Don't Save");
    screenshot(&mut harness, "unsaved");
    let ctx = harness.ctx.clone();
    harness.state_mut().answer_unsaved(&ctx, SaveAnswer::Cancel);
    harness.run_steps(2);
    assert_eq!(harness.state().model_text(), Some("dim 1\n"), "cancel keeps the edits");
    harness.state_mut().open(other.clone());
    harness.run_steps(2);
    harness.get_by_label("Don't Save").click();
    wait_for(&mut harness, "the other file", |app| app.view().path.as_deref() == Some(other.as_path()) && app.view().status == Status::Ready);
    assert_eq!(std::fs::read_to_string(&path).unwrap(), edited, "the edits were discarded");
    assert_eq!(harness.state().model_text(), Some(MODEL));
}

/// A straight red filament across the middle of a white system, and a
/// second filament type that isn't drawn.
const FILAMENTS: &str = "dim 2\nboundaries 0 0 10\nboundaries 1 0 10\nbackground_color 1 1 1\nframe_thickness 0\n\
time_start 0\ntime_stop 1\ntime_step 0.01\n\
start_filament_type line\ncolor 1 0 0\nthickness 4\npolygon edge\nend_filament_type\n\
start_filament_type hidden\ncolor 0 0 1\npolygon none\nend_filament_type\n\
start_filament line:f1\nfirst_segment 2 5  3 0\nadd_segment 3 0\nend_filament\n\
start_filament hidden:f2\nfirst_segment 2 2  6 0\nend_filament\nend_file\n";

#[test]
fn filaments_are_drawn() {
    let _turn = turn();
    let path = model_file("filaments");
    std::fs::write(&path, FILAMENTS).unwrap();
    let mut harness = window(Some(path));
    wait_for(&mut harness, "loading", |app| app.view().status == Status::Ready);
    let view = harness.state().view().clone();
    let scene = view.scene.clone().unwrap();
    let names: Vec<&str> = scene.filament_types.iter().map(|t| t.name.as_str()).collect();
    assert_eq!(names, ["line", "hidden"]);
    assert_eq!((scene.filament_types[0].mode, scene.filament_types[0].thickness, scene.filament_types[1].mode), (2, 4.0, 0));
    let filaments = &view.molecules.filaments;
    assert_eq!(filaments.len(), 2);
    assert_eq!((filaments[0].kind, filaments[0].nodes.len()), (0, 3));
    assert_eq!(filaments[0].nodes[2], [8.0, 5.0, 0.0]);

    // the system is 10 units across in 90% of the view
    let rect = harness.state().viewer().rect();
    let unit = rect.width().min(rect.height()) * 0.9 / 10.0;
    let at = |x: f32, y: f32| rect.center() + egui::vec2((x - 5.0) * unit, (5.0 - y) * unit);
    let image = harness.render().unwrap();
    for x in [3.0, 5.0, 7.0] {
        assert!(is_red(&image, at(x, 5.0)), "the filament passes through ({x}, 5)");
    }
    assert!(is_white(&image, at(1.0, 5.0)), "it starts at x = 2");
    assert!(is_white(&image, at(5.0, 2.0)), "the hidden type isn't drawn");
    screenshot(&mut harness, "filaments");

    // filaments are read again as the simulation runs
    harness.state_mut().command(Command::Step);
    wait_for(&mut harness, "a step", |app| app.view().steps == 1);
    assert_eq!(harness.state().view().molecules.filaments.len(), 2);
}
