//! Starts the Smoldyn window: `smoldyn-gui [configuration file]`. Also
//! `smoldyn-gui --version`, and `smoldyn-gui --examples-folder` to show where
//! the Examples dialog looks.

use smoldyn_gui::SmoldynApp;
use std::path::PathBuf;

fn main() -> eframe::Result {
    let mut file = None;
    for arg in std::env::args_os().skip(1) {
        let text = arg.to_string_lossy();
        if text == "--version" || text == "-V" {
            println!("smoldyn-gui {} (Smoldyn {})", env!("CARGO_PKG_VERSION"), smoldyn_gui::sim::version());
            return Ok(());
        }
        if text == "--examples-folder" {
            match smoldyn_gui::examples::examples_folder() {
                Some(dir) => println!("{}", dir.display()),
                None => println!("not found"),
            }
            return Ok(());
        }
        if text.starts_with("-psn") {
            continue; // process serial number that old macOS versions pass to apps
        }
        file = Some(PathBuf::from(arg));
    }

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Smoldyn")
            .with_inner_size([1200.0, 800.0])
            .with_min_inner_size([720.0, 480.0])
            .with_drag_and_drop(true),
        ..Default::default()
    };
    eframe::run_native("Smoldyn", options, Box::new(move |cc| {
            Ok(Box::new(match smoldyn_gui::settings::Settings::default_path() {
                Some(settings) => SmoldynApp::with_settings_file(&cc.egui_ctx, file, settings),
                None => SmoldynApp::new(&cc.egui_ctx, file),
            }))
        }))
}
