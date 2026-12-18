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
/// Number of molecule states, `MSMAX`.
pub const MS_MAX: c_int = 6;

// enum PanelShape
pub const PS_RECT: c_int = 0;
pub const PS_TRI: c_int = 1;
pub const PS_SPH: c_int = 2;
pub const PS_CYL: c_int = 3;
pub const PS_HEMI: c_int = 4;
pub const PS_DISK: c_int = 5;
/// Number of panel shapes, `PSMAX`.
pub const PS_MAX: c_int = 6;

// enum PanelFace
pub const PF_FRONT: c_int = 0;
pub const PF_BACK: c_int = 1;

// enum DrawMode: bit flags
pub const DM_VERT: c_int = 1;
pub const DM_EDGE: c_int = 2;
pub const DM_FACE: c_int = 4;

/// Length of Smoldyn's short strings, `STRCHAR`, which bounds names.
pub const STRCHAR: usize = 256;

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
    pub fn smolGetOutputFileCount(sim: SimPtr) -> c_int;
    pub fn smolGetOutputFileInfo(sim: SimPtr, fileindex: c_int, path: *mut c_char, append: *mut c_int) -> c_int;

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
    pub fn smolGetSpeciesMobility(
        sim: SimPtr,
        species: *const c_char,
        state: c_int,
        difc: *mut c_double,
        drift: *mut c_double,
        difmatrix: *mut c_double,
    ) -> c_int;
    pub fn smolSetSpeciesMobility(
        sim: SimPtr,
        species: *const c_char,
        state: c_int,
        difc: c_double,
        drift: *mut c_double,
        difmatrix: *mut c_double,
    ) -> c_int;
    pub fn smolGetReactionCount(sim: SimPtr, order: c_int) -> c_int;
    pub fn smolGetReactionName(sim: SimPtr, order: c_int, reactionindex: c_int, reaction: *mut c_char) -> *mut c_char;
    pub fn smolGetReactionRate(sim: SimPtr, reaction: *const c_char, rate: *mut c_double) -> c_int;
    pub fn smolSetReactionRate(sim: SimPtr, reaction: *const c_char, rate: c_double, isinternal: c_int) -> c_int;
    pub fn smolGetMoleculeCounts(sim: SimPtr, state: c_int, counts: *mut c_int) -> c_int;
    pub fn smolGetSpeciesName(sim: SimPtr, speciesindex: c_int, species: *mut c_char);
    pub fn smolGetMoleculeCount(sim: SimPtr, species: *const c_char, state: c_int) -> c_int;
    pub fn smolGetMoleculeStyle(sim: SimPtr, species: *const c_char, state: c_int, size: *mut c_double, color: *mut c_double) -> c_int;
    pub fn smolGetMolecules(
        sim: SimPtr,
        species: *const c_char,
        state: c_int,
        speciesindices: *mut c_int,
        states: *mut c_int,
        positions: *mut c_double,
        maxmolecules: c_int,
    ) -> c_int;

    pub fn smolGetGraphicsParams(sim: SimPtr, method: *mut c_char, timesteps: *mut c_int, delay: *mut c_int) -> c_int;
    pub fn smolGetBackgroundStyle(sim: SimPtr, color: *mut c_double) -> c_int;
    pub fn smolGetFrameStyle(sim: SimPtr, thickness: *mut c_double, color: *mut c_double) -> c_int;

    pub fn smolGetSurfaceCount(sim: SimPtr) -> c_int;
    pub fn smolGetSurfaceName(sim: SimPtr, surfaceindex: c_int, surface: *mut c_char) -> *mut c_char;
    pub fn smolGetSurfaceStyle(
        sim: SimPtr,
        surface: *const c_char,
        face: c_int,
        mode: *mut c_int,
        thickness: *mut c_double,
        color: *mut c_double,
    ) -> c_int;
    pub fn smolGetPanelCount(sim: SimPtr, surface: *const c_char, panelshape: c_int) -> c_int;

    pub fn smolGetFilamentTypeCount(sim: SimPtr) -> c_int;
    pub fn smolGetFilamentTypeName(sim: SimPtr, typeindex: c_int, filtype: *mut c_char) -> *mut c_char;
    pub fn smolGetFilamentTypeStyle(
        sim: SimPtr,
        filtype: *const c_char,
        mode: *mut c_int,
        thickness: *mut c_double,
        color: *mut c_double,
        shininess: *mut c_double,
    ) -> c_int;
    pub fn smolGetFilamentCount(sim: SimPtr, filtype: *const c_char) -> c_int;
    pub fn smolGetFilamentNodes(sim: SimPtr, filtype: *const c_char, filindex: c_int, nodes: *mut c_double, maxnodes: c_int) -> c_int;
    pub fn smolGetPanelParams(
        sim: SimPtr,
        surface: *const c_char,
        panelshape: c_int,
        panelindex: c_int,
        points: *mut c_double,
        front: *mut c_double,
    ) -> c_int;
}
