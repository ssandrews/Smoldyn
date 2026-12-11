//! Declarations of the Libsmoldyn functions that the GUI uses, from
//! `source/Smoldyn/libsmoldyn.h`. C enums are `int`, so they are declared as
//! `c_int` constants with the values in `smoldyn.h` and `libsmoldyn.h`.

#![allow(dead_code)]

use std::ffi::{c_char, c_double, c_int, c_void};

/// `simptr`: an opaque pointer to Smoldyn's simulation structure.
pub type SimPtr = *mut c_void;

/// `void (*)(simptr sim, int importance, const char *message, void *userdata)`
pub type LogCallback = unsafe extern "C" fn(SimPtr, c_int, *const c_char, *mut c_void);

// enum ErrorCode
pub const EC_OK: c_int = 0;
pub const EC_NOTIFY: c_int = -1;
pub const EC_WARNING: c_int = -2;
pub const EC_NONEXIST: c_int = -3;
pub const EC_ALL: c_int = -4;
pub const EC_MISSING: c_int = -5;
pub const EC_BOUNDS: c_int = -6;
pub const EC_SYNTAX: c_int = -7;
pub const EC_ERROR: c_int = -8;
pub const EC_MEMORY: c_int = -9;
pub const EC_BUG: c_int = -10;
pub const EC_SAME: c_int = -11;
pub const EC_WILDCARD: c_int = -12;

// enum MolecState
pub const MS_SOLN: c_int = 0;
pub const MS_FRONT: c_int = 1;
pub const MS_BACK: c_int = 2;
pub const MS_UP: c_int = 3;
pub const MS_DOWN: c_int = 4;
pub const MS_BSOLN: c_int = 5;
pub const MS_ALL: c_int = 6;

/// Length of Smoldyn's long strings, `STRCHARLONG`, which bounds error messages.
pub const STRCHARLONG: usize = 4096;

unsafe extern "C" {
    pub fn smolGetVersion() -> c_double;

    pub fn smolSetLogCallback(callback: Option<LogCallback>, userdata: *mut c_void);
    pub fn smolSetDebugMode(debugmode: c_int);
    pub fn smolGetError(errorfunction: *mut c_char, errorstring: *mut c_char, clearerror: c_int) -> c_int;
    pub fn smolClearError();

    pub fn smolPrepareSimFromFile(filepath: *const c_char, filename: *const c_char, flags: *const c_char) -> SimPtr;
    pub fn smolFreeSim(sim: SimPtr) -> c_int;
    pub fn smolRunTimeStep(sim: SimPtr) -> c_int;
    pub fn smolOpenOutputFiles(sim: SimPtr, overwrite: c_int) -> c_int;

    pub fn smolGetDimension(sim: SimPtr) -> c_int;
    pub fn smolGetSimTimes(
        sim: SimPtr,
        timestart: *mut c_double,
        timestop: *mut c_double,
        timestep: *mut c_double,
        timenow: *mut c_double,
    ) -> c_int;
    pub fn smolGetBoundaries(sim: SimPtr, lowbounds: *mut c_double, highbounds: *mut c_double, types: *mut c_char) -> c_int;

    pub fn smolGetSpeciesCount(sim: SimPtr) -> c_int;
    pub fn smolGetSpeciesName(sim: SimPtr, speciesindex: c_int, species: *mut c_char);
    pub fn smolGetMoleculeCount(sim: SimPtr, species: *const c_char, state: c_int) -> c_int;
}
