//! Tests of the window, drawn off screen with egui_kittest. Screenshots are
//! saved in Cargo's test folder, target/tmp/screenshots, for checking by eye.

use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use smoldyn_gui::SmoldynApp;
use smoldyn_gui::runner::Status;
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

fn window(file: Option<PathBuf>) -> Harness<'static, SmoldynApp> {
    let app = SmoldynApp::new(&egui::Context::default(), None);
    let mut harness = Harness::builder()
        .with_size(egui::vec2(1200.0, 780.0))
        .with_pixels_per_point(1.0)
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
    harness.get_by_label("twospecies.txt");
    harness.get_by_label_contains("A -> B"); // the file's text
    harness.get_by_label("200"); // molecules of A
    screenshot(&mut harness, "loaded");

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

    harness.get_by_label("Reset").click();
    wait_for(&mut harness, "reset", |app| app.view().status == Status::Ready && app.view().steps == 0);
    harness.get_by_label("Ready");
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
}

#[test]
fn errors_in_the_file_are_shown() {
    let _turn = turn();
    let path = model_file("error");
    std::fs::write(&path, "dim 2\nboundaries 0 0 10\nboundaries 1 0 10\nspecies A\nmol 10 A u u\ndifc Q 1\nend_file\n").unwrap();
    let mut harness = window(Some(path));
    wait_for(&mut harness, "failure", |app| matches!(app.view().status, Status::Failed(_)));
    harness.get_by_label("Error");
    // the bad line shows in the file view and in the error message
    assert!(harness.query_all_by_label_contains("difc Q 1").count() >= 2);
    assert!(harness.get_by_label("Run").accesskit_node().is_disabled());
    screenshot(&mut harness, "error");
}
