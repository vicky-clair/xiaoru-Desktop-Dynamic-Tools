# Milestones Plan (Phase 6)

* **Baseline**: `v0.5.3` (`f0cacdb`)
* **Execution Policy**: Stop at every milestone boundary (`M0` → verify → wait for approval → `M1` → verify → wait for approval → `M2`).

| Milestone | Theme | Included Tasks | Fixes Addressed | Gate Exit Criteria |
| :---: | :--- | :--- | :--- | :--- |
| **`M0`** | **Critical Safety, Video Wallpaper Stability & Build Hardening** | `TASK-001`, `TASK-002`, `TASK-003`, `TASK-004` | `GF-001`..`GF-009`, `GF-012`..`GF-015` | Zero UB in Zig skinning/parsing; zero orphaned `HWND` on bad video; Win11 24H2 `WorkerW` fixed; `explorer.exe` restart recovery; debounced `config.json` + no `(-32000,-32000)` save; no 60 FPS paused redraw storm; `build.rs` uses `OUT_DIR` & fails release on `winresource` error; CRT linkage verified (`OQ-007`). |
| **`M1`** | **Audio, Multi-Monitor COM & Resilience Hardening** | `TASK-005`, `TASK-006`, `TASK-007` | `GF-010`, `GF-011`, `GF-016`..`GF-020`, `GF-022` (audio), `GF-023` | WASAPI auto-recovers on device change / sleep-wake; zero 1 Hz audio error spin; `BufReader<File>` audio streaming; balanced `ComGuard` in `wallpaper.rs`; exact `PrimaryOnly` & mixed `PerMonitor` RECT matching; atomic DIB swap in `LayeredPresenter::resize`; `AppConfig::sanitize()` + safe `panel.rs` surface caps. |
| **`M2`** | **CI Synthetic Test Coverage & Optional Diagnostics** | `TASK-008`, `TASK-009` | `GF-022` (CI), `REQ-009` (`OQ-002`), `OQ-005` | Synthetic in-memory Zig & Rust fixtures run on GitHub Actions without `importable_assets/`; `zig version` check in `build.rs`; optional bounded `last_run.log` (if `OQ-002` approved). |
| **`M-OPT`** | **Isolated Optional / Deferred Items (Unapproved)** | `TASK-OPT-01`, `TASK-OPT-02`, `TASK-OPT-03` | `ADR-004` (`OQ-001`), `REQ-010` (`OQ-003`), `GF-024` | Never executed unless explicitly approved by user. |
