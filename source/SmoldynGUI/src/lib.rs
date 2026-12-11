//! A graphical interface for Smoldyn. It runs simulations through Libsmoldyn's
//! C API, built from this source tree, and leaves the command-line program
//! unchanged.

pub mod app;
pub mod examples;
mod ffi;
pub mod history;
pub mod runner;
pub mod scene;
pub mod settings;
pub mod sim;
pub mod viewer;

pub use app::SmoldynApp;
