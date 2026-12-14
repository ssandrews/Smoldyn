# Smoldyn GUI

A graphical interface for Smoldyn. It opens a configuration file, lets you
edit it, runs the simulation with Run, Pause, Step and Reset, draws the molecules and surfaces
in 1, 2 or 3 dimensions as they move, plots molecule counts over time, and
shows Smoldyn's output. The command-line `smoldyn` program is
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

### With the rest of Smoldyn

Smoldyn's CMake build makes the GUI too with `-DOPTION_TARGET_GUI=ON` (off by
default). It runs cargo, putting cargo's files in the build folder, and
`make install` (or `cmake --install`) installs `smoldyn-gui` next to `smoldyn`
and the examples in `share/smoldyn/examples`, where the GUI finds them:

```sh
cmake .. -DOPTION_TARGET_GUI=ON
make && make install
```

### macOS app

`macos/bundle-macos.sh` builds `target/release/Smoldyn.app`, with an icon and a
copy of the examples (the files git tracks, without the test categories or
files over 2 MB). To install it: `cp -R target/release/Smoldyn.app /Applications/`.
With CMake on macOS, `make smoldyn_gui_app` does the same in the build folder.
The icon is `macos/icon.png`, drawn by `macos/make-icon.py` (which needs Pillow).

`smoldyn-gui --version` shows the GUI's and Smoldyn's versions, and
`smoldyn-gui --examples-folder` shows where the Examples dialog looks.

## Using it

- **Open** (⌘O) a configuration file, or drop one on the window. **Recent**
  lists the last ten files opened.
- **Examples** browses and searches the models in Smoldyn's `examples`
  folder. Choosing one copies its folder (its own files, not subfolders' or
  files over 2 MB) to `Documents/Smoldyn Examples` and opens the copy, so the
  example's output files don't change Smoldyn's source tree. A folder that was
  copied before is reused, keeping any edits. The window looks for the
  examples in `SMOLDYN_EXAMPLES`, then next to the program, then in the source
  tree it was built from.
- The window has three columns: the simulation's information and parameters
  on the left, the configuration file in the middle, and the View and Plot
  tabs on the right. Drag the borders between them to resize them.
- The middle column is an editor for the configuration file, with line
  numbers and colored statement names and comments. **Save** (⌘S) saves it;
  **Save As…** (⇧⌘S) saves it in another file and opens that file. Edits take
  effect when the file is reloaded: **Reset** saves any unsaved edits first,
  then reloads. Opening another file or closing the window with unsaved edits
  asks whether to save them. The Edited badge marks unsaved edits.
  **Hide model** in the toolbar hides the editor to give the view more room,
  and **Show model** brings it back; a load error shows it too.
- **Run/Pause** (Space) and **Step** (→) run the simulation, except while
  typing in the editor; **Reset** (⌘R) rereads the file and starts over.
- The **Speed** slider runs the simulation at full speed, or slowly enough to
  watch: at most 1, 2, 5, 10, 20, 50, 100, 200, 500 or 1000 time steps per
  second of real time. It can be changed while running. The Simulation card
  shows the speed reached.
- Output files named in the configuration file are written as they would be
  from the command line. If running would replace existing files, the window
  lists them and asks first; files declared with `append_files` are added to,
  so they aren't listed. After you agree, Reset doesn't ask again until you
  open a file.
- The **View** tab draws the simulation with the colors, sizes and surface
  styles from the configuration file, as Smoldyn's own graphics do: molecules
  are dots sized in pixels for `graphics opengl`, and spheres sized in system
  units for `opengl_good` and `opengl_better`. Filaments are drawn as
  Smoldyn draws them: as lines and points in 2D, and in 3D as tubes (for
  `polygon face`), lines or points; as in Smoldyn, filaments in 1D aren't
  drawn. Drag to turn a 3D view (or to move a 1D or 2D one), right-drag to
  move a 3D view, scroll to zoom, and double-click to return to the starting
  view. Above 300,000 molecules, an even sample is drawn.
- The **Parameters** card has a slider for the diffusion coefficient of each
  species in solution and the rate of each reaction that the file gives as a
  rate. Changes take effect at the next time step, also while running, and are
  noted in the log; changed parameters are highlighted. **Restore the file's
  values** undoes them, as does Reset. Type in a slider's box for values
  outside its range, which spans 100 times either way from the file's value.
- The **Plot** tab plots the number of molecules of each species over time,
  in the species' colors (lightened or darkened if needed to show on the
  background). Click a name in the legend to hide its line, drag to move,
  scroll to zoom, and double-click to fit the whole run; **Log scale** makes
  the count axis logarithmic. Counts are recorded every time step; on long
  runs, every other sample is dropped whenever there are 4,096, so the plot
  covers the whole run at evenly spaced times. The plot names the spacing.
  **Export CSV** saves the counts as comma-separated values.
- Load errors scroll the editor to the line that Smoldyn could not read and
  highlight it, until that text is edited.
- The log shows Smoldyn's output; **Show details** adds its verbose output.
- The theme, Show details, Log scale, whether the model is shown, the speed,
  and recent files are saved between sessions, in `settings.json` in the user's
  configuration folder (`~/Library/Application Support/org.Smoldyn.Smoldyn-GUI`
  on macOS).

## Tests

```sh
cargo test
```

`tests/sim.rs` tests the Libsmoldyn wrapper and the simulation thread.
`tests/ui.rs` drives the window off screen with egui_kittest, checks drawn
pixels, and saves screenshots in `target/tmp/screenshots`; it uses the models
in `tests/models`. To time drawing many molecules:
`cargo test --release --lib timing -- --ignored --nocapture`. The Libsmoldyn functions the GUI
relies on have their own C tests in `examples/S97_libsmoldyn`
(`testgetters.c`, `teststepping.c`), run by CTest with `-DOPTION_EXAMPLES=ON`.

## Layout

| File | Contents |
|---|---|
| `build.rs` | Builds and links Smoldyn's static library |
| `src/ffi.rs` | Declarations of the Libsmoldyn functions used |
| `src/sim.rs` | `Sim`, a safe wrapper for one simulation, and Smoldyn's log |
| `src/runner.rs` | The thread that owns the simulation and runs time steps |
| `src/settings.rs` | Choices saved between sessions |
| `src/examples.rs` | Finds, lists and copies Smoldyn's examples |
| `src/history.rs` | Molecule counts over time, for the plot |
| `src/scene.rs` | What the view draws: styles, surfaces and molecules |
| `src/viewer.rs` | Draws the simulation and moves the camera |
| `src/app.rs` | The window |
| `src/main.rs` | Starts the window |

Libsmoldyn keeps global state, such as its random number generator and its
last error, so the GUI has one simulation at a time.
