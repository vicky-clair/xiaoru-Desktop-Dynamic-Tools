//! Cargo 构建脚本：
//! 1. 调用 Zig 工具链编译 `doll_core` 静态库并链接；
//! 2. 在 Windows 上嵌入规范的应用程序清单（`asInvoker` + `PerMonitorV2` DPI）与完整 PE 版本信息、应用图标，
//!    确保与系统兼容且减少杀毒软件启发式误报。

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
    println!("cargo:rerun-if-changed=installer/app.ico");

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
    println!("cargo:rustc-link-lib=ntdll");

    // 仅在 Windows 目标嵌入标准 PE 版本元信息、图标和标准用户权限清单（asInvoker）
    if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();
        let ico = manifest_dir.join("installer").join("app.ico");
        if ico.exists() {
            res.set_icon(ico.to_str().unwrap());
        }
        res.set("ProductName", "Xiaoru Desktop Dynamic Tools");
        res.set("FileDescription", "Xiaoru Desktop Dynamic Tools");
        res.set("CompanyName", "Xiaoru");
        res.set("LegalCopyright", "Copyright (C) 2026 Xiaoru");
        res.set_manifest(
            r#"<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <trustInfo xmlns="urn:schemas-microsoft-com:asm.v3">
    <security>
      <requestedPrivileges>
        <requestedExecutionLevel level="asInvoker" uiAccess="false"/>
      </requestedPrivileges>
    </security>
  </trustInfo>
  <application xmlns="urn:schemas-microsoft-com:asm.v3">
    <windowsSettings>
      <dpiAware xmlns="http://schemas.microsoft.com/SMI/2005/WindowsSettings">true/pm</dpiAware>
      <dpiAwareness xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">PerMonitorV2</dpiAwareness>
    </windowsSettings>
  </application>
</assembly>"#,
        );
        if let Err(e) = res.compile() {
            println!("cargo:warning=嵌入 Windows 资源失败（不影响编译）: {e}");
        }
    }
}
