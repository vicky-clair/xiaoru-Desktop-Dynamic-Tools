# ADR-003: Native Media Foundation Video Wallpaper with In-Place Engine Reuse

* **Status**: `Accepted` (Implemented in `v0.5.0`–`v0.5.3`)
* **Date**: 2026-12-29

## Context
Users need `.mp4/.mkv/.webm` dynamic video wallpapers across multiple monitors with all 5 scaling modes (`Fill/Fit/Stretch/Center/Span`) without bundling 40+ MB FFmpeg DLLs, breaking static wallpapers, leaking resources during 24/7 rotation, or leaking audio.

## Decision
1. Use Windows Media Foundation `IMFMediaEngine` (`MF_MEDIA_ENGINE_PLAYBACK_HWND`) + `IMFMediaEngineEx::UpdateVideoStream` hosted inside `WorkerW` (supporting both Win10/Win11 ≤23H2 and Win11 24H2 child-`WorkerW`).
2. **Reuse `VideoSlot` (`HWND` + `IMFMediaEngine`) in place** via `SetSource()` whenever monitor geometry is unchanged — preventing the 15 GB / 1,814-thread leak observed when recreating engines every 60s.
3. Enforce triple mute (`SetMuted(true) + SetVolume(0.0)` before `SetSource`, after `SetSource`, and on metadata ready).
4. Stop all video slots immediately when switching back to static wallpapers so `IDesktopWallpaper` remains 100% unaffected.

## Consequences
- **Positive**: +6 KB binary overhead; verified 7.9h continuous run at 103.7 MB WS / 233.1 MB PM / 21 threads / 0.62% avg CPU.
- **Negative**: Depends on undocumented `WorkerW` shell hierarchy for placement behind desktop icons; mitigated by explicit fallback to static wallpapers and clear documentation.
