//! Tests of the Smoldyn wrapper and the simulation thread, on small models
//! written to a temporary folder.

use smoldyn_gui::runner::{Command, Runner, Status, View};
use smoldyn_gui::sim::{Sim, StepResult, set_log_sink};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

/// Only one simulation can exist at a time, so tests take turns.
static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

fn turn() -> MutexGuard<'static, ()> { ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner()) }

/// A 2D model: 100 A molecules that turn into B, for 100 time steps, writing
/// molecule counts every 10 steps.
const MODEL: &str = "\
dim 2
boundaries 0 0 10 r
boundaries 1 0 10 r
species A B
difc A 1
difc B 1
time_start 0
time_stop 1
time_step 0.01
random_seed 3
mol 100 A u u
reaction r1 A -> B 2
output_files counts.txt
cmd N 10 molcount counts.txt
end_file
";

/// Writes `text` as model.txt in a new folder named for `tag`.
fn write_model(tag: &str, text: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("smoldyn-gui-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("model.txt");
    std::fs::write(&path, text).unwrap();
    path
}

#[test]
fn loads_steps_to_the_end_and_writes_output() {
    let _turn = turn();
    let path = write_model("steps", MODEL);
    let mut sim = Sim::load(&path).expect("load");
    assert_eq!(sim.dimension(), 2);
    assert_eq!(sim.species(), vec!["A", "B"]);
    assert_eq!(sim.molecule_count("A"), 100);
    assert_eq!(sim.molecule_count("B"), 0);
    let times = sim.times();
    assert_eq!((times.start, times.stop, times.step, times.now), (0.0, 1.0, 0.01, 0.0));
    assert_eq!(sim.boundaries(), (vec![0.0, 0.0], vec![10.0, 10.0]));

    sim.open_output_files().expect("open output files");
    let mut steps = 0;
    let finished = loop {
        steps += 1;
        match sim.step() {
            StepResult::Continue => assert!(steps < 1000, "never finished"),
            other => break other,
        }
    };
    assert_eq!(finished, StepResult::Finished("Simulation complete".into()));
    assert_eq!(steps, 100);
    assert!((sim.times().now - 1.0).abs() < 1e-9);
    assert_eq!(sim.molecule_count("A") + sim.molecule_count("B"), 100);
    assert!(sim.molecule_count("B") > 50, "the reaction should convert most A");
    drop(sim); // closes the output file

    let counts = std::fs::read_to_string(path.with_file_name("counts.txt")).unwrap();
    let rows: Vec<&str> = counts.lines().collect();
    assert_eq!(rows.len(), 11, "every 10 steps from 0 to 100: {counts}");
    assert!(rows[0].starts_with("0 100 0"), "{}", rows[0]);
}

#[test]
fn load_errors_name_the_problem() {
    let _turn = turn();
    let path = write_model("bad", "dim 2\nboundaries 0 0 10\nboundaries 1 0 10\nspecies A\nnot_a_statement 3\nend_file\n");
    let error = Sim::load(&path).err().expect("the file should not load");
    assert!(error.contains("not_a_statement"), "{error}");

    let missing = Sim::load(Path::new("/no/such/folder/model.txt")).err().expect("missing file");
    assert!(!missing.is_empty());
}

#[test]
fn only_one_simulation_at_a_time() {
    let _turn = turn();
    let path = write_model("one", MODEL);
    let first = Sim::load(&path).expect("load");
    let second = Sim::load(&path).err().expect("a second simulation should be refused");
    assert!(second.contains("already open"), "{second}");
    drop(first);
    Sim::load(&path).expect("load after the first is freed");
}

#[test]
fn log_messages_reach_the_sink() {
    let _turn = turn();
    let lines = Arc::new(Mutex::new(String::new()));
    let sink = lines.clone();
    set_log_sink(move |_, text| sink.lock().unwrap().push_str(text));
    let path = write_model("log", MODEL);
    let sim = Sim::load(&path).expect("load");
    drop(sim);
    let text = lines.lock().unwrap().clone();
    assert!(text.contains("SIMULATION PARAMETERS"), "{text}");
    assert!(text.contains("species defined"), "{text}");
}

/// Waits until the runner's view satisfies `done`, or panics after a while.
fn wait_for(runner: &Runner, what: &str, done: impl Fn(&View) -> bool) -> View {
    let start = Instant::now();
    loop {
        let view = runner.view();
        if done(&view) {
            return view;
        }
        assert!(start.elapsed() < Duration::from_secs(30), "timed out waiting for {what}: {view:?}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn runner_runs_steps_pauses_and_resets() {
    let _turn = turn();
    let path = write_model("runner", MODEL);
    let runner = Runner::start(|| {});

    runner.send(Command::Load(path.clone()));
    let view = wait_for(&runner, "loading", |v| v.status == Status::Ready);
    assert_eq!(view.path.as_deref(), Some(path.as_path()));
    assert_eq!(view.species, vec![("A".to_string(), 100), ("B".to_string(), 0)]);
    assert_eq!((view.dimension, view.steps, view.time, view.stop), (2, 0, 0.0, 1.0));

    runner.send(Command::Step);
    runner.send(Command::Step);
    let view = wait_for(&runner, "two steps", |v| v.steps == 2);
    assert_eq!(view.status, Status::Paused);
    assert!((view.time - 0.02).abs() < 1e-9, "{}", view.time);

    runner.send(Command::Run);
    let view = wait_for(&runner, "the end", |v| matches!(v.status, Status::Finished(_)));
    assert_eq!(view.steps, 100);
    assert!((view.time - 1.0).abs() < 1e-9);
    assert!((view.progress() - 1.0).abs() < 1e-6);
    let total: i64 = view.species.iter().map(|(_, n)| n).sum();
    assert_eq!(total, 100);

    // finished: Run and Step do nothing until Reset
    runner.send(Command::Step);
    runner.send(Command::Run);
    std::thread::sleep(Duration::from_millis(50));
    assert_eq!(runner.view().steps, 100);

    runner.send(Command::Reset);
    let view = wait_for(&runner, "reset", |v| v.status == Status::Ready);
    assert_eq!((view.steps, view.time), (0, 0.0));
    assert_eq!(view.species[0], ("A".to_string(), 100));

    let log = runner.take_log();
    assert!(log.iter().any(|l| l.text.contains("SIMULATION PARAMETERS")));
    assert!(log.iter().all(|l| !l.text.contains('\n')), "log lines are split");
}

#[test]
fn runner_pause_stops_running() {
    let _turn = turn();
    // long enough that it is still running when paused
    let path = write_model("pause", &MODEL.replace("time_stop 1", "time_stop 100000"));
    let runner = Runner::start(|| {});
    runner.send(Command::Load(path));
    wait_for(&runner, "loading", |v| v.status == Status::Ready);
    runner.send(Command::Run);
    wait_for(&runner, "some steps", |v| v.steps > 100);
    runner.send(Command::Pause);
    let paused = wait_for(&runner, "pause", |v| v.status == Status::Paused);
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(runner.view().steps, paused.steps, "no steps after pausing");
    assert!(paused.steps_per_second > 0.0);
}

#[test]
fn runner_reports_load_failures() {
    let _turn = turn();
    let path = write_model("runner-bad", "dim 2\nnot_a_statement\nend_file\n");
    let runner = Runner::start(|| {});
    runner.send(Command::Load(path));
    let view = wait_for(&runner, "failure", |v| matches!(v.status, Status::Failed(_)));
    let Status::Failed(message) = view.status else { unreachable!() };
    assert!(message.contains("not_a_statement"), "{message}");
    runner.send(Command::Run);
    std::thread::sleep(Duration::from_millis(20));
    assert!(matches!(runner.view().status, Status::Failed(_)));
}
