//! Builds Smoldyn's static library with CMake from this source tree and links
//! it. Graphics, Python and the command-line program are turned off: the GUI
//! draws simulations itself and only needs Libsmoldyn.

use std::path::{Path, PathBuf};

fn main() {
    let manifest = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let root = manifest.join("../..").canonicalize().expect("Smoldyn source root");

    for dir in ["source/Smoldyn", "source/libSteve", "source/NextSubVolume"] {
        watch(&root.join(dir));
    }
    println!("cargo:rerun-if-changed={}", root.join("CMakeLists.txt").display());
    println!("cargo:rerun-if-changed={}", root.join("source/smoldynconfigure.h.in").display());

    let dst = cmake::Config::new(&root)
        .profile("Release") // simulations are slow in a debug build of Smoldyn
        .define("OPTION_USE_OPENGL", "OFF")
        .define("OPTION_USE_LIBTIFF", "OFF")
        .define("OPTION_USE_ZLIB", "OFF")
        .define("OPTION_VTK", "OFF")
        .define("OPTION_PYTHON", "OFF")
        .define("OPTION_TARGET_SMOLDYN", "OFF")
        .define("OPTION_TARGET_LIBSMOLDYN", "ON") // adds libsmoldyn.cpp; only the static library is built
        .define("OPTION_EXAMPLES", "OFF")
        .build_target("smoldyn_static")
        .build();

    let build = dst.join("build");
    println!("cargo:rustc-link-search=native={}", build.display());
    // multi-configuration generators, such as Visual Studio, put it in a subfolder
    println!("cargo:rustc-link-search=native={}", build.join("Release").display());
    println!("cargo:rustc-link-lib=static=smoldyn_static");

    let target = std::env::var("CARGO_CFG_TARGET_OS").unwrap();
    let env = std::env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();
    if target == "macos" || target == "ios" {
        println!("cargo:rustc-link-lib=c++");
    } else if env != "msvc" {
        println!("cargo:rustc-link-lib=stdc++");
    }
}

/// Asks Cargo to rebuild when any file in `dir` changes.
fn watch(dir: &Path) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            watch(&path);
        } else if matches!(path.extension().and_then(|e| e.to_str()), Some("c" | "cpp" | "h" | "hpp" | "txt")) {
            println!("cargo:rerun-if-changed={}", path.display());
        }
    }
}
