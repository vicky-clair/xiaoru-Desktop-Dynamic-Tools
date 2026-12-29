# Project Sitemap & Knowledge Map (Phase 0 Bootstrap)

* **Project**: Xiaoru Desktop Dynamic Tools (`xiaoru-desktop-dynamic-tools`)
* **Baseline Commit**: `f0cacdb` (`v0.5.3`)
* **Mode**: EGM Mode B (Full 13-Phase Governance — Read-Only on Source Code)
* **Date**: 2026-12-29

---

## 1. Repository Topology

| Path | Kind | Purpose | Contract Doc |
| :--- | :---: | :--- | :--- |
| `README.md` | Root Doc | Project overview, feature matrix, quick start, build commands | [README.md](../README.md) |
| `CHANGELOG.md` | Root Doc | Version release history (`v0.3.0` → `v0.5.3`) | [CHANGELOG.md](../CHANGELOG.md) |
| `LICENSE` | Legal | MIT License | [LICENSE](../LICENSE) |
| `.github/workflows/ci.yml` | CI | Windows GitHub Actions (`zig build test`, `clippy -D warnings`, `cargo test`, `cargo build --release`) | — |
| `project_dancer_wallpaper/` | Core App | Rust + Zig Windows 10/11 native binary (`~5 MB`, zero runtime dependencies) | [src/README.md](../project_dancer_wallpaper/src/README.md) |
| `project_dancer_wallpaper/src/` | Rust Source | 13 Rust modules + 1 WGSL shader (~7,085 LOC) | [src/README.md](../project_dancer_wallpaper/src/README.md) |
| `project_dancer_wallpaper/zig/` | Zig Core | 5 Zig source files (`doll_core.lib` static library, ~1,146 LOC) | [zig/README.md](../project_dancer_wallpaper/zig/README.md) |
| `project_dancer_wallpaper/installer/` | Packaging | Inno Setup 6 script (`XiaoruDesktopDynamicTools.iss`), icon, user readme | — |
| `tools/` | Creator CLI | Zero-dependency Python `.dmp` / `.dsq` asset packing & validation tool | [tools/README.md](../tools/README.md) |
| `docs/` | Documentation | Architecture, format specs, user guide, animation production guide, EGM governance artifacts | This Sitemap |

---

## 2. Verified Implementation vs. Unimplemented Features Matrix

| Capability | Status | Exact Code Evidence | Notes |
| :--- | :---: | :--- | :--- |
| 3D character `.dcz` / `.dco` parsing + 19-bone SIMD skinning | **Implemented & Tested** | `zig/src/dcz.zig`, `zig/src/skinning.zig`, `src/ffi.rs` | Zig `@Vector(4, f32)` FK + SLERP (~`0.05 ms/frame`) |
| Multi-actor `.cfg` formation & prop filtering (`<4 KB`) | **Implemented & Locally Tested** | `src/formation.rs`, `src/state.rs:562-569` | Up to 8 actors, auto camera width ratio (test skips in CI without assets) |
| DX12 offscreen premultiplied-alpha 3D rendering | **Implemented (Headless GPU Locally Tested; `dcomp.rs` Untested)** | `src/renderer.rs`, `src/shader.wgsl`, `src/dcomp.rs` | `UpdateLayeredWindow(ULW_ALPHA)`; `dcomp.rs` has zero unit tests |
| WASAPI audio + `.emp` in-memory decrypt + `.dsq` sync | **Implemented (`AudioPlayer` Untested; `.dsq`/MPEG Locally Tested)** | `src/audio.rs`, `src/choreo.rs` | Custom MPEG frame scanner; `audio_stopped_by_user` guard |
| Static multi-monitor wallpaper (`IDesktopWallpaper` COM + WIC) | **Implemented & Tested** | `src/wallpaper.rs` | `SameAll / PerMonitor / SpanAcross / PrimaryOnly`, HEIC/AVIF via WIC |
| Native hardware video wallpaper (`IMFMediaEngine` + `WorkerW`) | **Implemented & Tested** | `src/video_wallpaper.rs` | In-place `VideoSlot` reuse (`SetSource`), 5 `WallpaperFit` modes, triple mute |
| Trilingual UI (`Zh / En / Ja`) + Dark/Light themes + 3-tab panel | **Implemented** | `src/i18n.rs`, `src/panel.rs`, `src/tray.rs` | Parallel CJK font preload (`msyh.ttc` + `YuGothM.ttc`), zero-test UI layer |
| Atomic `config.json` persistence + error toast | **Implemented** | `src/state.rs:158-174`, `src/panel.rs:265-281` | `.tmp` + `rename` with fallback, dual-semantic toast |
| Single-instance mutex + `asInvoker` PerMonitorV2 PE manifest | **Implemented** | `src/dcomp.rs:37-66`, `build.rs:41-74` | Prevents duplicate instances & UAC prompts |
| `.dsz` 3D stage / scene rendering | **Not Implemented** | Not present in `zig/src/` or `src/` | Out of scope for transparent desktop dancer |
| In-app auto-updater / network telemetry | **Intentionally Excluded** | Zero HTTP/socket crates in `Cargo.toml` | Preserves zero-network / low-AV-heuristic posture |
| Authenticode code signing / structured rotating file logs | **Not Implemented** | `build.rs`, `main.rs` (`eprintln!` only) | Deferred to release governance / P3 |

---

## 3. EGM Governance Artifact Map (Phase 0–7)

| Phase | Artifact Path | Status |
| :---: | :--- | :---: |
| Phase 0 | `docs/SITEMAP.md`, `project_dancer_wallpaper/src/README.md`, `project_dancer_wallpaper/zig/README.md`, `tools/README.md` | Generated |
| Phase 1 | `docs/requirements/{requirements-analysis,feature-list,open-questions}.md` | Pending |
| Phase 2 | `docs/research/{technology-research,technology-comparison,technical-risks}.md` | Pending |
| Phase 3 | `docs/architecture/system-architecture.md`, `docs/adr/ADR-001..004.md` | Pending |
| Phase 4 | `docs/audits/goldfish-architecture-review.md` | Pending |
| Phase 5 | `docs/audits/review-resolution.md`, `PROJECT-STATUS.md` | Pending |
| Phase 6 | `docs/development/{milestones,development-roadmap,task-breakdown}.md` | Pending |
| Phase 7 | `AGENTS.md` | Pending |
