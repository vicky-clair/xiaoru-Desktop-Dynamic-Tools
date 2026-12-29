# Technology Comparison & Decision Trade-offs (Phase 2)

Every major architectural axis compares at least 2 concrete options grounded in Windows 10/11 desktop constraints.

## 1. Dynamic Video Wallpaper Decoding & Presentation

| Option | Pros | Cons | Decision |
| :--- | :--- | :--- | :---: |
| **A. Windows Media Foundation `IMFMediaEngine` (`MF_MEDIA_ENGINE_PLAYBACK_HWND`)** *(Current)* | Zero external DLLs (+6 KB binary); native DXVA/D3D11 hardware decode; supports `UpdateVideoStream` for all 5 fit modes; in-place `SetSource()` reuse eliminates thread/memory leaks. | Relies on `WorkerW` desktop layer for placement behind icons; codecs depend on OS/Store HEVC extensions for exotic formats. | **Selected** |
| **B. Embedded FFmpeg (`ffmpeg-next` / `mpv` / `libvlc`)** | Plays virtually any codec/container; frame-level control. | Adds 25–60 MB of DLLs; LGPL/GPL license compliance overhead; higher CPU/memory footprint unless manually wired to DXVA2/D3D11VA. | Rejected |
| **C. DirectShow / EVR Legacy API** | Mature on Win7–11. | Deprecated by Microsoft; harder hardware HEVC/4K support. | Rejected |

## 2. 3D Transparent Desktop Overlay Compositing

| Option | Pros | Cons | Decision |
| :--- | :--- | :--- | :---: |
| **A. DX12 Offscreen `wgpu` + Premultiplied Alpha + Win32 `UpdateLayeredWindow(ULW_ALPHA)`** *(Current)* | True per-pixel alpha with zero white halos; works reliably across Win10/11 with `WS_EX_TRANSPARENT` click-through; decoupled from DWM swapchain quirks. | Requires GPU→CPU staging readback per rendered frame (currently synchronous `poll(Wait)`). | **Selected** (with `REQ-010` ping-pong readback proposed) |
| **B. DirectComposition (`IDCompositionDevice` + `DXGI_ALPHA_MODE_PREMULTIPLIED`)** | Zero CPU readback. | Complex `wgpu` interop (`SwapChain` creation outside `wgpu` surface abstraction), fragile across driver/DPI changes. | Deferred |

## 3. Multi-Monitor Static Wallpaper API

| Option | Pros | Cons | Decision |
| :--- | :--- | :--- | :---: |
| **A. Official `IDesktopWallpaper` COM Interface** *(Current)* | Native per-monitor wallpaper assignment; zero registry writes; zero AV heuristics; preserves user themes. | Static images only (requires WIC transcode for HEIC/AVIF/WebP). | **Selected** |
| **B. Legacy `SystemParametersInfoW(SPI_SETDESKWALLPAPER)` + Registry `HKCU\Control Panel\Desktop`** | Simple single call. | Cannot assign distinct wallpapers per monitor; writes registry keys directly. | Fallback only |

## 4. Skinning & Binary Parsing Kernel

| Option | Pros | Cons | Decision |
| :--- | :--- | :--- | :---: |
| **A. Zig `0.15.2` Static Library (`doll_core.lib`) with `@Vector(4, f32)` SIMD** *(Current)* | Explicit SIMD (~`0.05 ms/frame` for 1,149 verts); pure-Zig zlib (zero C `zlib` dependency); clean C ABI boundary wrapped in Rust RAII `Drop`. | Requires Zig `0.15.2` installed alongside Rust to build from source. | **Selected** |
| **B. Pure Rust (`flate2` + `glam`)** | Single-language toolchain. | Would discard already-verified 903/903 asset parser and SIMD kernel. | Not needed |
