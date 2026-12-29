# Requirements Analysis (Phase 1)

* **Project**: Xiaoru Desktop Dynamic Tools (`v0.5.3`, commit `f0cacdb`)
* **Date**: 2026-12-29
* **Status**: `Baseline Confirmed + Proposed Items Identified` (awaiting user resolution of `OQ-*` before Phase 8)

---

## 1. Product Vision & Scope
Xiaoru Desktop Dynamic Tools is an offline-first, low-footprint Windows 10/11 desktop utility combining:
1. **Multi-monitor static & hardware-decoded live video wallpaper rotation** (`IDesktopWallpaper` COM + WIC + Windows Media Foundation `IMFMediaEngine`);
2. **Transparent 3D desktop music dancer** with `.dcz/.dco/.cfg` multi-actor rendering (DX12 offscreen + Win32 `ULW_ALPHA`), 19-bone Zig SIMD skinning, and WASAPI `.dsq`/local-audio choreography synchronization;
3. **Minimal trilingual system-tray UI** (`中文 / English / 日本語`, Dark/Light themes, zero-preview low-memory panel).

## 2. Functional Requirements

| ID | Category | Requirement | Status | Verification Evidence |
| :--- | :--- | :--- | :---: | :--- |
| `REQ-001` | Static Wallpaper | Support multi-monitor static wallpaper rotation (`SameAll`, `PerMonitor`, `SpanAcross`, `PrimaryOnly`) and 5 fit modes (`Fill`, `Fit`, `Stretch`, `Center`, `Span`) via official `IDesktopWallpaper` COM without writing system registry. | **Confirmed & Implemented** | `src/wallpaper.rs` |
| `REQ-002` | Static Formats | Decode `JPG/JPEG/PNG/BMP/WebP/GIF/TIFF` and Windows WIC `HEIC/HEIF/AVIF`, skipping companion `thumb_img.*` thumbnails when full media exists. | **Confirmed & Implemented** | `src/wallpaper.rs:105-205` |
| `REQ-003` | Live Video Wallpaper | Play `.mp4/.m4v/.mov/.wmv/.mkv/.webm` behind desktop icons (`WorkerW`) via Windows Media Foundation hardware decode, supporting all 5 `WallpaperFit` modes, multi-monitor distribution, in-place engine reuse (zero long-run leak), and zero-impact fallback to static wallpapers. | **Confirmed & Implemented** | `src/video_wallpaper.rs` |
| `REQ-004` | 3D Desktop Dancer | Render `.dcz/.dco` single characters and `.cfg` multi-actor formations (up to 8 actors, auto-filtering `<4 KB` props) on a transparent, draggable, scrollable, click-through, always-on-top Win32 layered window. | **Confirmed & Implemented** | `src/formation.rs`, `src/renderer.rs`, `src/dcomp.rs`, `zig/src/*` |
| `REQ-005` | Audio & Choreography | Play `.dsq` synchronized choreography + `.emp`/`.mp3`/`.wav`/`.flac`/`.ogg`/`.m4a` continuous playlists via WASAPI; strictly honor user Stop/Mute state across auto-next transitions and keep video wallpapers strictly muted. | **Confirmed & Implemented** | `src/audio.rs`, `src/choreo.rs`, `src/main.rs` |
| `REQ-006` | Localization & Theme | Provide instant `Zh / En / Ja` switching across panel, 18-item tray menu, native file dialogs, and runtime toasts, plus Dark/Light theme synced with Win11 DWM title/frame styling. | **Confirmed & Implemented** | `src/i18n.rs`, `src/panel.rs`, `src/tray.rs` |
| `REQ-007` | Persistence & Resilience | Atomically persist `config.json` (`.tmp` + `rename`), surface I/O failures via error toast, and enforce single-instance mutex (`Local\XiaoruDesktopDynamicTools_SingleInstance`). | **Confirmed & Implemented** | `src/state.rs`, `src/dcomp.rs` |
| `REQ-008` | Maintainability | Optional modular decomposition of `main.rs` and `panel.rs` (`ADR-004`). | **Deferred (YAGNI)** | Default Defer (`OQ-001`) |
| `REQ-009` | Observability | Add lightweight bounded local diagnostic log (`last_run.log`, capped ~256 KB, std-only, zero new crates) for silent desktop failures. | **Proposed** | Pending approval (`OQ-002`) |
| `REQ-010` | GPU Pipeline Efficiency | Optional 2-frame ping-pong staging buffers in `renderer.rs`. | **Deferred (YAGNI)** | Default Defer (`OQ-003`) |
| `REQ-011` | Keyboard Shortcuts | ~~Panel-local keyboard shortcuts~~ — **Dropped as YAGNI** (conflicts with `egui` focused widgets). | **Dropped** | Reconciled in Phase 5 (`GF-021`) |

## 3. Non-Functional Requirements (Hard Constraints)

| ID | Constraint | Target / Verification |
| :--- | :--- | :--- |
| `NFR-001` | **24/7 Stability (Zero Leak)** | After ≥8h continuous 60s video+static rotation: Working Set < 150 MB, Private Memory < 350 MB, Threads < 40, Handles < 1,200 (verified at 7.9h in `v0.5.2`: 103.7 MB WS / 233.1 MB PM / 21 threads / 927 handles). |
| `NFR-002` | **Low Hardware Overhead** | Average CPU < 1.5% on modern multi-core CPUs; fullscreen games/videos auto-pause dancer rendering, audio, and video wallpaper decode (`SHQueryUserNotificationState`). |
| `NFR-003` | **Zero-Network / AV-Friendly Posture** | Zero network/HTTP crates; zero DLL injection into `explorer.exe`; zero global keyboard/mouse hooks; `asInvoker` manifest (no UAC elevation). |
| `NFR-004` | **Minimal Runtime Dependencies** | Single native x64 Windows executable (statically links Zig `doll_core.lib`); zero `.NET` / `Java` / `FFmpeg` redistribution required (uses standard Windows UCRT + `VCRUNTIME140.dll`). |
| `NFR-005` | **Zero Legacy/Local-Path Hygiene** | No legacy third-party brand strings or developer-machine absolute paths in any Git-tracked file. |
