//! A safe wrapper around one Smoldyn simulation, and Smoldyn's log output.
//!
//! Libsmoldyn keeps global state, including the random number generator, the
//! last error and the logging callback, so only one [`Sim`] can exist at a
//! time; [`Sim::load`] refuses to load a second one.

use crate::ffi;
use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::path::Path;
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
    /// any existing files, as the command-line program does before running.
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
