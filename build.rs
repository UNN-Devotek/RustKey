use std::{env, path::PathBuf, process::Command};

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    match env::var("CARGO_CFG_TARGET_OS").as_deref() {
        Ok("linux") => build_bridge(),
        Ok("windows") => add_icon(),
        _ => {}
    }
}

/// Compile the Wine helper that the Linux build embeds. See `bridge/bridge.rs`.
fn build_bridge() {
    println!("cargo:rerun-if-changed=bridge/bridge.rs");
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("bridge.exe");
    let status = Command::new(env::var_os("RUSTC").unwrap())
        .args(["--edition=2024", "--crate-name=bridge", "--target=x86_64-pc-windows-msvc"])
        .args(["-Cpanic=abort", "-Copt-level=s", "-Clinker=rust-lld"])
        .arg("-Clink-args=/entry:start /subsystem:windows /nodefaultlib /debug:none")
        .arg("bridge/bridge.rs")
        .arg("-o")
        .arg(&out)
        .status()
        .expect("could not run rustc");
    assert!(
        status.success(),
        "building the Wine helper failed; try `rustup target add x86_64-pc-windows-msvc`"
    );
}

#[cfg(windows)]
fn add_icon() {
    println!("cargo:rerun-if-changed=assets/rustkey.ico");
    winresource::WindowsResource::new()
        .set_icon("assets/rustkey.ico")
        .set("FileDescription", "RustKey")
        .set("LegalCopyright", "MIT License")
        .compile()
        .expect("could not embed the icon");
}

/// Cross-compiled development builds go without an icon.
#[cfg(not(windows))]
fn add_icon() {}
