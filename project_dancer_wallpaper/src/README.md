# `project_dancer_wallpaper/src/` — Rust Application Layer Contract

## Purpose
Windows 10/11 native desktop application coordinating 3D transparent dancer rendering, WASAPI audio + choreography synchronization, multi-monitor static/video wallpaper rotation, and a trilingual system-tray control panel.

## Module Inventory (13 Rust Modules + 1 WGSL Shader)

| File | LOC | Responsibility | Key Exports / Entrypoints |
| :--- | ---: | :--- | :--- |
| `main.rs` | ~1,461 | `winit` event loop, `App` state coordinator, 1 Hz telemetry/eco/slideshow/audio tick | `main`, `App` |
| `panel.rs` | ~1,101 | 3-tab `egui` + `wgpu` tray control panel, `Palette` tokens, async CJK font preload | `TrayPanel`, `PanelActions`, `preload_cjk_fonts_async` |
| `video_wallpaper.rs` | ~954 | Media Foundation `IMFMediaEngine` hardware video wallpaper + `WorkerW` host + in-place `VideoSlot` reuse | `VideoWallpaperManager`, `compute_video_stream_layout` |
| `renderer.rs` | ~696 | Shared DX12 `wgpu::Device`, offscreen premultiplied-alpha multi-actor 3D renderer + readback | `GpuContext`, `DancerRenderer` |
| `wallpaper.rs` | ~669 | Official `IDesktopWallpaper` COM multi-monitor static wallpaper, WIC HEIC/AVIF decode, Fisher-Yates shuffle | `WallpaperPlaylist`, `apply_os_wallpapers`, `scan_wallpaper_sources` |
| `state.rs` | ~615 | Atomic `config.json` persistence, recursive asset indexing, prop filtering, `pool_id` lookup | `AppConfig`, `AssetCatalog` |
| `i18n.rs` | ~596 | Zero-allocation static `Zh / En / Ja` translations + parameterized toast formatters + theme enum | `UiLang`, `UiTheme`, `Tr`, `tr` |
| `dcomp.rs` | ~431 | `WS_EX_LAYERED` + `UpdateLayeredWindow(ULW_ALPHA)` presenter, monitor enumeration, fullscreen eco detect, single-instance mutex | `LayeredPresenter`, `SingleInstanceGuard`, `enumerate_monitors` |
| `ffi.rs` | ~389 | Safe RAII Rust wrappers (`Drop`) over Zig C ABI handles + texture & `.txt` facial map resolver | `CharacterHandle`, `MotionPoolHandle`, `SequenceHandle` |
| `tray.rs` | ~330 | Programmatic 32×32 tray icon + dynamic trilingual 18-item context menu | `TrayController`, `UserEvent` |
| `audio.rs` | ~286 | Lazy WASAPI audio playback (`rodio` + `symphonia`), `.emp` decrypt, MPEG frame duration scanner | `AudioPlayer`, `estimate_mp3_duration_secs` |
| `formation.rs` | ~260 | `.cfg` character group / multi-actor formation parser (up to 8 actors, prop exclusion) | `CharacterGroup`, `cfg_has_valid_dancer` |
| `choreo.rs` | ~226 | `.dsq` choreography timeline sampler and on-demand `.dmp` pool loader | `LoadedSequence`, `resolve_sequence_sound` |
| `shader.wgsl` | ~50 | 3-point studio lighting + premultiplied-alpha fragment shader | `vs_main`, `fs_main` |

## Invariants
- Zero network/HTTP dependencies; all file dialogs run on background threads (`rfd`).
- Static wallpaper path must never be broken by video wallpaper logic; switching back to static calls `VideoWallpaperManager::stop_all()`.
- All FFI pointers from `doll_core.lib` are owned exclusively by RAII handles in `ffi.rs`.
