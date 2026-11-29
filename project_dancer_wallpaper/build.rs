//! Cargo 构建脚本：在编译 Rust 主程序前自动调用 Zig 工具链编译 `doll_core` 静态库，
//! 并将静态库目录与依赖系统库告知链接器。

use std::env;
use std::path::PathBuf;
use std::process::Command;

fn main() {
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let zig_dir = manifest_dir.join("zig");

    // 监听 Zig 源码变更，确保改动后自动重新触发静态库编译
    println!("cargo:rerun-if-changed=zig/build.zig");
    println!("cargo:rerun-if-changed=zig/src/lib.zig");
    println!("cargo:rerun-if-changed=zig/src/container.zig");
    println!("cargo:rerun-if-changed=zig/src/dcz.zig");
    println!("cargo:rerun-if-changed=zig/src/motion.zig");
    println!("cargo:rerun-if-changed=zig/src/skinning.zig");

    // Release 模式启用 ReleaseFast 最大化 SIMD 性能；Debug 模式使用 ReleaseSafe 兼顾速度与越界检查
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
        .expect("调用 `zig build` 失败，请确认已安装 Zig 0.15+ 并加入系统 PATH");

    assert!(status.success(), "`zig build` 编译失败，退出码: {status}");

    let lib_dir = zig_dir.join("zig-out").join("lib");
    println!("cargo:rustc-link-search=native={}", lib_dir.display());
    println!("cargo:rustc-link-lib=static=doll_core");
    // Windows 下 Zig 标准库依赖 ntdll 导出符号
    println!("cargo:rustc-link-lib=ntdll");
}
