# Feature List & Scope Matrix (Phase 1)

* **Baseline**: `v0.5.3` (`f0cacdb`)
* **Date**: 2026-12-29

| Feature ID | Linked REQ | Feature | Classification | Current State |
| :--- | :---: | :--- | :---: | :---: |
| `FEAT-01` | `REQ-001`, `REQ-002` | Multi-monitor static wallpaper rotation (`IDesktopWallpaper` + WIC HEIC/AVIF) | Core (Confirmed) | Shipped |
| `FEAT-02` | `REQ-003` | Hardware-decoded live video wallpapers (`IMFMediaEngine` + `WorkerW`, 5 fit modes, in-place slot reuse) | Core (Confirmed) | Shipped |
| `FEAT-03` | `REQ-004` | 3D transparent desktop dancer (`.dcz/.dco/.cfg` up to 8 actors, Zig SIMD skinning, DX12 premultiplied alpha) | Core (Confirmed) | Shipped |
| `FEAT-04` | `REQ-005` | WASAPI audio + `.dsq` choreography sync + `.emp` in-memory decrypt + strict Stop/Mute enforcement | Core (Confirmed) | Shipped |
| `FEAT-05` | `REQ-006` | 3-tab trilingual (`Zh/En/Ja`) Dark/Light tray control panel + parallel CJK font preload | Core (Confirmed) | Shipped |
| `FEAT-06` | `REQ-007` | Atomic `config.json` persistence, single-instance lock, fullscreen eco auto-pause | Core (Confirmed) | Shipped |
| `FEAT-07` | `REQ-008` | Modular decomposition of `main.rs` & `panel.rs` + unit tests for pure state/UI helpers | Enhancement (`Proposed`) | Not Started |
| `FEAT-08` | `REQ-009` | Bounded rotating local diagnostic log file (`≤ 2 MB`, 2 files max) | Enhancement (`Proposed`) | Not Started |
| `FEAT-09` | `REQ-010` | Ping-pong double-buffered GPU staging readback in `renderer.rs` | Performance (`Proposed`) | Not Started |
| `FEAT-10` | `REQ-011` | Panel-local keyboard shortcuts (`←/→`, `Space`, `Esc`) | UX (`Proposed`) | Not Started |
| `FEAT-11` | `NFR-003` | Release CI automation (`cargo audit` / SBOM / optional Authenticode signing) | Governance (`Proposed`) | Not Started |
| `FEAT-EX-01` | — | In-app auto-updater / network telemetry | **Explicitly Out of Scope** | Excluded (conflicts with `NFR-003`) |
| `FEAT-EX-02` | — | `.dsz` full 3D stage background rendering | **Explicitly Out of Scope** | Excluded |
