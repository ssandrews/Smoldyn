//! Runs a simulation on a background thread so the window stays responsive.
//!
//! The window sends [`Command`]s; the thread owns the [`Sim`], runs time steps
//! while the simulation is running, and publishes a [`View`] of its state and
//! Smoldyn's log lines about 30 times a second.

use crate::history::History;
use crate::scene::{Molecules, Scene};
use crate::sim::{LogAssembler, LogLine, MoleculeBuffer, OutputFile, Param, ParamKind, Sim, StepResult, set_log_sink};
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// How long to run time steps between updates of the window.
const FRAME: Duration = Duration::from_millis(33);
/// The most log lines kept; older ones are dropped.
pub const MAX_LOG_LINES: usize = 20_000;

/// Requests from the window to the simulation thread.
#[derive(Clone, Debug)]
pub enum Command {
    /// Load a configuration file, replacing any current simulation.
    Load(PathBuf),
    /// Reload the current file, which starts the simulation over.
    Reset,
    /// Run time steps until paused or finished.
    Run,
    /// Stop running after the current time step.
    Pause,
    /// Run exactly one time step, pausing first if running.
    Step,
    /// Change a parameter from the next time step on.
    SetParameter { kind: ParamKind, name: String, value: f64 },
    /// Limit running to this many time steps per second of real time, so
    /// the simulation can be watched; `None` runs at full speed.
    SetSpeed(Option<f64>),
}

/// The state of the simulation.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Status {
    /// No file is loaded.
    #[default]
    Empty,
    /// The file is being read.
    Loading,
    /// Loaded and at its start time.
    Ready,
    Running,
    Paused,
    /// Reached the stop time or stopped by a runtime command, with Smoldyn's message.
    Finished(String),
    /// Loading or running failed, with Smoldyn's message.
    Failed(String),
}

impl Status {
    /// Whether Run and Step can do anything.
    pub fn can_step(&self) -> bool { matches!(self, Status::Ready | Status::Running | Status::Paused) }
}

/// A copy of the simulation's state for drawing. The scene and molecules are
/// shared, not copied, so cloning a view is cheap.
#[derive(Clone, Debug, Default)]
pub struct View {
    pub path: Option<PathBuf>,
    pub status: Status,
    pub dimension: usize,
    pub low: Vec<f64>,
    pub high: Vec<f64>,
    pub start: f64,
    pub stop: f64,
    pub dt: f64,
    pub time: f64,
    /// Time steps run since loading.
    pub steps: u64,
    /// Recent simulation speed, in time steps per second of real time.
    pub steps_per_second: f64,
    /// Each species and its number of molecules, in all states.
    pub species: Vec<(String, i64)>,
    /// The state most molecules of each species are in, as an index into
    /// [`crate::scene::STATES`].
    pub usual_states: Vec<u8>,
    /// The files the simulation writes, read when the file is loaded. They
    /// are opened, and any existing ones replaced, at the first time step.
    pub output_files: Vec<OutputFile>,
    /// The parameters that can be changed while running, read when the file
    /// is loaded and updated as they are changed.
    pub parameters: Vec<Param>,
    /// What the view draws, read when the file is loaded.
    pub scene: Option<Arc<Scene>>,
    /// The molecules at `time`.
    pub molecules: Arc<Molecules>,
}

impl View {
    /// Fraction of the simulated time that has run, from 0 to 1.
    pub fn progress(&self) -> f32 {
        let span = self.stop - self.start;
        if span > 0.0 { ((self.time - self.start) / span).clamp(0.0, 1.0) as f32 } else { 0.0 }
    }
}

#[derive(Default)]
struct Shared {
    view: View,
    log: Vec<LogLine>,
}

/// Handle to the simulation thread. Dropping it stops the thread.
pub struct Runner {
    commands: Option<Sender<Command>>,
    shared: Arc<Mutex<Shared>>,
    history: Arc<Mutex<History>>,
    thread: Option<JoinHandle<()>>,
}

impl Runner {
    /// Starts the simulation thread. `repaint` is called whenever there is
    /// something new to show.
    pub fn start(repaint: impl Fn() + Send + Sync + 'static) -> Runner {
        let shared = Arc::new(Mutex::new(Shared::default()));
        let repaint: Arc<dyn Fn() + Send + Sync> = Arc::new(repaint);

        let mut assembler = LogAssembler::default();
        let log_shared = shared.clone();
        let log_repaint = repaint.clone();
        set_log_sink(move |importance, text| {
            let lines = assembler.push(importance, text);
            if !lines.is_empty() {
                lock(&log_shared).log.extend(lines);
                log_repaint();
            }
        });

        let history = Arc::new(Mutex::new(History::default()));
        let (tx, rx) = mpsc::channel();
        let worker = Worker {
            shared: shared.clone(),
            history: history.clone(),
            loads: 0,
            repaint,
            sim: None,
            view: View::default(),
            files_open: false,
            buffer: MoleculeBuffer::default(),
            speed: None,
            next_step: Instant::now(),
            rate_since: Instant::now(),
            rate_steps: 0,
        };
        let thread = std::thread::Builder::new()
            .name("smoldyn".into())
            .spawn(move || worker.run(rx))
            .expect("start the simulation thread");
        Runner { commands: Some(tx), shared, history, thread: Some(thread) }
    }

    /// Sends a command to the simulation thread.
    pub fn send(&self, command: Command) {
        if let Some(tx) = &self.commands {
            let _ = tx.send(command);
        }
    }

    /// Returns the latest state of the simulation.
    pub fn view(&self) -> View { lock(&self.shared).view.clone() }

    /// Removes and returns the log lines written since the last call.
    pub fn take_log(&self) -> Vec<LogLine> { std::mem::take(&mut lock(&self.shared).log) }

    /// The molecule counts recorded since the file was loaded. Hold the lock
    /// briefly: the simulation thread waits for it to record.
    pub fn history(&self) -> std::sync::MutexGuard<'_, History> { self.history.lock().unwrap_or_else(|e| e.into_inner()) }
}

impl Drop for Runner {
    fn drop(&mut self) {
        self.commands = None; // the thread ends when the channel closes
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn lock(shared: &Mutex<Shared>) -> std::sync::MutexGuard<'_, Shared> { shared.lock().unwrap_or_else(|e| e.into_inner()) }

struct Worker {
    shared: Arc<Mutex<Shared>>,
    history: Arc<Mutex<History>>,
    /// Number of loads, which identifies each history.
    loads: u64,
    repaint: Arc<dyn Fn() + Send + Sync>,
    sim: Option<Sim>,
    view: View,
    files_open: bool,
    buffer: MoleculeBuffer,
    /// Most time steps per second while running; `None` is full speed.
    speed: Option<f64>,
    /// When the next time step is due, under a speed limit.
    next_step: Instant,
    /// Start of the period over which the speed is measured.
    rate_since: Instant,
    /// Time steps run since `rate_since`.
    rate_steps: u64,
}

/// The shortest period over which the speed shown is measured, so that slow
/// runs, with a step or two per frame, show a steady number.
const RATE_PERIOD: Duration = Duration::from_millis(500);

impl Worker {
    fn run(mut self, commands: Receiver<Command>) {
        loop {
            let running = self.view.status == Status::Running;
            // wait for a command while idle; while running, take all waiting
            // commands between frames, waiting for them until the next step is due
            if running {
                let wait = self.next_step.saturating_duration_since(Instant::now());
                if !wait.is_zero() {
                    match commands.recv_timeout(wait) {
                        Ok(c) => self.handle(c),
                        Err(RecvTimeoutError::Timeout) => {}
                        Err(RecvTimeoutError::Disconnected) => return self.stop(),
                    }
                }
                loop {
                    match commands.try_recv() {
                        Ok(c) => self.handle(c),
                        Err(mpsc::TryRecvError::Empty) => break,
                        Err(mpsc::TryRecvError::Disconnected) => return self.stop(),
                    }
                }
            } else {
                match commands.recv_timeout(Duration::from_secs(3600)) {
                    Ok(c) => self.handle(c),
                    Err(RecvTimeoutError::Timeout) => continue,
                    Err(RecvTimeoutError::Disconnected) => break,
                }
            }
            if self.view.status == Status::Running && Instant::now() >= self.next_step {
                self.run_frame();
            }
        }
        self.stop();
    }

    fn stop(&mut self) {
        self.sim = None; // free the simulation on this thread, which used it
    }

    fn handle(&mut self, command: Command) {
        match command {
            Command::Load(path) => self.load(path),
            Command::Reset => {
                if let Some(path) = self.view.path.clone() {
                    self.load(path);
                }
            }
            Command::Run => {
                if self.view.status.can_step() {
                    self.view.status = Status::Running;
                    self.next_step = Instant::now();
                    self.restart_rate();
                    self.publish();
                }
            }
            Command::SetSpeed(speed) => {
                self.speed = speed.filter(|s| *s > 0.0 && s.is_finite());
                self.next_step = Instant::now();
                self.restart_rate();
            }
            Command::Pause => {
                if self.view.status == Status::Running {
                    self.view.status = Status::Paused;
                    self.publish();
                }
            }
            Command::SetParameter { kind, name, value } => self.set_parameter(kind, &name, value),
            Command::Step => {
                if self.view.status.can_step() {
                    self.view.status = Status::Paused;
                    let start = Instant::now();
                    self.step();
                    self.view.steps_per_second = 1.0 / start.elapsed().as_secs_f64().max(1e-9);
                    self.publish();
                }
            }
        }
    }

    fn load(&mut self, path: PathBuf) {
        self.sim = None; // frees the old simulation and closes its files first
        self.files_open = false;
        self.view = View { path: Some(path.clone()), status: Status::Loading, ..View::default() };
        self.publish();
        self.loads += 1;
        match Sim::load(&path) {
            Ok(sim) => {
                *self.history.lock().unwrap_or_else(|e| e.into_inner()) = History::new(self.loads, sim.species());
                self.sim = Some(sim);
                self.record();
                self.view.status = Status::Ready;
            }
            Err(message) => {
                *self.history.lock().unwrap_or_else(|e| e.into_inner()) = History::new(self.loads, Vec::new());
                self.view.status = Status::Failed(message);
            }
        }
        self.publish();
    }

    fn set_parameter(&mut self, kind: ParamKind, name: &str, value: f64) {
        let Some(sim) = self.sim.as_mut() else { return };
        let what = match kind {
            ParamKind::Diffusion => format!("diffusion coefficient of {name}"),
            ParamKind::Rate(_) => format!("rate of reaction {name}"),
        };
        let line = match sim.set_parameter(kind, name, value) {
            Ok(()) => {
                if let Some(p) = self.view.parameters.iter_mut().find(|p| p.kind == kind && p.name == name) {
                    p.value = value;
                }
                LogLine { importance: 2, text: format!("Changed the {what} to {} at time {}", crate::app::number(value), crate::app::number(sim.times().now)) }
            }
            Err(message) => LogLine { importance: 6, text: format!("Could not change the {what}: {message}") },
        };
        lock(&self.shared).log.push(line);
        self.publish();
    }

    /// Runs time steps for one frame, or those that are due under a speed
    /// limit, then publishes.
    fn run_frame(&mut self) {
        let start = Instant::now();
        let interval = self.speed.map(|s| Duration::from_secs_f64(1.0 / s));
        while self.view.status == Status::Running && start.elapsed() < FRAME {
            if let Some(interval) = interval {
                if Instant::now() < self.next_step {
                    break;
                }
                self.next_step += interval;
            }
            self.step();
            self.rate_steps += 1;
        }
        if interval.is_some() && self.next_step + FRAME < Instant::now() {
            self.next_step = Instant::now(); // slower than the limit: don't rush to catch up later
        }
        let elapsed = self.rate_since.elapsed();
        if elapsed >= RATE_PERIOD {
            self.view.steps_per_second = self.rate_steps as f64 / elapsed.as_secs_f64().max(1e-9);
            self.rate_since = Instant::now();
            self.rate_steps = 0;
        } else if self.view.steps_per_second == 0.0 {
            // a first estimate: one frame is too short to measure a limited speed
            self.view.steps_per_second = self.speed.unwrap_or(self.rate_steps as f64 / elapsed.as_secs_f64().max(1e-9));
        }
        self.publish();
    }

    /// Starts measuring the speed again, as when running starts or the limit changes.
    fn restart_rate(&mut self) {
        self.rate_since = Instant::now();
        self.rate_steps = 0;
        self.view.steps_per_second = 0.0;
    }

    /// Runs one time step and updates the status. At the end, or on failure,
    /// the simulation is freed, which closes its output files; the view keeps
    /// its last state.
    fn step(&mut self) {
        let Some(sim) = self.sim.as_mut() else { return };
        if !self.files_open {
            if let Err(message) = sim.open_output_files() {
                self.fail(message);
                return;
            }
            self.files_open = true;
        }
        match sim.step() {
            StepResult::Continue => {
                self.view.steps += 1;
                let wanted = self.history.lock().unwrap_or_else(|e| e.into_inner()).wants(self.view.steps);
                if wanted {
                    self.record();
                }
            }
            StepResult::Finished(message) => {
                self.view.steps += 1;
                self.record();
                self.read_state();
                self.view.status = Status::Finished(message);
                self.sim = None;
            }
            StepResult::Failed(message) => self.fail(message),
        }
    }

    /// Adds the current molecule counts to the history.
    fn record(&mut self) {
        let Some(sim) = self.sim.as_ref() else { return };
        let counts = sim.counts();
        let time = sim.times().now;
        self.history.lock().unwrap_or_else(|e| e.into_inner()).push(time, &counts, || sim.species());
    }

    fn fail(&mut self, message: String) {
        self.record();
        self.read_state();
        self.view.status = Status::Failed(message);
        self.sim = None;
    }

    /// Copies the simulation's state into the view.
    fn read_state(&mut self) {
        let Some(sim) = self.sim.as_ref() else { return };
        let times = sim.times();
        self.view.start = times.start;
        self.view.stop = times.stop;
        self.view.dt = times.step;
        self.view.time = times.now;
        if self.view.scene.is_none() {
            self.view.dimension = sim.dimension();
            (self.view.low, self.view.high) = sim.boundaries();
            self.view.scene = Some(Arc::new(sim.scene()));
            self.view.output_files = sim.output_files();
            self.view.parameters = sim.parameters();
        }
        let molecules = sim.molecules(&mut self.buffer);
        if let Some(scene) = &self.view.scene {
            let counts = molecules.counts(scene.species.len());
            self.view.species = scene.species.iter().cloned().zip(counts).collect();
            self.view.usual_states = molecules.usual_states(scene.species.len());
        }
        self.view.molecules = Arc::new(molecules);
    }

    /// Sends the view to the window.
    fn publish(&mut self) {
        self.read_state();
        {
            let mut shared = lock(&self.shared);
            shared.view = self.view.clone();
            let excess = shared.log.len().saturating_sub(MAX_LOG_LINES);
            shared.log.drain(..excess);
        }
        (self.repaint)();
    }
}
