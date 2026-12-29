# Phase 4: Independent Goldfish Architecture & Code Review

* **Project**: Xiaoru Desktop Dynamic Tools (`v0.5.3`, commit `f0cacdb`)
* **Date**: 2026-12-29
* **Method**: 3 parallel, fresh-context, strictly read-only reviewers (`egm-design`, `egm-codebase-details`, `egm-zoom-out`). Zero source code edits made.

---

## 1. Phase 0 Non-Destructive Verification Baseline (Real Output)

| Check | Target | Status | Notes |
| :--- | :--- | :---: | :--- |
| `zig build test` | `project_dancer_wallpaper/zig` | **Passed** | Exit code 0 (3 tests: 1 CI unit + 2 local-asset tests) |
| `cargo check` | `project_dancer_wallpaper` | **Passed** | `one-shot-verify.ps1`, 5.91s |
| `cargo clippy` | `project_dancer_wallpaper` | **Passed** | 0 warnings |
| `cargo test` | `project_dancer_wallpaper` | **Passed** | 12/12 passed locally (6 run in CI, 6 skip in CI without local assets/MP4) |
| `cargo audit` | `project_dancer_wallpaper` | **Not Run** | `cargo-audit` not installed in host environment (`Unverified`) |

---

## 2. Deduplicated Findings (Severity-Ordered)

### Critical (1)
| ID | Source | Location (`file:line`) | Root Cause & Real Impact | Concrete Fix |
| :--- | :---: | :--- | :--- | :--- |
| `GF-001` | `zoom-out` | `Cargo.toml:54-59`, `build.rs:32`, `zig/build.zig:21`, `requirements-analysis.md:38` | **`NFR-004` violated (dynamic `VCRUNTIME140.dll` linkage)**: No `.cargo/config.toml` sets `-C target-feature=+crt-static`; `x86_64-pc-windows-msvc` dynamically links `VCRUNTIME140.dll`, and `zig/build.zig:21` calls `lib.linkLibC()`. Fresh Windows machines without VC++ Redistributable fail to launch. | Verify via `dumpbin /dependents`; either configure consistent static CRT across Rust+Zig OR amend `NFR-004` & `README.md` to state VC++ Redistributable / UCRT requirement honestly (`OQ-007`). |

### High (11)
| ID | Source | Location (`file:line`) | Root Cause & Real Impact | Concrete Fix |
| :--- | :---: | :--- | :--- | :--- |
| `GF-002` | `codebase` | `zig/src/dcz.zig:195-215`, `zig/src/skinning.zig:157-177` | **Uninitialized stack read UB on forward/cyclic bone parents**: `dcz.zig:197` does not reject `parent_u16 >= bi`, causing `skinning.zig` to read `undefined` stack `world_q[pi]`/`world_p[pi]` on malformed `.dcz`. | Enforce `parent_u16 >= bi` → `-1` in `dcz.zig:197`. |
| `GF-003` | `codebase` | `zig/src/skinning.zig:109-115` | **OOB slice access & UB on negative/non-finite `frame_f`**: Tiny negative floats round `@mod(frame_f, fc_f)` to `fc_f` (`f0 == frame_count`); `NaN`/`Inf` hits UB in `@intFromFloat`. | Check `std.math.isFinite(frame_f)` and clamp `f0` to `clip.frame_count - 1`. |
| `GF-004` | `codebase` | `zig/src/dcz.zig:155-156`, `src/wallpaper.rs:422-423` | **`u32` integer overflow** in `uv2_count * 4` (`.dcz`) and `w * 4 * h` (WIC RGBA buffer) causes panic or under-allocation on malformed inputs. | Widen `uv2_count` to `usize` first; use `checked_mul` + max dimension guard (`≤32768`) in `wallpaper.rs`. |
| `GF-005` | `design` | `src/video_wallpaper.rs:621-699` | **Orphaned `HWND` & `IMFMediaEngine` leak on error path**: If `SetSource(&bstr)?` fails, `VideoSlot` is never constructed, skipping `Shutdown()` and `DestroyWindow(hwnd)` and leaving a permanent black window over the desktop. | Construct `VideoSlot` (or local RAII guards) immediately after `CreateWindowExW` / `CreateInstance` before calling `SetSource`. |
| `GF-006` | `design` | `src/video_wallpaper.rs:749-798` | **Win11 24H2 `WorkerW` discovery order bug**: `EnumWindows` runs before the 24H2 child-`WorkerW` check; on 24H2 `Progman` owns `SHELLDLL_DefView`, so `EnumWindows` matches `Progman` and returns an unrelated sibling top-level `WorkerW`. | Check 24H2 direct-child `Progman -> (SHELLDLL_DefView, WorkerW)` layout FIRST, then fall back to `EnumWindows`. |
| `GF-007` | `design` | `src/video_wallpaper.rs:277-315` | **Stale `WorkerW` / destroyed `HWND` reuse after `explorer.exe` restart**: `can_reuse` checks geometry only, never `IsWindow(workerw)` or `IsWindow(slot.hwnd)`, leaving video invisible while decoding in background. | Validate `IsWindow(workerw)` and `IsWindow(slot.hwnd)` in `can_reuse` and 1 Hz watchdog. |
| `GF-008` | `design` + `codebase` | `src/main.rs:1126-1129, 1148-1155, 1371-1373` | **Synchronous disk write storm on drag/scroll/slider + minimized `(-32000, -32000)` coordinate corruption**: Every `WM_MOVE`/wheel/slider event synchronously writes+renames `config.json` on the UI thread; raw minimized sentinel coords overwrite `dancer_pos`. | Debounce `config.json` saves (~300–500 ms in `about_to_wait` + flush on Quit); filter `pos.x <= -30000 || pos.y <= -30000`. |
| `GF-009` | `design` | `src/main.rs:185-203, 1005-1020` | **Unversioned async wallpaper scan race**: Rapid folder add/remove/refresh spawns untracked threads; an older slow scan can overwrite a newer playlist. | Add monotonic `scan_gen: u64` to `UserEvent::WallpaperLibraryScanned(u64, Vec<PathBuf>)` and drop stale results. |
| `GF-010` | `design` | `src/audio.rs:44-55, 76-88, 99-105` | **Permanent WASAPI lockout on audio device change / sleep-wake**: Cached `OutputStream` is never recreated on `Sink::try_new` failure; `stop()` keeps WASAPI device pinned. | On `Sink::try_new` error, drop & recreate `OutputStream` once; clear stale metadata on error; drop stream in `stop()`. |
| `GF-011` | `codebase` + `design` | `src/wallpaper.rs:451-465, 514-527`, `src/main.rs:412-430` | **`PrimaryOnly` assumes `GetMonitorDevicePathAt(0)` is primary & mixed static+video `PerMonitor` misalignment**: Compacting `static_paths` shifts monitor indices and discards errors (`let _ =`). | Identify primary via `GetMonitorRECT` (`left == 0 && top == 0`); map mixed static assignments by monitor `RECT` and surface errors. |
| `GF-012` | `zoom-out` | `build.rs:14-37, 45-47, 70-72` | **`build.rs` writes Zig artifacts into `zig/zig-out` (race + profile stale-link) & silent `winresource` failure**: Concurrent builds race on `zig-out`; release builds can silently ship without `asInvoker` manifest or `PerMonitorV2` DPI if `rc.exe` fails. | Pass `--prefix` / `--cache-dir` inside `OUT_DIR`, watch `zig/src`, derive Zig target from `CARGO_CFG_TARGET_ARCH`, and panic on `winresource` failure in `release` profile. |

### Medium (10)
| ID | Source | Location (`file:line`) | Root Cause & Real Impact | Concrete Fix |
| :--- | :---: | :--- | :--- | :--- |
| `GF-013` | `design` + `codebase` | `src/video_wallpaper.rs:519-555` | **`Once` permanently swallows MF / window-class init failure**: Subsequent calls skip closure and return `Ok(())`. | Use `OnceLock<Result<(), String>>` or success-gated `AtomicBool`. |
| `GF-014` | `design` | `src/video_wallpaper.rs:47-61, 113-149, 247-254` | **60 Hz COM polling & silent async decode error**: `VideoEngineNotify` ignores `MF_MEDIA_ENGINE_EVENT_ERROR`; failed video loops `apply_fit` every tick forever. | Handle `MF_MEDIA_ENGINE_EVENT_ERROR` (stop broken slot + toast) and cap retries. |
| `GF-015` | `design` | `src/main.rs:1499-1546` | **60 FPS GPU/GDI redraw storm when dancer is paused & panel is open**: `!dancer_active` branch still calls `dancer_window.request_redraw()` at full `target_fps`. | Skip `dancer_window.request_redraw()` in `!dancer_active` loop; throttle panel to ~2 Hz + input events when dancer is idle. |
| `GF-016` | `design` | `src/main.rs:1487-1495` | **Infinite 1 Hz retry loop on audio restart/advance failure**: Broken file/device leaves empty `Sink` in `audio.sink`, retrying every 1s forever. | Call `self.audio.stop()` when `restart_current()` fails or after consecutive advance failures. |
| `GF-017` | `design` | `src/wallpaper.rs:424, 468, 497, 535` | **Unbalanced `CoInitializeEx` without `CoUninitialize`**: Thread COM refcount grows unboundedly over days of wallpaper rotation. | Use scoped RAII `ComGuard` calling `CoUninitialize()` on `Drop` when `S_OK`/`S_FALSE`. |
| `GF-018` | `design` + `codebase` | `src/dcomp.rs:169-182`, `src/renderer.rs:284-286` | **`LayeredPresenter::resize` destroys active DIB before replacement succeeds & error ignored**: Transient GDI failure leaves dancer permanently blank. | Allocate new DIB before destroying old DIB; propagate/log resize error. |
| `GF-019` | `codebase` | `src/state.rs:134-154`, `src/panel.rs:146-160` | **Unclamped `config.json` numeric fields + unchecked `caps.formats[0]`/`alpha_modes[0]`**: Corrupted config or RDP device loss can panic/abort (`panic = "abort"`). | Add `AppConfig::sanitize()` + startup monitor-bounds check for `dancer_pos`; use `.first().copied().ok_or_else(...)` in `panel.rs`. |
| `GF-020` | `codebase` | `src/wallpaper.rs:171-181` | **`scan_wallpaper_sources` drops legitimate static images named `thumb`/`preview`** even in pure-image folders (`non_thumb_count > 0`). | Only filter companion thumbnails when `has_video` is true OR filename is specifically `thumb_img.*` alongside a same-folder larger image. |
| `GF-021` | `zoom-out` | `Cargo.toml:4, 9`, `docs/requirements/*`, `docs/adr/ADR-004` | **YAGNI / Spec Drift**: `REQ-010` (ping-pong) is premature optimization; `ADR-004` conflicts with `OQ-001` naming; `REQ-011` mis-links `OQ-004`; `wgpu` default features pull Vulkan/`ash` + GLES/`glow`; `rust-version` missing. | Default `OQ-001`/`OQ-003` to Defer; drop `REQ-011`; prune `wgpu` to `["dx12", "wgsl"]`; add `rust-version = "1.85"`; fix doc traceability. |
| `GF-022` | `codebase` + `design` | `.github/workflows/ci.yml`, `src/audio.rs:58-70`, `docs/SITEMAP.md` | **CI test blindness (6/12 Rust tests & 2/3 Zig tests skip in CI)** + `AudioPlayer::play_file` pins whole `.flac`/`.wav` in RAM + `SITEMAP.md` overstated test status for `dcomp.rs`/`audio.rs`. | Add synthetic in-memory CI fixtures (`TASK-006`); stream non-`.emp` audio via `BufReader<File>`; fix `SITEMAP.md` immediately. |

### Low (3)
| ID | Source | Location (`file:line`) | Root Cause & Real Impact | Concrete Fix |
| :--- | :---: | :--- | :--- | :--- |
| `GF-023` | `codebase` | `src/state.rs:177-183` | Case-sensitive deduplication in `push_wallpaper_history` on Windows. | Case-insensitive path comparison. |
| `GF-024` | `design` | `src/main.rs:891-947`, `src/dcomp.rs:423-427` | `.expect()` panics terminate silently under `windows_subsystem = "windows"`; `EmptyWorkingSet` runs on every panel hide while media plays. | Graceful startup error dialog + reserve `EmptyWorkingSet` for paused/idle state. |
| `GF-025` | `codebase` + `zoom-out` | `src/panel.rs:4`, `docs/research/technical-risks.md` | Header tab-order comment drift in `panel.rs:4`; `technical-risks.md` omits unsigned-binary SmartScreen risk. | Update `technical-risks.md` now; fix `panel.rs:4` comment in `M0`. |

---

## 3. Exact Factual Test Coverage Map (Zero Fabricated `%`)

* **Rust (`project_dancer_wallpaper/`, 14 source files)**:
  * **7 files with ZERO tests**: `build.rs`, `src/main.rs`, `src/panel.rs`, `src/i18n.rs`, `src/dcomp.rs`, `src/tray.rs`, `src/audio.rs` (`AudioPlayer` completely untested; `estimate_mp3_duration_secs` called only indirectly by `choreo.rs`).
  * **7 files with `#[cfg(test)]`** (12 `#[test]` functions total):
    * **6 run in CI**: `wallpaper.rs` (3), `video_wallpaper.rs` (3 pure unit tests).
    * **6 skip in CI** (run locally when assets/env exist): `video_wallpaper.rs` (1 env-gated), `renderer.rs` (1), `state.rs` (1), `ffi.rs` (1), `formation.rs` (1), `choreo.rs` (1).
* **Zig (`project_dancer_wallpaper/zig/`, 6 source files)**:
  * **5 files with ZERO `test` blocks**: `build.zig`, `src/container.zig`, `src/dcz.zig`, `src/motion.zig`, `src/skinning.zig`.
  * **1 file with `test` blocks**: `src/lib.zig` (3 tests total: **1 runs in CI**, **2 skip in CI**).
