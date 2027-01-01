//! Adds what Windows shows of the program file: its icon, name and version.

use std::path::PathBuf;
use std::{env, fs};

#[allow(dead_code)]
#[path = "src/logo.rs"]
mod logo;
#[path = "build/resources.rs"]
mod resources;

/// From the title bar to the largest view of the Explorer, at all usual scales.
const ICON_SIZES: [u16; 11] = [16, 20, 24, 28, 32, 40, 48, 56, 64, 96, 256];

fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    println!("cargo::rerun-if-changed=build");
    println!("cargo::rerun-if-changed=src/logo.rs");
    if env::var_os("CARGO_CFG_WINDOWS").is_none() {
        return;
    }
    let part = |name| env::var(name).ok()?.parse().ok();
    let version = ["MAJOR", "MINOR", "PATCH"]
        .map(|name| part(format!("CARGO_PKG_VERSION_{name}")).expect("set by cargo"));
    let icon = |size: u16| logo::paint(size.into());
    let data = resources::compile("ValueScope", "value-scope.exe", version, &ICON_SIZES, icon);
    let out = PathBuf::from(env::var_os("OUT_DIR").expect("set by cargo"));
    let file = out.join("value-scope.res");
    fs::write(&file, data).expect("OUT_DIR is writable");
    println!("cargo::rustc-link-arg-bins={}", file.display());
}
