//! A graphical interface for Smoldyn. It runs simulations through Libsmoldyn's
//! C API, built from this source tree, and leaves the command-line program
//! unchanged.

pub mod app;
mod ffi;
pub mod runner;
pub mod sim;

pub use app::SmoldynApp;
