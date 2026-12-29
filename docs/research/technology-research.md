# Technology Research & Dependency License Audit (Phase 2)

* **Baseline**: `v0.5.3` (`project_dancer_wallpaper/Cargo.toml` + `zig/build.zig`)
* **Date**: 2026-12-29

---

## 1. Core Stack Inventory

| Layer | Technology | Version | License | Role | Verification |
| :--- | :--- | :---: | :---: | :--- | :---: |
| Native App Runtime | Rust (`edition = "2024"`) | `1.91.1` | MIT / Apache-2.0 | UI, Win32/COM, GPU, Audio, State | Verified locally |
| Compute / Parsing Kernel | Zig (`doll_core.lib`) | `0.15.2` | MIT | Binary deobfuscation, pure-Zig zlib, SIMD 19-bone FK/SLERP | Verified locally |
| GPU Rendering | `wgpu` (DX12 backend) | `24.0` | MIT / Apache-2.0 | Offscreen 3D rendering + `egui-wgpu` panel | Verified locally |
| Windowing & Input | `winit` | `0.30` | Apache-2.0 | Event loop, dual windows (layered dancer + tray panel) | Verified locally |
| Control Panel UI | `egui` / `egui-wgpu` / `egui-winit` | `0.31` | MIT / Apache-2.0 | Immediate-mode 3-tab panel, `Palette` tokens | Verified locally |
| System Tray & Dialogs | `tray-icon` (`0.20`), `rfd` (`0.15`) | `0.20` / `0.15` | MIT / Apache-2.0 | System tray + async native Windows file/folder dialogs | Verified locally |
| Audio Engine | `rodio` + `symphonia` | `0.20` | MIT / Apache-2.0 | Lazy WASAPI audio playback (MP3/WAV/FLAC/OGG/AAC) | Verified locally |
| Image Decoding | `image` (`0.25`) + Windows WIC | `0.25` / OS | MIT / Apache-2.0 | JPG/PNG/BMP/TGA/WebP/GIF/TIFF + OS WIC HEIC/HEIF/AVIF | Verified locally |
| Windows OS Bindings | `windows` + `windows-core` | `0.58` | MIT / Apache-2.0 | `IDesktopWallpaper`, `IMFMediaEngine`, DWM, GDI, WIC, Mutex | Verified locally |
| Math & Serialization | `glam` (`0.29`), `bytemuck` (`1.21`), `serde`/`serde_json` (`1.0`), `directories` (`5.0`) | Current | MIT / Apache-2.0 | Transforms, zero-copy vertex buffers, JSON config | Verified locally |
| Build Resource Embedding | `winresource` | `0.1` | MIT | Embeds `app.ico`, PE version info, `asInvoker` PerMonitorV2 manifest | Verified locally |
| Installer Packaging | Inno Setup 6 | `6.7.3` | Inno Setup License | Per-user non-admin `.exe` setup wizard | Verified locally |
| Creator Tooling | Python 3 stdlib (`tools/pack_animation.py`) | `3.11+` | PSF | Zero-dependency `.dmp`/`.dsq` packer | Verified locally |

## 2. License Compliance Summary
- All direct Rust crates and Zig stdlib use permissive licenses (**MIT / Apache-2.0**), fully compatible with the repository's **MIT** `LICENSE`.
- Zero GPL/LGPL/AGPL dependencies (notably avoided FFmpeg LGPL/GPL licensing and DLL redistribution by using Windows Media Foundation).
- **Unverified Item**: Automated CVE scanning via `cargo audit` is not installed in the current environment (`Status: Unverified`; recommended in `OQ-005`).
