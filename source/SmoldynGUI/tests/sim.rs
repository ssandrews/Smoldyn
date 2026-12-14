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

    // the plot's history has every step, and agrees with Smoldyn's own molcount command
    let history = runner.history().clone();
    assert_eq!((history.load, history.species.clone(), history.len(), history.stride()), (1, vec!["A".to_string(), "B".to_string()], 101, 1));
    assert_eq!((history.times[0], history.counts[0][0], history.counts[1][0]), (0.0, 100.0, 0.0));
    assert!((history.times[100] - 1.0).abs() < 1e-9);
    assert!((0..101).all(|k| history.counts[0][k] + history.counts[1][k] == 100.0));
    assert_eq!(history.counts[0][100], view.species[0].1 as f64);
    let written = std::fs::read_to_string(path.with_file_name("counts.txt")).unwrap();
    for row in written.lines() {
        let v: Vec<f64> = row.split_whitespace().map(|x| x.parse().unwrap()).collect();
        let k = (v[0] / 0.01).round() as usize;
        assert_eq!([history.counts[0][k], history.counts[1][k]], [v[1], v[2]], "at time {}", v[0]);
    }

    // finished: Run and Step do nothing until Reset
    runner.send(Command::Step);
    runner.send(Command::Run);
    std::thread::sleep(Duration::from_millis(50));
    assert_eq!(runner.view().steps, 100);

    runner.send(Command::Reset);
    let view = wait_for(&runner, "reset", |v| v.status == Status::Ready);
    assert_eq!((view.steps, view.time), (0, 0.0));
    assert_eq!(view.species[0], ("A".to_string(), 100));
    let history = runner.history().clone();
    assert_eq!((history.load, history.len()), (2, 1), "a new history for each load");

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
fn runner_limits_its_speed() {
    let _turn = turn();
    let path = write_model("speed", &MODEL.replace("time_stop 1", "time_stop 100000"));
    let runner = Runner::start(|| {});
    runner.send(Command::Load(path));
    wait_for(&runner, "loading", |v| v.status == Status::Ready);
    runner.send(Command::SetSpeed(Some(20.0)));
    runner.send(Command::Run);
    let start = Instant::now();
    std::thread::sleep(Duration::from_millis(1000));
    let (steps, elapsed) = (runner.view().steps, start.elapsed().as_secs_f64());
    // one step at the start, then one every 50 ms
    let expected = 1.0 + 20.0 * elapsed;
    assert!((steps as f64 - expected).abs() <= 3.0, "{steps} steps in {elapsed} s");
    let shown = runner.view().steps_per_second;
    assert!((shown - 20.0).abs() < 4.0, "shown speed {shown}");

    // a command is handled at once, not at the next step
    runner.send(Command::SetSpeed(Some(1.0)));
    std::thread::sleep(Duration::from_millis(100));
    let slow = runner.view().steps;
    runner.send(Command::Pause);
    let paused = wait_for(&runner, "pause", |v| v.status == Status::Paused);
    assert!(paused.steps <= slow + 1);

    // and full speed again
    runner.send(Command::SetSpeed(None));
    runner.send(Command::Run);
    wait_for(&runner, "full speed", |v| v.steps > paused.steps + 1000);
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

/// A 3D model with one panel of every shape and molecules in solution and on
/// the surface.
const SHAPES_3D: &str = "\
dim 3
boundaries 0 0 10
boundaries 1 0 10
boundaries 2 0 10
species A B
difc A 1
color A 1 0 0
display_size A 0.5
color B(front) 0 1 0
display_size B(front) 0.2
time_start 0
time_stop 1
time_step 0.01
graphics opengl_good
background_color 0 0 0
frame_thickness 3
start_surface membrane
action both all reflect
color front 0 0 1 0.5
color back 1 1 0 1
polygon front face
polygon back edge
thickness 2
panel rect +0 0 0 0 10 10
panel tri 1 1 1 2 1 1 1 2 1
panel sphere 5 5 5 3 20 15
panel cyl 2 2 2 2 2 8 1 12 3
panel hemi 8 8 8 1 0 0 1 12 6
panel disk 8 2 2 1 0 0 1 16
end_surface
mol 10 A 5 5 5
surface_mol 6 B(front) membrane sph all
end_file
";

#[test]
fn reads_the_scene_and_molecules() {
    use smoldyn_gui::scene::{Method, Shape, draw};
    use smoldyn_gui::sim::MoleculeBuffer;
    let _turn = turn();
    let path = write_model("scene", SHAPES_3D);
    let sim = Sim::load(&path).expect("load");
    let scene = sim.scene();
    assert_eq!(scene.dim, 3);
    assert_eq!(scene.method, Method::Good);
    assert_eq!((scene.low, scene.high), ([0.0; 3], [10.0; 3]));
    assert_eq!(scene.background, [0.0, 0.0, 0.0, 1.0]);
    assert_eq!(scene.frame_thickness, 3.0);
    assert_eq!(scene.species, vec!["A", "B"]);
    let a = scene.style(1, 0).unwrap();
    assert_eq!((a.size, a.color), (0.5, [1.0, 0.0, 0.0]));
    let b = scene.style(2, 1).unwrap(); // B on the front of a surface
    assert_eq!((b.size, b.color), (0.2, [0.0, 1.0, 0.0]));
    assert!(scene.style(3, 0).is_none() && scene.style(0, 0).is_none());

    assert_eq!(scene.surfaces.len(), 1);
    let s = &scene.surfaces[0];
    assert_eq!(s.name, "membrane");
    assert_eq!((s.front.mode, s.front.color), (draw::FACES, [0.0, 0.0, 1.0, 0.5]));
    assert_eq!((s.back.mode, s.back.color), (draw::EDGES, [1.0, 1.0, 0.0, 1.0]));
    assert_eq!(s.thickness, 2.0);
    let shapes: Vec<Shape> = s.panels.iter().map(|p| p.shape).collect();
    assert_eq!(shapes, Shape::ALL.to_vec());
    let sphere = &s.panels[2];
    assert_eq!(sphere.points[0], [5.0, 5.0, 5.0]);
    assert_eq!(sphere.points[1], [3.0, 20.0, 15.0]);
    assert_eq!(sphere.front[0], 1.0);
    let cylinder = &s.panels[3];
    assert_eq!((cylinder.points[0], cylinder.points[1]), ([2.0, 2.0, 2.0], [2.0, 2.0, 8.0]));
    assert_eq!(cylinder.points[2][0], 1.0);
    assert_eq!(cylinder.front[2], 1.0, "front outside, in front[2] for cylinders");
    assert_eq!(s.panels[0].points.len(), 8);

    let mut buffer = MoleculeBuffer::default();
    let molecules = sim.molecules(&mut buffer);
    assert_eq!((molecules.len(), molecules.dim), (16, 3));
    assert_eq!(molecules.counts(2), vec![10, 6]);
    for m in 0..molecules.len() {
        let p = molecules.position(m);
        let r = ((p[0] - 5.0).powi(2) + (p[1] - 5.0).powi(2) + (p[2] - 5.0).powi(2)).sqrt();
        match molecules.species[m] {
            1 => assert_eq!((molecules.states[m], p), (0, [5.0, 5.0, 5.0])),
            2 => assert!(molecules.states[m] == 1 && (r - 3.0).abs() < 1e-3, "B on the sphere: r = {r}"),
            other => panic!("species {other}"),
        }
    }
    // the buffer is reused: a second read gives the same result
    assert_eq!(sim.molecules(&mut buffer), molecules);
}

#[test]
fn lists_the_output_files() {
    let _turn = turn();
    let text = MODEL.replace(
        "output_files counts.txt\n",
        "output_root results/\noutput_files counts.txt stack.txt stdout\nappend_files history.txt\noutput_file_number stack.txt 2\n",
    );
    let path = write_model("outputs", &text);
    let sim = Sim::load(&path).expect("load");
    let results = path.parent().unwrap().join("results");
    let files: Vec<(PathBuf, bool)> = sim.output_files().into_iter().map(|f| (f.path, f.append)).collect();
    assert_eq!(
        files,
        vec![(results.join("counts.txt"), false), (results.join("stack_002.txt"), false), (results.join("history.txt"), true)],
        "standard output is not a file"
    );
    assert!(!results.exists(), "listing the files doesn't create them");
}

#[test]
fn parameters_change_while_running() {
    use smoldyn_gui::sim::{Param, ParamKind};
    let _turn = turn();
    // A turns into B only after the rate is raised from 0
    let path = write_model("params", &MODEL.replace("reaction r1 A -> B 2", "reaction r1 A -> B 0\nreaction r2 A + B -> B 0.5"));
    let runner = Runner::start(|| {});
    runner.send(Command::Load(path));
    let view = wait_for(&runner, "loading", |v| v.status == Status::Ready);
    let p = |kind, name: &str, value| Param { kind, name: name.into(), value, initial: value };
    assert_eq!(
        view.parameters,
        vec![p(ParamKind::Diffusion, "A", 1.0), p(ParamKind::Diffusion, "B", 1.0), p(ParamKind::Rate(1), "r1", 0.0), p(ParamKind::Rate(2), "r2", 0.5)]
    );

    for _ in 0..10 {
        runner.send(Command::Step);
    }
    let view = wait_for(&runner, "ten steps", |v| v.steps == 10);
    assert_eq!(view.species[1].1, 0, "no B while r1's rate is 0");

    runner.send(Command::SetParameter { kind: ParamKind::Rate(1), name: "r1".into(), value: 50.0 });
    runner.send(Command::SetParameter { kind: ParamKind::Diffusion, name: "A".into(), value: 0.0 });
    runner.send(Command::SetParameter { kind: ParamKind::Diffusion, name: "nothing".into(), value: 1.0 });
    runner.send(Command::Step);
    let view = wait_for(&runner, "a step", |v| v.steps == 11);
    // probability 1 - exp(-50 * 0.01) = 0.39 per A molecule
    assert!((20..=60).contains(&view.species[1].1), "A reacts at the new rate: {:?}", view.species);
    let r1 = view.parameters.iter().find(|p| p.name == "r1").unwrap();
    assert_eq!((r1.value, r1.initial), (50.0, 0.0));
    let log = runner.take_log();
    assert!(log.iter().any(|l| l.text.starts_with("Changed the rate of reaction r1 to 50 at time 0.1")), "the change is logged");
    assert!(log.iter().any(|l| l.text.starts_with("Could not change the diffusion coefficient of nothing") && l.is_warning()));

    runner.send(Command::Reset);
    let view = wait_for(&runner, "reset", |v| v.status == Status::Ready && v.steps == 0);
    assert_eq!(view.parameters.iter().find(|p| p.name == "r1").unwrap().value, 0.0, "Reset returns to the file's values");
}
