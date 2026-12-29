# ADR-004: Modular Decomposition of `main.rs` and `panel.rs`

* **Status**: `Proposed` (Awaiting User Approval via `OQ-001`)
* **Date**: 2026-12-29

## Context
`project_dancer_wallpaper/src/main.rs` (~1,461 LOC, 36-field `App`) and `src/panel.rs` (~1,101 LOC) concentrate event routing, wallpaper orchestration, dancer/audio orchestration, and all 3 UI tabs in two large files.

## Decision (Proposed)
Extract cohesive submodules with zero behavior change and zero runtime overhead:
- Split `panel.rs` into `panel/mod.rs` (wgpu surface, `Palette`, font preload, frame shell) + `panel/tabs.rs` (3 tab renderers).
- Extract dialog spawning & wallpaper/media helpers from `main.rs` into focused internal modules (`app_dialogs.rs`, `app_media.rs`).

## Consequences
- **Positive**: Smaller blast radius per edit, easier code review, cleaner unit test seams.
- **Negative**: One-time file movement diff; zero runtime cost. Deferred until user approves `OQ-001`.
