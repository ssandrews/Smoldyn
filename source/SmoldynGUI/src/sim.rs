//! A safe wrapper around one Smoldyn simulation, and Smoldyn's log output.
//!
//! Libsmoldyn keeps global state, including the random number generator, the
//! last error and the logging callback, so only one [`Sim`] can exist at a
//! time; [`Sim::load`] refuses to load a second one.

use crate::ffi;
use crate::scene::{FaceStyle, Filament, FilamentStyle, MoleculeStyle, Method, Molecules, Panel, Scene, Shape, Surface};
use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

/// Flags for loading: "t" for text only, so Smoldyn never opens its own OpenGL
/// window, and "s" so it doesn't also print to standard output; the GUI gets
/// every message through the logging callback.
const LOAD_FLAGS: &str = "ts";

static SIM_OPEN: AtomicBool = AtomicBool::new(false);

/// One line of Smoldyn output, with Smoldyn's importance, from 0 (debugging)
/// to 10 (unrecoverable error); see `simLog` in the Smoldyn code documentation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LogLine {
    pub importance: i32,
    pub text: String,
}

impl LogLine {
    /// Debugging and verbose output, which Smoldyn hides unless asked.
    pub fn is_detail(&self) -> bool { self.importance < 2 }
    /// Warnings and minor errors.
    pub fn is_warning(&self) -> bool { (5..8).contains(&self.importance) }
    /// Errors that are always shown.
    pub fn is_error(&self) -> bool { self.importance >= 8 }
}

/// Joins Smoldyn's log messages into lines. Smoldyn sometimes writes one line
/// with several calls, such as " wall 0:" and then ", transparent\n".
#[derive(Default)]
pub struct LogAssembler {
    pending: String,
    importance: i32,
}

impl LogAssembler {
    /// Adds a message and returns the lines it completes. A line takes the
    /// highest importance of its pieces.
    pub fn push(&mut self, importance: i32, text: &str) -> Vec<LogLine> {
        let mut lines = Vec::new();
        for piece in text.split_inclusive('\n') {
            if self.pending.is_empty() {
                self.importance = importance;
            } else {
                self.importance = self.importance.max(importance);
            }
            self.pending.push_str(piece);
            if piece.ends_with('\n') {
                let line = std::mem::take(&mut self.pending);
                lines.push(LogLine { importance: self.importance, text: line.trim_end_matches(['\n', '\r']).to_string() });
            }
        }
        lines
    }

    /// Returns any unfinished line.
    pub fn flush(&mut self) -> Option<LogLine> {
        if self.pending.is_empty() {
            return None;
        }
        let text = std::mem::take(&mut self.pending);
        Some(LogLine { importance: self.importance, text })
    }
}

type Sink = Box<dyn FnMut(i32, &str) + Send>;
static SINK: Mutex<Option<Sink>> = Mutex::new(None);

unsafe extern "C" fn log_callback(_sim: ffi::SimPtr, importance: c_int, message: *const c_char, _userdata: *mut c_void) {
    if message.is_null() {
        return;
    }
    // SAFETY: Smoldyn passes a NUL-terminated message that lives for the call.
    let text = unsafe { CStr::from_ptr(message) }.to_string_lossy();
    // never panic here: unwinding out of an extern "C" function aborts
    if let Ok(mut sink) = SINK.lock()
        && let Some(sink) = sink.as_mut()
    {
        sink(importance, &text);
    }
}

/// Sends all of Smoldyn's log messages to `sink`, replacing any earlier sink.
/// The sink is called on the thread that called into Smoldyn, so it must not
/// call into Smoldyn itself.
pub fn set_log_sink(sink: impl FnMut(i32, &str) + Send + 'static) {
    *SINK.lock().unwrap_or_else(|e| e.into_inner()) = Some(Box::new(sink));
    // SAFETY: the callback is a valid function for the life of the program.
    unsafe {
        ffi::smolSetDebugMode(0); // errors are reported through the log and smolGetError
        ffi::smolSetLogCallback(Some(log_callback), std::ptr::null_mut());
    }
}

/// Returns Libsmoldyn's version number.
pub fn version() -> f64 {
    // SAFETY: no arguments, no state.
    unsafe { ffi::smolGetVersion() }
}

/// Simulation times, in simulation units.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Times {
    pub start: f64,
    pub stop: f64,
    pub step: f64,
    pub now: f64,
}

/// A file that the simulation writes, from the configuration file's
/// `output_files` or `append_files` statements.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OutputFile {
    /// The path Smoldyn opens, with the configuration file's folder, any
    /// `output_root`, and any suffix number.
    pub path: PathBuf,
    /// Whether the simulation adds to the file rather than replacing it.
    pub append: bool,
}

/// A model parameter that can be changed while the simulation runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ParamKind {
    /// The diffusion coefficient of a species in solution.
    Diffusion,
    /// The rate constant of a reaction of the given order (0, 1 or 2).
    Rate(u8),
}

/// A parameter's current value and its value in the configuration file.
#[derive(Clone, Debug, PartialEq)]
pub struct Param {
    pub kind: ParamKind,
    /// Species name for [`ParamKind::Diffusion`], reaction name for [`ParamKind::Rate`].
    pub name: String,
    pub value: f64,
    /// The value when the file was loaded.
    pub initial: f64,
}

/// What happened in one time step.
#[derive(Clone, Debug, PartialEq)]
pub enum StepResult {
    /// The step ran and the simulation can continue.
    Continue,
    /// The step ran and the simulation is over: it reached its stop time, or a
    /// runtime command stopped it. Holds Smoldyn's message.
    Finished(String),
    /// The simulation failed. Holds Smoldyn's message.
    Failed(String),
}

/// One loaded Smoldyn simulation. Dropping it frees the simulation and closes
/// its output files.
pub struct Sim {
    ptr: ffi::SimPtr,
}

// SAFETY: a Sim owns its simulation exclusively, and only one exists at a time,
// so it can move to another thread; it is not shared between threads.
unsafe impl Send for Sim {}

impl Sim {
    /// Loads and prepares the configuration file at `path`, without graphics.
    pub fn load(path: &Path) -> Result<Sim, String> {
        if SIM_OPEN.swap(true, Ordering::SeqCst) {
            return Err("Another simulation is already open.".into());
        }
        let result = Self::load_inner(path);
        if result.is_err() {
            SIM_OPEN.store(false, Ordering::SeqCst);
        }
        result
    }

    fn load_inner(path: &Path) -> Result<Sim, String> {
        let name = path.file_name().and_then(|n| n.to_str()).ok_or_else(|| format!("Not a file name: {}", path.display()))?;
        // Smoldyn joins the folder and name by concatenation, so the folder needs its separator
        let folder = match path.parent().and_then(|p| p.to_str()) {
            Some("") | None => String::new(),
            Some(dir) => format!("{dir}{}", std::path::MAIN_SEPARATOR),
        };
        let folder = CString::new(folder).map_err(|_| "The folder name contains a NUL character.".to_string())?;
        let name = CString::new(name).map_err(|_| "The file name contains a NUL character.".to_string())?;
        let flags = CString::new(LOAD_FLAGS).unwrap();
        // SAFETY: valid NUL-terminated strings that outlive the call.
        let ptr = unsafe {
            ffi::smolClearError();
            ffi::smolPrepareSimFromFile(folder.as_ptr(), name.as_ptr(), flags.as_ptr())
        };
        if ptr.is_null() {
            return Err(last_error().unwrap_or_else(|| "Smoldyn could not load the file.".into()));
        }
        Ok(Sim { ptr })
    }

    /// Opens the output files that the configuration file names, replacing
    /// any existing files. The command-line program asks first; the window
    /// asks before calling this (see [`Sim::output_files`]).
    pub fn open_output_files(&mut self) -> Result<(), String> {
        // SAFETY: self.ptr is a live simulation.
        let code = unsafe {
            ffi::smolClearError();
            ffi::smolOpenOutputFiles(self.ptr, 1)
        };
        if code < ffi::EC_WARNING {
            return Err(last_error().unwrap_or_else(|| "Smoldyn could not open the output files.".into()));
        }
        Ok(())
    }

    /// Runs one time step.
    pub fn step(&mut self) -> StepResult {
        // SAFETY: self.ptr is a live simulation.
        let code = unsafe {
            ffi::smolClearError(); // otherwise an old warning is returned again
            ffi::smolRunTimeStep(self.ptr)
        };
        match code {
            ffi::EC_NOTIFY => StepResult::Finished(last_error().unwrap_or_else(|| "Simulation complete".into())),
            c if c >= ffi::EC_WARNING => StepResult::Continue,
            _ => StepResult::Failed(last_error().unwrap_or_else(|| format!("Smoldyn error code {code}"))),
        }
    }

    /// Returns the number of spatial dimensions, from 1 to 3.
    pub fn dimension(&self) -> usize {
        // SAFETY: self.ptr is a live simulation.
        unsafe { ffi::smolGetDimension(self.ptr) }.max(0) as usize
    }

    /// Returns the start, stop and current times and the time step.
    pub fn times(&self) -> Times {
        let mut t = Times::default();
        // SAFETY: self.ptr is a live simulation; the pointers are valid.
        unsafe { ffi::smolGetSimTimes(self.ptr, &mut t.start, &mut t.stop, &mut t.step, &mut t.now) };
        t
    }

    /// Returns the low and high corners of the system.
    pub fn boundaries(&self) -> (Vec<f64>, Vec<f64>) {
        let dim = self.dimension();
        let (mut low, mut high) = (vec![0.0; dim], vec![0.0; dim]);
        // SAFETY: the arrays hold dim values each; types may be NULL.
        unsafe { ffi::smolGetBoundaries(self.ptr, low.as_mut_ptr(), high.as_mut_ptr(), std::ptr::null_mut()) };
        (low, high)
    }

    /// Returns the files the simulation writes, other than standard output
    /// and standard error.
    pub fn output_files(&self) -> Vec<OutputFile> {
        // SAFETY: self.ptr is a live simulation.
        let n = unsafe { ffi::smolGetOutputFileCount(self.ptr) }.max(0);
        (0..n)
            .filter_map(|i| {
                let mut buf = vec![0 as c_char; ffi::STRCHARLONG];
                let mut append: c_int = 0;
                // SAFETY: buf has the STRCHARLONG characters that smolGetOutputFileInfo needs.
                let code = unsafe { ffi::smolGetOutputFileInfo(self.ptr, i, buf.as_mut_ptr(), &mut append) };
                if code < ffi::EC_WARNING {
                    return None;
                }
                // SAFETY: Smoldyn wrote a NUL-terminated path.
                let path = unsafe { CStr::from_ptr(buf.as_ptr()) }.to_string_lossy().into_owned();
                (path != "stdout" && path != "stderr").then(|| OutputFile { path: PathBuf::from(path), append: append != 0 })
            })
            .collect()
    }

    /// Returns the number of molecules of each species, in all states, in
    /// Smoldyn's order.
    pub fn counts(&self) -> Vec<i64> {
        // SAFETY: self.ptr is a live simulation.
        let n = unsafe { ffi::smolGetSpeciesCount(self.ptr) }.max(0) as usize;
        let mut counts = vec![0 as c_int; n + 1];
        // SAFETY: counts has the smolGetSpeciesCount + 1 values it needs.
        let code = unsafe { ffi::smolGetMoleculeCounts(self.ptr, ffi::MS_ALL, counts.as_mut_ptr()) };
        if code < ffi::EC_WARNING {
            return vec![0; n];
        }
        counts[1..].iter().map(|&c| c as i64).collect()
    }

    /// Returns the parameters that can be changed while running: the
    /// diffusion coefficient of each species in solution, and the rate of
    /// each reaction that was given as a rate (not as a probability or
    /// binding radius). `initial` is set to the current value.
    pub fn parameters(&self) -> Vec<Param> {
        let mut params = Vec::new();
        for name in self.species() {
            let Ok(c_name) = CString::new(name.as_str()) else { continue };
            let mut difc = 0.0;
            // SAFETY: self.ptr is a live simulation and c_name a species name.
            let code = unsafe { ffi::smolGetSpeciesMobility(self.ptr, c_name.as_ptr(), ffi::MS_SOLN, &mut difc, std::ptr::null_mut(), std::ptr::null_mut()) };
            if code >= ffi::EC_WARNING {
                params.push(Param { kind: ParamKind::Diffusion, name, value: difc, initial: difc });
            }
        }
        for order in 0..3 {
            // SAFETY: self.ptr is a live simulation.
            let n = unsafe { ffi::smolGetReactionCount(self.ptr, order) }.max(0);
            for r in 0..n {
                let mut buf = vec![0 as c_char; ffi::STRCHARLONG];
                // SAFETY: buf is longer than any reaction name.
                if unsafe { ffi::smolGetReactionName(self.ptr, order, r, buf.as_mut_ptr()) }.is_null() {
                    continue;
                }
                let mut rate = -1.0;
                // SAFETY: Smoldyn wrote a NUL-terminated reaction name in buf.
                let code = unsafe { ffi::smolGetReactionRate(self.ptr, buf.as_ptr(), &mut rate) };
                if code >= ffi::EC_WARNING && rate >= 0.0 {
                    // SAFETY: as above.
                    let name = unsafe { CStr::from_ptr(buf.as_ptr()) }.to_string_lossy().into_owned();
                    params.push(Param { kind: ParamKind::Rate(order as u8), name, value: rate, initial: rate });
                }
            }
        }
        params
    }

    /// Changes a parameter; it takes effect at the next time step.
    pub fn set_parameter(&mut self, kind: ParamKind, name: &str, value: f64) -> Result<(), String> {
        if !(value >= 0.0 && value.is_finite()) {
            return Err(format!("{value} is not a valid value; it needs to be 0 or more."));
        }
        let c_name = CString::new(name).map_err(|_| "The name contains a NUL character.".to_string())?;
        // SAFETY: self.ptr is a live simulation and c_name a NUL-terminated name.
        let code = unsafe {
            ffi::smolClearError();
            match kind {
                ParamKind::Diffusion => ffi::smolSetSpeciesMobility(self.ptr, c_name.as_ptr(), ffi::MS_SOLN, value, std::ptr::null_mut(), std::ptr::null_mut()),
                ParamKind::Rate(_) => ffi::smolSetReactionRate(self.ptr, c_name.as_ptr(), value, 0),
            }
        };
        if code < ffi::EC_WARNING {
            return Err(last_error().unwrap_or_else(|| format!("Smoldyn could not change {name}.")));
        }
        Ok(())
    }

    /// Returns the species names, in Smoldyn's order.
    pub fn species(&self) -> Vec<String> {
        // SAFETY: self.ptr is a live simulation.
        let n = unsafe { ffi::smolGetSpeciesCount(self.ptr) }.max(0);
        (1..=n)
            .map(|i| {
                let mut buf = vec![0 as c_char; ffi::STRCHARLONG];
                // SAFETY: buf is longer than any species name.
                unsafe { ffi::smolGetSpeciesName(self.ptr, i, buf.as_mut_ptr()) };
                // SAFETY: Smoldyn wrote a NUL-terminated name.
                unsafe { CStr::from_ptr(buf.as_ptr()) }.to_string_lossy().into_owned()
            })
            .collect()
    }

    /// Reads what the view draws, other than the molecules.
    pub fn scene(&self) -> Scene {
        let dim = self.dimension().clamp(1, 3);
        let (low, high) = self.boundaries();
        let pad = |v: &[f64]| {
            let mut a = [0.0; 3];
            a[..v.len().min(3)].copy_from_slice(&v[..v.len().min(3)]);
            a
        };

        let mut method = vec![0 as c_char; ffi::STRCHAR];
        let (mut background, mut frame_color, mut frame_thickness) = ([1.0; 4], [0.0, 0.0, 0.0, 1.0], 2.0);
        // SAFETY: self.ptr is a live simulation; the buffers have the sizes Libsmoldyn documents.
        unsafe {
            ffi::smolGetGraphicsParams(self.ptr, method.as_mut_ptr(), std::ptr::null_mut(), std::ptr::null_mut());
            ffi::smolGetBackgroundStyle(self.ptr, background.as_mut_ptr());
            ffi::smolGetFrameStyle(self.ptr, &mut frame_thickness, frame_color.as_mut_ptr());
        }
        // SAFETY: Smoldyn wrote a NUL-terminated name.
        let method = Method::from_name(&unsafe { CStr::from_ptr(method.as_ptr()) }.to_string_lossy());

        let species = self.species();
        let styles = species
            .iter()
            .map(|name| {
                let name = CString::new(name.as_str()).unwrap_or_default();
                std::array::from_fn(|state| {
                    let (mut size, mut color) = (0.0, [0.0; 3]);
                    // SAFETY: color holds 3 values, as Libsmoldyn requires.
                    unsafe { ffi::smolGetMoleculeStyle(self.ptr, name.as_ptr(), state as c_int, &mut size, color.as_mut_ptr()) };
                    MoleculeStyle { size: size as f32, color: color.map(|c| c as f32) }
                })
            })
            .collect();

        Scene {
            dim,
            low: pad(&low),
            high: pad(&high),
            method,
            background: background.map(|c| c as f32),
            frame_thickness: frame_thickness as f32,
            frame_color: frame_color.map(|c| c as f32),
            species,
            styles,
            surfaces: self.surfaces(dim),
            filament_types: self.filament_types(),
        }
    }

    /// The filament types' names, in Smoldyn's order.
    fn filament_type_names(&self) -> Vec<CString> {
        // SAFETY: self.ptr is a live simulation.
        let n = unsafe { ffi::smolGetFilamentTypeCount(self.ptr) }.max(0);
        (0..n)
            .filter_map(|t| {
                let mut name = vec![0 as c_char; ffi::STRCHAR];
                // SAFETY: name holds STRCHAR characters, longer than any filament type name.
                if unsafe { ffi::smolGetFilamentTypeName(self.ptr, t, name.as_mut_ptr()) }.is_null() {
                    return None;
                }
                // SAFETY: Smoldyn wrote a NUL-terminated name.
                Some(unsafe { CStr::from_ptr(name.as_ptr()) }.to_owned())
            })
            .collect()
    }

    fn filament_types(&self) -> Vec<FilamentStyle> {
        self.filament_type_names()
            .into_iter()
            .map(|name| {
                let (mut mode, mut thickness, mut color) = (0, 1.0, [0.0, 0.0, 0.0, 1.0]);
                // SAFETY: color holds 4 values, as Libsmoldyn requires; shininess isn't wanted.
                unsafe { ffi::smolGetFilamentTypeStyle(self.ptr, name.as_ptr(), &mut mode, &mut thickness, color.as_mut_ptr(), std::ptr::null_mut()) };
                FilamentStyle {
                    name: name.to_string_lossy().into_owned(),
                    mode: (mode & (ffi::DM_VERT | ffi::DM_EDGE | ffi::DM_FACE)) as u8,
                    thickness: thickness as f32,
                    color: color.map(|c| c as f32),
                }
            })
            .collect()
    }

    /// Reads every filament's nodes. Filament types are numbered as in
    /// [`Scene::filament_types`].
    pub fn filaments(&self) -> Vec<Filament> {
        let dim = self.dimension().clamp(1, 3);
        let mut filaments = Vec::new();
        let mut buffer = Vec::new();
        for (kind, name) in self.filament_type_names().iter().enumerate() {
            // SAFETY: name is the type's NUL-terminated name.
            let count = unsafe { ffi::smolGetFilamentCount(self.ptr, name.as_ptr()) }.max(0);
            for f in 0..count {
                // SAFETY: NULL nodes only asks for the number of nodes.
                let n = unsafe { ffi::smolGetFilamentNodes(self.ptr, name.as_ptr(), f, std::ptr::null_mut(), 0) };
                if n <= 0 {
                    continue;
                }
                buffer.resize(n as usize * dim, 0.0);
                // SAFETY: buffer holds n nodes of dim values.
                let n = unsafe { ffi::smolGetFilamentNodes(self.ptr, name.as_ptr(), f, buffer.as_mut_ptr(), n) }.max(0) as usize;
                let nodes = buffer[..n * dim]
                    .chunks(dim)
                    .map(|c| {
                        let mut p = [0.0; 3];
                        for (d, &x) in c.iter().enumerate() {
                            p[d] = x as f32;
                        }
                        p
                    })
                    .collect();
                filaments.push(Filament { kind, nodes });
            }
        }
        filaments
    }

    fn surfaces(&self, dim: usize) -> Vec<Surface> {
        // SAFETY: self.ptr is a live simulation.
        let n = unsafe { ffi::smolGetSurfaceCount(self.ptr) }.max(0);
        (0..n)
            .filter_map(|s| {
                let mut name = vec![0 as c_char; ffi::STRCHAR];
                // SAFETY: name holds STRCHAR characters, longer than any surface name.
                if unsafe { ffi::smolGetSurfaceName(self.ptr, s, name.as_mut_ptr()) }.is_null() {
                    return None;
                }
                // SAFETY: Smoldyn wrote a NUL-terminated name.
                let name_text = unsafe { CStr::from_ptr(name.as_ptr()) }.to_string_lossy().into_owned();
                let name = name.as_ptr();

                let mut thickness = 1.0;
                let mut face = |which| {
                    let (mut mode, mut color) = (0, [0.0; 4]);
                    // SAFETY: color holds 4 values, as Libsmoldyn requires.
                    unsafe { ffi::smolGetSurfaceStyle(self.ptr, name, which, &mut mode, &mut thickness, color.as_mut_ptr()) };
                    FaceStyle { mode: (mode & (ffi::DM_VERT | ffi::DM_EDGE | ffi::DM_FACE)) as u8, color: color.map(|c| c as f32) }
                };
                let (front, back) = (face(ffi::PF_FRONT), face(ffi::PF_BACK));

                let mut panels = Vec::new();
                for (ps, shape) in Shape::ALL.into_iter().enumerate() {
                    let ps = ps as c_int;
                    // SAFETY: name is the surface's NUL-terminated name.
                    let count = unsafe { ffi::smolGetPanelCount(self.ptr, name, ps) }.max(0);
                    for p in 0..count {
                        let (mut points, mut front) = ([0.0; 8 * 3], [0.0; 3]);
                        // SAFETY: points has room for 8 points of up to 3 values, front for 3 values.
                        let npts = unsafe { ffi::smolGetPanelParams(self.ptr, name, ps, p, points.as_mut_ptr(), front.as_mut_ptr()) };
                        if npts < 0 {
                            continue;
                        }
                        let points = (0..npts as usize)
                            .map(|i| {
                                let mut pt = [0.0; 3];
                                pt[..dim].copy_from_slice(&points[i * dim..(i + 1) * dim]);
                                pt
                            })
                            .collect();
                        panels.push(Panel { shape, points, front });
                    }
                }
                Some(Surface { name: name_text, front, back, thickness: thickness as f32, panels })
            })
            .collect()
    }

    /// Reads the species, state and position of every molecule into `into`,
    /// reusing its memory.
    pub fn molecules(&self, into: &mut MoleculeBuffer) -> Molecules {
        let dim = self.dimension().clamp(1, 3);
        loop {
            let capacity = into.species.len();
            // SAFETY: each array holds `capacity` molecules; NULL species means all.
            let total = unsafe {
                ffi::smolGetMolecules(
                    self.ptr,
                    std::ptr::null(),
                    ffi::MS_ALL,
                    into.species.as_mut_ptr(),
                    into.states.as_mut_ptr(),
                    into.positions.as_mut_ptr(),
                    capacity as c_int,
                )
            };
            let total = total.max(0) as usize;
            if total <= capacity {
                return Molecules {
                    dim,
                    species: into.species[..total].iter().map(|&s| s.max(0) as u32).collect(),
                    states: into.states[..total].iter().map(|&s| s.clamp(0, ffi::MS_MAX - 1) as u8).collect(),
                    positions: into.positions[..total * dim].iter().map(|&x| x as f32).collect(),
                    filaments: self.filaments(),
                };
            }
            let capacity = total + total / 4 + 16; // room to grow before the next call
            into.species.resize(capacity, 0);
            into.states.resize(capacity, 0);
            into.positions.resize(capacity * 3, 0.0);
        }
    }

    /// Returns the number of molecules of `species` in all states.
    pub fn molecule_count(&self, species: &str) -> i64 {
        let Ok(name) = CString::new(species) else { return 0 };
        // SAFETY: self.ptr is a live simulation; name is NUL-terminated.
        let n = unsafe { ffi::smolGetMoleculeCount(self.ptr, name.as_ptr(), ffi::MS_ALL) };
        n.max(0) as i64
    }
}

impl Drop for Sim {
    fn drop(&mut self) {
        // SAFETY: self.ptr is a live simulation, freed exactly once.
        unsafe { ffi::smolFreeSim(self.ptr) };
        SIM_OPEN.store(false, Ordering::SeqCst);
    }
}

/// Memory reused between calls to [`Sim::molecules`].
#[derive(Default)]
pub struct MoleculeBuffer {
    species: Vec<c_int>,
    states: Vec<c_int>,
    positions: Vec<f64>,
}

/// Returns and clears Libsmoldyn's last error message, if there is one.
fn last_error() -> Option<String> {
    let mut function = vec![0 as c_char; ffi::STRCHARLONG];
    let mut message = vec![0 as c_char; ffi::STRCHARLONG];
    // SAFETY: both buffers hold STRCHARLONG characters, Smoldyn's maximum.
    unsafe { ffi::smolGetError(function.as_mut_ptr(), message.as_mut_ptr(), 1) };
    // SAFETY: Smoldyn wrote NUL-terminated strings.
    let message = unsafe { CStr::from_ptr(message.as_ptr()) }.to_string_lossy().trim().to_string();
    (!message.is_empty()).then_some(message)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn assembler_joins_pieces_and_splits_lines() {
        let mut a = LogAssembler::default();
        assert!(a.push(2, " wall 0:").is_empty());
        let lines = a.push(5, ", transparent\nnext\nlast");
        assert_eq!(lines, vec![
            LogLine { importance: 5, text: " wall 0:, transparent".into() },
            LogLine { importance: 5, text: "next".into() },
        ]);
        assert_eq!(a.flush(), Some(LogLine { importance: 5, text: "last".into() }));
        assert_eq!(a.flush(), None);
    }

    #[test]
    fn assembler_keeps_empty_lines() {
        let mut a = LogAssembler::default();
        let lines = a.push(2, "\nA\n");
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0].text, "");
        assert_eq!(lines[1].text, "A");
    }
}
