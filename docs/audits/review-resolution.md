# Phase 5: Goldfish Review Resolution & Baseline Convergence

* **Date**: 2026-12-29
* **Status Discipline**: Per EGM Hard Red Line #5, **planned code fixes are strictly marked `Accepted` (code pending approval)** — NEVER `Resolved`. Only pure Phase 0–3 documentation fixes actually edited and verified in this phase are marked `Resolved`.

---

## 1. Finding Resolution Table (`GF-001` ~ `GF-025`)

| ID | Severity | Classification | Target Task / Action | Rationale |
| :--- | :---: | :---: | :--- | :--- |
| `GF-001` | Critical | **Needs Investigation / Accepted** | `TASK-001` (`OQ-007`) | Must verify `dumpbin /dependents` on release `.exe`; decide static CRT (`+crt-static`) vs. honest doc update in `M0`. |
| `GF-002` | High | **Accepted** | `TASK-002` (`M0`) | Real UB in Zig `dcz.zig` / `skinning.zig` on malformed `.dcz`; 2-line fix + synthetic Zig unit test. |
| `GF-003` | High | **Accepted** | `TASK-002` (`M0`) | Real OOB/UB on negative or `NaN` `frame_f` in `skinning.zig`; 3-line guard + unit test. |
| `GF-004` | High | **Accepted** | `TASK-002` (`M0`) | Real `u32` overflow in `dcz.zig` & `wallpaper.rs` WIC buffer; checked math + dimension cap. |
| `GF-005` | High | **Accepted** | `TASK-003` (`M0`) | Real `HWND`/`IMFMediaEngine` leak leaving black desktop window on bad video file. |
| `GF-006` | High | **Accepted** | `TASK-003` (`M0`) | Real Win11 24H2 `WorkerW` lookup order bug. |
| `GF-007` | High | **Accepted** | `TASK-003` (`M0`) | Real stale `WorkerW`/`HWND` reuse after `explorer.exe` restart; add `IsWindow` validation. |
| `GF-008` | High | **Accepted** | `TASK-004` (`M0`) | Real UI-thread disk write storm + `(-32000, -32000)` coordinate corruption on drag/minimize. |
| `GF-009` | High | **Accepted** | `TASK-004` (`M0`) | Real async wallpaper scan race; add monotonic `scan_gen: u64`. |
| `GF-010` | High | **Accepted** | `TASK-005` (`M1`) | Real WASAPI lockout after headphone unplug / sleep-wake; auto-recreate `OutputStream` once + drop on `stop()`. |
| `GF-011` | High | **Accepted** | `TASK-006` (`M1`) | Real `PrimaryOnly` wrong-monitor risk & mixed static+video `PerMonitor` index shift. |
| `GF-012` | High | **Accepted** | `TASK-001` (`M0`) | Move Zig build outputs to `OUT_DIR`, watch `zig/src`, panic on `winresource` failure in release. |
| `GF-013` | Medium | **Accepted** | `TASK-003` (`M0`) | Replace `Once` with `OnceLock<Result<(), String>>` so init failures are not swallowed. |
| `GF-014` | Medium | **Accepted** | `TASK-003` (`M0`) | Handle `MF_MEDIA_ENGINE_EVENT_ERROR` & stop 60 Hz COM polling on broken video. |
| `GF-015` | Medium | **Accepted** | `TASK-004` (`M0`) | Eliminate 60 FPS GPU/GDI redraw storm when dancer is paused & panel is open (direct power/GPU win!). |
| `GF-016` | Medium | **Accepted** | `TASK-005` (`M1`) | Stop infinite 1 Hz retry loop on audio failure. |
| `GF-017` | Medium | **Accepted** | `TASK-006` (`M1`) | Add RAII `ComGuard` balancing `CoInitializeEx`/`CoUninitialize` in `wallpaper.rs`. |
| `GF-018` | Medium | **Accepted** | `TASK-007` (`M1`) | Atomic DIB swap in `LayeredPresenter::resize` + propagate error in `renderer.rs`. |
| `GF-019` | Medium | **Accepted** | `TASK-007` (`M1`) | Add `AppConfig::sanitize()` + startup monitor-bounds check + safe `.first()` in `panel.rs`. |
| `GF-020` | Medium | **Accepted** | `TASK-006` (`M1`) | Restrict thumbnail filter so pure-image folders don't drop legitimate `preview.jpg`/`thumb.png`. |
| `GF-021` | Medium | **Resolved (Docs) / Accepted (Cargo)** | Docs updated now; `Cargo.toml` pruning in `TASK-001` | Reconciled `requirements-analysis.md` & `open-questions.md`: dropped `REQ-011` (YAGNI), changed `OQ-001` & `OQ-003` defaults to Defer. |
| `GF-022` | Medium | **Resolved (SITEMAP) / Accepted (Tests & Audio)** | `SITEMAP.md` fixed now; `TASK-005`, `TASK-008` (`M1`/`M2`) | Corrected `docs/SITEMAP.md` test claims & citations; scheduled synthetic CI fixtures (`TASK-008`) and `BufReader<File>` audio streaming (`TASK-005`). |
| `GF-023` | Low | **Accepted** | `TASK-007` (`M1`) | Case-insensitive deduplication in `push_wallpaper_history`. |
| `GF-024` | Low | **Deferred** | `TASK-OPT-02` | Startup `MessageBoxW` fallback & `EmptyWorkingSet` tuning; low urgency, optional. |
| `GF-025` | Low | **Resolved (Risks Doc) / Accepted (Comment)** | `technical-risks.md` updated now; `panel.rs:4` in `M1` | Added SmartScreen/AV risk & CRT linkage risk to `technical-risks.md`. |

---

## 2. Convergence Summary
- **Zero Critical/High findings rejected**: All 1 Critical + 11 High findings are concrete, code-verified, and scheduled into `M0` (immediate stability/safety/build hardening) and `M1` (audio/multi-monitor/config resilience).
- **YAGNI Discipline Enforced**: Based on `egm-zoom-out`'s pushback, `REQ-010` (ping-pong GPU readback) and `ADR-004` (horizontal file splitting) are moved to `Optional / Deferred` (`TASK-OPT-*`), and `REQ-011` (panel keyboard shortcuts) is dropped so Phase 8 stays laser-focused on **stability, zero-leak reliability, and low hardware overhead**.
