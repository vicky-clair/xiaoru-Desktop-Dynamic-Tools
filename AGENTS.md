# AGENTS.md — Engineering Standards & Governance (Phase 7)

This document defines the mandatory engineering contract for all AI coding agents and human contributors working on **Xiaoru Desktop Dynamic Tools**.

---

## 1. Project Identity & Mission
- **Name**: Xiaoru Desktop Dynamic Tools (`xiaoru-desktop-dynamic-tools`)
- **Platform**: Windows 10 (1903+) / Windows 11 x64 native desktop application
- **Stack**: Rust (`edition = "2024"`, `1.91+`) + Zig (`0.15.2` static library `doll_core.lib`) + DX12 (`wgpu`) + `egui` + WASAPI (`rodio`) + Windows `IDesktopWallpaper` COM / WIC / Media Foundation `IMFMediaEngine`.

## 2. Primary Coding Agent & Helper Agents
- **Primary Coding Agent**: Owns implementation, targeted testing, verification, and release packaging within approved milestone boundaries (`M0`, `M1`, `M2`).
- **Helper / Review Agents (Read-Only)**: Fresh-context independent reviewers (`egm-design`, `egm-codebase-details`, `egm-zoom-out`, `research`) used for Phase 4 architecture audits and Phase 10 code quality reviews. Reviewers must NEVER edit files.

## 3. EGM Lifecycle Governance
- Follow the 13-phase EGM governance workflow documented in `PROJECT-STATUS.md` and `docs/development/`.
- **Stop at every milestone boundary** (`M0` → full verification → user approval → `M1`).
- Never mark planned code fixes as `Resolved`; use `Accepted` (pending) until code is implemented and verified by real command output.

## 4. Hard Red Lines (Non-Negotiable)
1. **Zero Fabricated Results**: Report every verification command strictly as `Passed`, `Failed`, `Blocked`, or `Not Run` with real output. Never invent test coverage percentages.
2. **No Unapproved Destructive or External Actions**: Never execute `git commit`, `git push`, `git tag`, major dependency upgrades (`isSemVerMajor`), or destructive migrations without explicit user approval.
3. **Zero Legacy / Local-Path Hygiene**: Never commit legacy third-party brand names or developer-machine absolute paths (e.g., `C:\Users\...`) into any Git-tracked file.
4. **Zero-Network / AV-Friendly Posture**: Never add HTTP/telemetry/auto-updater crates, DLL injection into `explorer.exe`, global keyboard/mouse hooks, or UAC elevation (`requireAdministrator`).
5. **Protect User Data**: Never run destructive tests against real user wallpaper/asset directories or live `%APPDATA%` configs; always use isolated temp directories.

## 5. Architecture & Module Boundaries
- **Rust Application Layer** (`project_dancer_wallpaper/src/`): UI, Win32/COM, DX12 rendering, audio, wallpaper management, config persistence.
- **Zig Core Kernel** (`project_dancer_wallpaper/zig/src/`): Pure binary parsing, zlib inflation, `.emp` decoding, and `@Vector(4, f32)` SIMD skinning.
- **FFI Contract**: Every heap object allocated in Zig (`std.heap.c_allocator`) MUST be wrapped in a Rust RAII `Drop` struct in `src/ffi.rs`.

## 6. Threading & COM Discipline
- Main UI thread runs Win32 STA (`winit`, `tray-icon`, `IDesktopWallpaper`, `IMFMediaEngine` HWND host). Never switch the UI thread to MTA.
- Always balance `CoInitializeEx` with `CoUninitialize` via an RAII guard when `S_OK`/`S_FALSE` is returned.
- Never block the UI thread on file dialogs (`rfd` must spawn a background thread and temporarily drop panel topmost) or directory scans.

## 7. Long-Run Stability & Resource Budgets
- Target 24/7 soak envelope: Working Set < 150 MB, Private Memory < 350 MB, Threads < 40, Handles < 1,200, Average CPU < 1.5%.
- **Video Wallpaper Reuse Rule**: Never destroy and recreate `IMFMediaEngine` + `HWND` on slideshow ticks when monitor geometry is unchanged; reuse existing `VideoSlot` via `SetSource()`.
- Always clean up `HWND` and COM resources on every error path via RAII.

## 8. Audio & Mute Invariants
- User Stop (`audio_stopped_by_user`) and Mute (`cfg.music_muted`) must NEVER be overridden by background auto-next timers.
- Live video wallpapers must enforce `SetMuted(true) + SetVolume(0.0)` before `SetSource`, after `SetSource`, and upon metadata/topology ready.

## 9. Static ↔ Video Wallpaper Isolation
- Switching to static wallpapers must call `VideoWallpaperManager::stop_all()` and run the unmodified official `IDesktopWallpaper` COM path.
- Any `WorkerW` failure must degrade gracefully with an error toast and never crash or corrupt static wallpapers.

## 10. Configuration & Data Integrity
- `config.json` must be written atomically (`config.json.tmp` → `fs::rename`) and errors surfaced via error toast.
- All deserialized numeric config fields must be sanitized/clamped on load; window coordinates must reject Windows minimized sentinels (`≤ -30000`).

## 11. Coding & Formatting Standards
- Rust: `cargo fmt --check` and `cargo clippy --all-targets -- -D warnings` must pass with **zero warnings**.
- Zig: `zig build test` must pass with zero warnings/UB in both `ReleaseSafe` and `ReleaseFast`.
- Comments and user-facing strings follow existing trilingual (`i18n.rs`) and concise Chinese engineering-comment conventions.

## 12. UI & Internationalization Standards
- All user-visible UI strings (panel, tray menu, dialogs, toasts) MUST go through `src/i18n.rs` (`Zh`, `En`, `Ja`).
- All colors MUST come from `Palette` in `src/panel.rs` (both `UiTheme::Dark` and `UiTheme::Light`).
- Never load large system fonts synchronously on first panel open; keep background preload (`preload_cjk_fonts_async`).

## 13. Build & Packaging Rules
- Build script: `project_dancer_wallpaper/build.rs` compiles `doll_core.lib` and embeds `app.ico`, PE version info, and `asInvoker` + `PerMonitorV2` manifest.
- Packaging: Inno Setup 6 (`project_dancer_wallpaper/installer/XiaoruDesktopDynamicTools.iss`) outputs to `release_installer/` (gitignored).
- Never commit `target/`, `.zig-cache/`, `zig-out/`, `release_installer/`, `importable_assets/`, or local audit reports.

## 14. Verification Commands (Mandatory Before Any Handoff)
```powershell
$env:CI = 'true'
cd project_dancer_wallpaper/zig && zig build test
cd .. && cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test
```

## 15. Test Coverage Standards
- Every `Critical` / `High` bug fix MUST include a targeted automated regression test covering the failure path.
- Prefer synthetic in-memory fixtures so tests execute in GitHub Actions without `importable_assets/`.
- Asset-gated or env-gated tests MUST print an explicit `[skip]` message when skipped.

## 16. Security & Supply-Chain Hygiene
- Minimize dependency surface; prune unused default features (e.g., `wgpu` non-DX12 backends).
- Never introduce `unsafe` blocks outside FFI (`ffi.rs`) and Win32/COM boundaries (`dcomp.rs`, `wallpaper.rs`, `video_wallpaper.rs`), and document safety invariants on every `unsafe` block.

## 17. Documentation Synchronization
- Version bumps must stay synchronized across `Cargo.toml`, `XiaoruDesktopDynamicTools.iss`, `README.md`, `CHANGELOG.md`, `docs/ARCHITECTURE.md`, and `docs/USER_GUIDE.md`.
- Update `PROJECT-STATUS.md` at every phase/milestone gate.

## 18. Git & Branch Hygiene
- Inspect `git diff --stat` and `git status --short` before every handoff to verify zero unintended changes to `Cargo.toml`, `Cargo.lock`, `.gitignore`, or untracked files.
- Dual-push `origin` syncs both LAN Gitea and GitHub when user approves pushing.

## 19. Escalation & Decision Gates
- Pause and ask the user before: (a) starting a new milestone, (b) changing CRT/ABI/major dependencies, (c) altering user-visible UX defaults, or (d) pushing/releasing.

## 20. Standard Handoff Report Template
Every Phase 8+ coding handoff MUST include:
1. **Completed `TASK-ID`s & Modified Files** (`git diff --stat`)
2. **Real Verification Table** (`zig build test`, `cargo fmt --check`, `cargo clippy`, `cargo test`, `cargo build --release` — strictly `Passed / Failed / Blocked / Not Run`)
3. **New/Updated Regression Tests**
4. **Remaining Risks, Unresolved `OQ-*`, and Recommended Next Gate**
