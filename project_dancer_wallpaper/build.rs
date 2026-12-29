//! Cargo 构建脚本：
//! 1. 调用 Zig 工具链编译 `doll_core` 静态库至 Cargo `OUT_DIR`（避免污染源码树及并发构建冲突）并链接；
//! 2. 在 Windows 上嵌入规范的应用程序清单（`asInvoker` + `PerMonitorV2` DPI）与完整 PE 版本信息、应用图标；
//!    Release 模式下若图标缺失或资源编译失败则直接中断构建，确保发行包安全清单完整。

use std::env;
use std::path::PathBuf;
use std::process::Command;

fn main() {
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());
    let zig_dir = manifest_dir.join("zig");

    println!("cargo:rerun-if-changed=zig/build.zig");
    println!("cargo:rerun-if-changed=zig/src");
    println!("cargo:rerun-if-changed=installer/app.ico");

    let profile = env::var("PROFILE").unwrap_or_else(|_| "debug".into());
    let opt = if profile == "release" {
        "-Doptimize=ReleaseFast"
    } else {
        "-Doptimize=ReleaseSafe"
    };

    let target_arch = env::var("CARGO_CFG_TARGET_ARCH").unwrap_or_else(|_| "x86_64".into());
    let zig_target = match target_arch.as_str() {
        "aarch64" => "aarch64-windows-msvc",
        _ => "x86_64-windows-msvc",
    };

    let zig_ver_out = Command::new("zig")
        .arg("version")
        .output()
        .expect("未找到 `zig` 命令，请安装 Zig 0.15.2 并加入系统 PATH");
    assert!(
        zig_ver_out.status.success(),
        "执行 `zig version` 失败，请检查 Zig 安装是否完整"
    );
    let zig_ver = String::from_utf8_lossy(&zig_ver_out.stdout)
        .trim()
        .to_string();
    assert!(
        zig_ver.starts_with("0.15."),
        "不兼容的 Zig 版本 `{zig_ver}`：本项目要求 Zig 0.15.x（推荐 0.15.2）"
    );

    let zig_prefix = out_dir.join("zig-out");
    let zig_cache = out_dir.join("zig-cache");

    let status = Command::new("zig")
        .current_dir(&zig_dir)
        .args([
            "build",
            &format!("-Dtarget={zig_target}"),
            opt,
            "--prefix",
            zig_prefix.to_str().expect("OUT_DIR 路径无效"),
            "--cache-dir",
            zig_cache.to_str().expect("OUT_DIR 路径无效"),
        ])
        .status()
        .expect("调用 `zig build` 失败，请确认已安装 Zig 0.15.2 并加入系统 PATH");

    assert!(status.success(), "`zig build` 编译失败，退出码: {status}");

    let lib_dir = zig_prefix.join("lib");
    println!("cargo:rustc-link-search=native={}", lib_dir.display());
    println!("cargo:rustc-link-lib=static=doll_core");
    println!("cargo:rustc-link-lib=ntdll");

    // 仅在 Windows 目标嵌入标准 PE 版本元信息、图标和标准用户权限清单（asInvoker + PerMonitorV2）
    if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();
        let ico = manifest_dir.join("installer").join("app.ico");
        if ico.exists() {
            res.set_icon(ico.to_str().unwrap());
        } else if profile == "release" {
            panic!("Release 构建缺少必需的应用图标: {}", ico.display());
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
            if profile == "release" {
                panic!("Release 构建嵌入 Windows 清单/资源失败（阻止输出缺失清单的发行包）: {e}");
            }
            println!("cargo:warning=嵌入 Windows 资源失败（Debug 模式继续编译）: {e}");
        }
    }
}
