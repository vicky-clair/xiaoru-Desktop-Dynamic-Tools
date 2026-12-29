# Formal System Architecture Specification (Phase 3)

* **Project**: Xiaoru Desktop Dynamic Tools (`v0.5.3`, commit `f0cacdb`)
* **Date**: 2026-12-29
* **Scope**: Windows 10 (1903+) / Windows 11 x64 Native Desktop Application

---

## 1. High-Level Layered Architecture

```mermaid
flowchart TD
    subgraph UI["UI & Event Coordination Layer (Rust / UI STA Thread)"]
        MAIN["main.rs (App + winit EventLoop)"]
        PANEL["panel.rs (egui + wgpu 3-Tab Panel)"]
        TRAY["tray.rs (TrayController + 18-item Trilingual Menu)"]
        I18N["i18n.rs (Zh/En/Ja + Dark/Light Palette)"]
    end

    subgraph MEDIA["Desktop Media & Rendering Engines (Rust)"]
        WP["wallpaper.rs (IDesktopWallpaper COM + WIC + Playlist)"]
        VWP["video_wallpaper.rs (IMFMediaEngine + WorkerW + In-Place Slot Reuse)"]
        AUDIO["audio.rs (WASAPI rodio + MPEG Frame Scanner)"]
        CHOREO["choreo.rs (.dsq Timeline Sampler)"]
        FORM["formation.rs (.cfg Multi-Actor Group Parser)"]
        REN["renderer.rs + shader.wgsl (DX12 Offscreen Premultiplied Alpha)"]
        DCOMP["dcomp.rs (UpdateLayeredWindow + Monitor Enum + SingleInstance)"]
    end

    subgraph PERSIST["Persistence & Asset Index (Rust)"]
        STATE["state.rs (Atomic config.json + AssetCatalog)"]
    end

    subgraph CORE["Native Compute Kernel (Zig 0.15.2 Static Library: doll_core.lib)"]
        FFI["ffi.rs (Safe RAII Drop Handles)"]
        ZCONT["container.zig (Deobfuscate + Pure-Zig Zlib + .emp)"]
        ZDCZ["dcz.zig (19-Bone Mesh + Smooth Normals)"]
        ZMOT["motion.zig (.dmp Pool + .dsq Segments)"]
        ZSKIN["skinning.zig (@Vector(4, f32) SIMD FK & SLERP)"]
    end

    TRAY --> MAIN
    PANEL --> MAIN
    I18N --> PANEL
    I18N --> TRAY
    I18N --> MAIN
    MAIN --> STATE
    MAIN --> WP
    MAIN --> VWP
    MAIN --> AUDIO
    MAIN --> CHOREO
    MAIN --> FORM
    MAIN --> REN
    REN --> DCOMP
    CHOREO --> FFI
    FORM --> FFI
    REN --> FFI
    AUDIO --> FFI
    FFI --> ZCONT
    FFI --> ZDCZ
    FFI --> ZMOT
    FFI --> ZSKIN
```

---

## 2. Threading, COM & Concurrency Model

| Thread | Owner | Responsibility | COM Model | Synchronization |
| :--- | :--- | :--- | :---: | :--- |
| **Main UI Thread** | `winit::EventLoop` | Window messages, `egui` panel, DX12 dancer render, `IDesktopWallpaper`, `IMFMediaEngine` HWND host, 1 Hz eco/slideshow/audio tick | **STA** (`COINIT_APARTMENTTHREADED`) | Single-threaded `&mut App` ownership |
| **Font Preload Thread** | `preload_cjk_fonts_async()` | One-shot background read of `msyh.ttc` + `YuGothM.ttc` (~33.6 MB) during startup | None | Joined once in `App::resumed()` |
| **Wallpaper Scan Thread** | `trigger_wallpaper_scan()` | Recursive directory scan + companion thumbnail filtering | None | Sends `UserEvent::WallpaperLibraryScanned` via `EventLoopProxy` |
| **File Dialog Thread** | `spawn_file_dialog()` | Non-blocking `rfd::FileDialog` (panel topmost temporarily lowered) | STA (managed by `rfd`) | Sends `UserEvent::DialogPicked*` / `DialogCancelled` via `EventLoopProxy` |
| **WASAPI Audio Thread** | `rodio` / `cpal` | Audio decoding & hardware output | MTA (internal) | Lock-free / `Sink` control messages |
| **MF Work Queues** | Windows Media Foundation | Hardware DXVA video decode & presentation into reused `VideoSlot` HWND | Internal MF | `VideoEngineNotify` sets `Arc<AtomicBool>` (`Release`/`Acquire`) |

---

## 3. Data & Resource Lifecycle Contracts

1. **Configuration Persistence (`state.rs`)**:
   - Path: `%APPDATA%\Xiaoru\XiaoruDesktopDynamicTools\config\config.json`
   - Write protocol: serialize pretty JSON → write `config.json.tmp` → atomic `fs::rename` (with direct-write fallback if locked) → propagate `Result<(), String>` to red error toast.
2. **FFI Ownership (`ffi.rs` ↔ `zig/src/lib.zig`)**:
   - Every `doll_*_load` allocates via `std.heap.c_allocator` and returns an opaque pointer.
   - Rust wraps every pointer in a `Drop` handle (`CharacterHandle`, `MotionPoolHandle`, `SequenceHandle`) that invokes `doll_*_free` deterministically.
3. **Static ↔ Video Wallpaper Isolation (`main.rs`, `wallpaper.rs`, `video_wallpaper.rs`)**:
   - Pure static batch → `video_wallpaper.stop_all()` → `apply_os_wallpapers()` (100% isolated from `WorkerW`).
   - Video batch with unchanged monitor geometry → in-place `VideoSlot::switch_source()` (reuses `HWND` + `IMFMediaEngine`, zero handle/thread/memory growth).
   - Mixed `PerMonitor` batch → static layer applied first via `IDesktopWallpaper`, video slots mounted only on monitors assigned a video.
4. **Audio Mute & Stop Contract (`main.rs`, `audio.rs`, `video_wallpaper.rs`)**:
   - User clicking Stop sets `audio_stopped_by_user = true`; background `.dsq` auto-next keeps dancing silently without restarting audio.
   - Background local-audio auto-next preserves `cfg.music_muted`.
   - Video wallpaper engines enforce `SetMuted(true) + SetVolume(0.0)` before `SetSource`, after `SetSource`, and on metadata/topology ready callbacks.

---

## 4. Explicitly N/A Architecture Sections (Honest Disclosure)
- **Containerization / Docker / Kubernetes**: **N/A** — native Windows 10/11 desktop GUI binary interacting directly with Win32 DWM, `IDesktopWallpaper`, DX12, and WASAPI.
- **Network / REST / GraphQL / Auth / TLS**: **N/A** — strictly offline application with zero network crates (`NFR-003`).
- **Relational / NoSQL Database**: **N/A** — local JSON configuration file + in-memory directory index (`AssetCatalog`, `WallpaperPlaylist`).
