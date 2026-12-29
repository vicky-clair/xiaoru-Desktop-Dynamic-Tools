# ADR-001: Dual-Language Rust + Zig Static FFI Boundary

* **Status**: `Accepted` (Implemented & Verified)
* **Date**: 2026-12-29

## Context
The application must parse legacy binary 3D containers (`.dcz`, `.dco`, `.dmp`, `.dsq`, `.emp`) with zero external runtime DLLs (no C `zlib`) and execute 19-bone forward kinematics + SLERP skinning at 30–60 FPS with minimal CPU usage.

## Decision
Isolate binary container parsing, pure-Zig zlib inflation, and `@Vector(4, f32)` SIMD skinning in a statically linked Zig library (`doll_core.lib`) compiled via `build.rs` and wrapped in safe RAII `Drop` handles in `project_dancer_wallpaper/src/ffi.rs`.

## Consequences
- **Positive**: `0.0565 ms/frame` skinning (1,149 vertices), zero external DLLs, deterministic memory cleanup via `Drop`.
- **Negative**: Source builds require Zig `0.15.2` alongside Rust `1.91+`. Mitigated by pinning Zig `0.15.2` in CI and proposing a version check in `build.rs` (`TASK-004`).
