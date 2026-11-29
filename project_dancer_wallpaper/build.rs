use std::env;
use std::path::PathBuf;
use std::process::Command;

fn main() {
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let zig_dir = manifest_dir.join("zig");

    println!("cargo:rerun-if-changed=zig/build.zig");
    println!("cargo:rerun-if-changed=zig/src/lib.zig");
    println!("cargo:rerun-if-changed=zig/src/container.zig");
    println!("cargo:rerun-if-changed=zig/src/dcz.zig");
    println!("cargo:rerun-if-changed=zig/src/motion.zig");
    println!("cargo:rerun-if-changed=zig/src/skinning.zig");

    let profile = env::var("PROFILE").unwrap_or_else(|_| "debug".into());
    let opt = if profile == "release" {
        "-Doptimize=ReleaseFast"
    } else {
        "-Doptimize=ReleaseSafe"
    };

    let status = Command::new("zig")
        .current_dir(&zig_dir)
        .args(["build", "-Dtarget=x86_64-windows-msvc", opt])
        .status()
        .expect("Failed to invoke `zig build`. Ensure Zig 0.15+ is in PATH.");

    assert!(status.success(), "`zig build` failed with status: {status}");

    let lib_dir = zig_dir.join("zig-out").join("lib");
    println!("cargo:rustc-link-search=native={}", lib_dir.display());
    println!("cargo:rustc-link-lib=static=doll_core");
    // Zig stdlib on Windows may reference ntdll / advapi32
    println!("cargo:rustc-link-lib=ntdll");
}
