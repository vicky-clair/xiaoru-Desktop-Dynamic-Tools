# Actionable Task Breakdown (Phase 6)

Every task touches at most **1–3 cohesive modules**, has clear dependencies, acceptance criteria, and required automated tests. **Zero tasks have been executed yet (`Status: Pending Approval`).**

---

## Milestone `M0` — Critical Safety, Video Stability & Build Hardening

| TASK-ID | Fixes | Scope (≤3 modules) | Deps | Acceptance Criteria & Required Tests |
| :--- | :--- | :--- | :---: | :--- |
| **`TASK-001`** | `GF-001`, `GF-012`, `GF-021` (Cargo) | `build.rs`, `Cargo.toml`, `zig/build.zig` | `OQ-007` | 1) Run `dumpbin /dependents` on release `.exe` and resolve CRT linkage per `OQ-007`; 2) Pass `--prefix` & `--cache-dir` inside `OUT_DIR` in `build.rs`, watch `zig/src`, derive Zig target from `CARGO_CFG_TARGET_ARCH`, panic on `winresource` failure in release; 3) Prune `wgpu` to `default-features = false, features = ["dx12", "wgsl"]` and set `rust-version = "1.85"`. Verify full `cargo build --release` + `cargo test`. |
| **`TASK-002`** | `GF-002`, `GF-003`, `GF-004` | `zig/src/dcz.zig`, `zig/src/skinning.zig`, `src/wallpaper.rs` | None | 1) Reject forward/self bone parents (`parent_u16 >= bi`) in `dcz.zig:197`; 2) Guard non-finite `frame_f` and clamp `f0 <= clip.frame_count - 1` in `skinning.zig:109-115`; 3) Widen `uv2_count` to `usize` in `dcz.zig:156`; 4) Use `checked_mul` + `≤32768` cap in `wallpaper.rs:422-423`. Add Zig unit tests for cyclic bone parent & negative/`NaN` `frame_f`. |
| **`TASK-003`** | `GF-005`, `GF-006`, `GF-007`, `GF-013`, `GF-014` | `src/video_wallpaper.rs`, `src/main.rs` | None | 1) Construct `VideoSlot`/RAII guard before `SetSource` so error paths never orphan `HWND`/`IMFMediaEngine`; 2) Check Win11 24H2 `Progman -> (SHELLDLL_DefView, WorkerW)` child layout BEFORE `EnumWindows`; 3) Check `IsWindow(workerw)` & `IsWindow(slot.hwnd)` in `can_reuse` + 1 Hz watchdog; 4) Replace `Once` with `OnceLock<Result<(), String>>`; 5) Handle `MF_MEDIA_ENGINE_EVENT_ERROR` and stop 60 Hz polling on decode failure. |
| **`TASK-004`** | `GF-008`, `GF-009`, `GF-015` | `src/main.rs` | None | 1) Debounce `config.json` saves (~400 ms in `about_to_wait` + flush on Quit); 2) Ignore `Moved` sentinel coords (`x <= -30000 || y <= -30000`); 3) Add monotonic `scan_gen: u64` to `UserEvent::WallpaperLibraryScanned`; 4) Remove `dancer_window.request_redraw()` from `!dancer_active` loop and throttle idle panel redraws. |

---

## Milestone `M1` — Audio, Multi-Monitor COM & Resilience Hardening

| TASK-ID | Fixes | Scope (≤3 modules) | Deps | Acceptance Criteria & Required Tests |
| :--- | :--- | :--- | :---: | :--- |
| **`TASK-005`** | `GF-010`, `GF-016`, `GF-022` (audio) | `src/audio.rs`, `src/main.rs` | `M0` | 1) Recreate `OutputStream` once if `Sink::try_new` fails; clear stale `current_path`/`duration_secs` on error; release stream in `stop()`; 2) Stop 1 Hz retry loop when `restart_current()` fails; 3) Stream non-`.emp` files via `BufReader<File>` and run `estimate_mp3_duration_secs` only for `.mp3`/`.emp`. Add unit tests for `estimate_mp3_duration_secs` edge cases. |
| **`TASK-006`** | `GF-011`, `GF-017`, `GF-020` | `src/wallpaper.rs`, `src/main.rs` | `M0` | 1) Add RAII `ComGuard` balancing `CoInitializeEx`/`CoUninitialize`; 2) Identify primary monitor via `GetMonitorRECT` (`left == 0 && top == 0`); 3) Match mixed static+video `PerMonitor` assignments by monitor `RECT` and surface errors; 4) Restrict thumbnail filter so legitimate `preview.jpg`/`thumb.png` in pure-image folders are not dropped. Add unit test for pure-image `preview.jpg`. |
| **`TASK-007`** | `GF-018`, `GF-019`, `GF-023`, `GF-025` | `src/dcomp.rs`, `src/renderer.rs`, `src/state.rs`, `src/panel.rs` | `M0` | 1) Allocate new DIB before destroying old DIB in `LayeredPresenter::resize` and propagate error; 2) Add `AppConfig::sanitize()` + startup monitor-bounds check for `dancer_pos` + case-insensitive `push_wallpaper_history`; 3) Replace `caps.formats[0]`/`alpha_modes[0]` with `.first().copied().ok_or_else(...)` and fix `panel.rs:4` doc comment. Add unit tests for `AppConfig::sanitize()` & atomic `save()`. |

---

## Milestone `M2` — CI Synthetic Test Coverage & Optional Diagnostics

| TASK-ID | Fixes | Scope (≤3 modules) | Deps | Acceptance Criteria & Required Tests |
| :--- | :--- | :--- | :---: | :--- |
| **`TASK-008`** | `GF-022` (CI), `RISK-004` | `zig/src/lib.zig`, `src/state.rs`, `src/formation.rs` | `M0`, `M1` | Add synthetic in-memory fixtures (minimal `.dcz`, `.dmp`, `.cfg`, `.emp` decode round-trip, `AppConfig` round-trip) that execute unconditionally in GitHub Actions without `importable_assets/`. |
| **`TASK-009`** | `REQ-009`, `RISK-006`, `OQ-002`, `OQ-005` | `build.rs`, `.github/workflows/ci.yml`, `src/state.rs` | `OQ-002`, `OQ-005` | 1) Add `zig version` check in `build.rs`; 2) Add `cargo-audit` advisory step to CI (if `OQ-005` approved); 3) Add minimal bounded `last_run.log` (~256 KB, std-only, if `OQ-002` approved). |

---

## Isolated Optional / Deferred Tasks (`M-OPT` — Require Explicit User Opt-In)

| TASK-ID | Origin | Description | Default Status |
| :--- | :---: | :--- | :---: |
| **`TASK-OPT-01`** | `ADR-004` / `OQ-001` | Modular file split of `main.rs` & `panel.rs` | Deferred (YAGNI) |
| **`TASK-OPT-02`** | `GF-024` | Startup `MessageBoxW` error dialog & `EmptyWorkingSet` idle gating | Deferred (Low) |
| **`TASK-OPT-03`** | `REQ-010` / `OQ-003` | 2-frame ping-pong GPU staging readback in `renderer.rs` | Deferred (YAGNI) |
