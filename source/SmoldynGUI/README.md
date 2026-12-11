# Smoldyn GUI

A graphical interface for Smoldyn. It opens a configuration file, runs the
simulation with Run, Pause, Step and Reset, and shows the simulation time,
molecule counts and Smoldyn's output. The command-line `smoldyn` program is
unchanged.

The GUI talks to Smoldyn only through Libsmoldyn's C API (`libsmoldyn.h`). It
is written in Rust with [egui](https://github.com/emilk/egui) and the
[egui-elegance](https://crates.io/crates/egui-elegance) widgets.

## Build and run

You need Rust 1.95 or newer ([rustup](https://rustup.rs)), CMake and a C/C++
compiler. In this folder:

```sh
cargo run --release -- path/to/model.txt    # the file is optional
cargo build --release                       # binary at target/release/smoldyn-gui
```

`build.rs` builds Smoldyn's static library from this source tree with CMake,
without OpenGL, LibTiff, Python or the command-line program, and always in
Release mode so simulations run at full speed. Changes to the Smoldyn sources
rebuild it.

## Using it

- **Open** (⌘O) a configuration file, or drop one on the window.
- **Run/Pause** (Space) and **Step** (→) run the simulation; **Reset** (⌘R)
  rereads the file and starts over.
- Output files named in the configuration file are written as they would be
  from the command line, except that existing files are replaced without asking.
- Load errors highlight the line of the file that Smoldyn could not read.
- The log shows Smoldyn's output; **Show details** adds its verbose output.

## Tests

```sh
cargo test
```

`tests/sim.rs` tests the Libsmoldyn wrapper and the simulation thread.
`tests/ui.rs` drives the window off screen with egui_kittest and saves
screenshots in `target/tmp/screenshots`. The Libsmoldyn functions the GUI
relies on have their own C tests in `examples/S97_libsmoldyn`
(`testgetters.c`, `teststepping.c`), run by CTest with `-DOPTION_EXAMPLES=ON`.

## Layout

| File | Contents |
|---|---|
| `build.rs` | Builds and links Smoldyn's static library |
| `src/ffi.rs` | Declarations of the Libsmoldyn functions used |
| `src/sim.rs` | `Sim`, a safe wrapper for one simulation, and Smoldyn's log |
| `src/runner.rs` | The thread that owns the simulation and runs time steps |
| `src/app.rs` | The window |
| `src/main.rs` | Starts the window |

Libsmoldyn keeps global state, such as its random number generator and its
last error, so the GUI has one simulation at a time.
