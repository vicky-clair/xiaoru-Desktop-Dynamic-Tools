# ADR-002: DX12 Offscreen Premultiplied-Alpha + Win32 Layered Compositing

* **Status**: `Accepted` (Ping-Pong Staging Upgrade `Proposed` under `OQ-003`)
* **Date**: 2026-12-29

## Context
The 3D desktop dancer requires crisp per-pixel alpha transparency over arbitrary desktop content, full click-through (`WS_EX_TRANSPARENT`), always-on-top control, and zero halo artifacts on both light and dark wallpapers.

## Decision
Render 3D actors to a `wgpu` DX12 offscreen `Bgra8UnormSrgb` texture with `Depth24Plus` depth buffer and premultiplied-alpha WGSL output (`rgb * alpha, alpha`), read back pixels into a 32-bit top-down DIBSection, and present atomically via `UpdateLayeredWindow(ULW_ALPHA)`.

## Consequences
- **Positive**: Zero white-fringe halos, 100% reliable Win10/11 click-through and multi-monitor positioning, headless GPU unit testing supported.
- **Negative**: Single-buffer synchronous `map_async + poll(Wait)` stalls the main thread briefly at 2.0× scale / 60 FPS. Proposed upgrade: 2-frame ping-pong staging buffers (`REQ-010` / `OQ-003`).
