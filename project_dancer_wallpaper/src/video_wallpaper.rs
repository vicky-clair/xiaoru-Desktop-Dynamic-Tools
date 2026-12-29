//! Windows 10 / 11 原生硬件解码动态视频壁纸引擎（Media Foundation `IMFMediaEngine` + `WorkerW` 桌面底层）。
//! - 零外部依赖（不打包 FFmpeg），直接调用系统自带 DXVA/D3D11 硬件解码播放 `.mp4 / .m4v / .mov / .wmv / .mkv / .webm`；
//! - 兼容 Windows 10 与 Windows 11（含 24H2 新版 `Progman` 结构）桌面 `WorkerW` 图层挂载，不遮挡桌面图标与 3D 人偶；
//! - 完整支持全部 5 种缩放适配模式（`填充 / 适应 / 拉伸 / 居中 / 跨区`），通过 `IMFMediaEngineEx::UpdateVideoStream` 实时切换无黑屏重启；
//! - 与现有静态壁纸完全解耦：切回静态图或退出程序时立即销毁视频子窗口并刷新桌面，零残留、零冲突。

use crate::dcomp::DisplayMonitor;
use crate::wallpaper::{MonitorWallpaperMode, WallpaperFit};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};
use windows::Win32::Foundation::{
    BOOL, ERROR_CLASS_ALREADY_EXISTS, GetLastError, HWND, LPARAM, LRESULT, RECT,
    RPC_E_CHANGED_MODE, S_FALSE, S_OK, WPARAM,
};
use windows::Win32::Graphics::Gdi::{
    BLACK_BRUSH, GetStockObject, HBRUSH, InvalidateRect, UpdateWindow,
};
use windows::Win32::Media::MediaFoundation::{
    CLSID_MFMediaEngineClassFactory, IMFMediaEngine, IMFMediaEngineClassFactory, IMFMediaEngineEx,
    IMFMediaEngineNotify, IMFMediaEngineNotify_Impl, MF_MEDIA_ENGINE_CALLBACK,
    MF_MEDIA_ENGINE_EVENT_CANPLAY, MF_MEDIA_ENGINE_EVENT_ERROR, MF_MEDIA_ENGINE_EVENT_FORMATCHANGE,
    MF_MEDIA_ENGINE_EVENT_LOADEDDATA, MF_MEDIA_ENGINE_EVENT_LOADEDMETADATA,
    MF_MEDIA_ENGINE_PLAYBACK_HWND, MF_VERSION, MFARGB, MFCreateAttributes, MFSTARTUP_NOSOCKET,
    MFStartup, MFVideoNormalizedRect,
};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, EnumWindows, FindWindowExW, FindWindowW,
    GetSystemMetrics, IsWindow, RegisterClassW, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN,
    SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN, SMTO_NORMAL, SW_SHOWNA, SWP_NOACTIVATE, SWP_NOZORDER,
    SendMessageTimeoutW, SetParent, SetWindowPos, ShowWindow, WNDCLASSW, WS_CHILD, WS_CLIPCHILDREN,
    WS_CLIPSIBLINGS, WS_DISABLED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_VISIBLE,
};
use windows::core::{BSTR, IUnknown, Interface, PCWSTR, w};

const VIDEO_WND_CLASS: PCWSTR = w!("XiaoruDesktopVideoWallpaperHost");
static REGISTER_CLASS_RESULT: OnceLock<Result<(), String>> = OnceLock::new();
static MF_INIT_RESULT: OnceLock<Result<(), String>> = OnceLock::new();

/// Media Foundation 异步回调实现（监听元数据就绪、尺寸变更及异步解码错误事件）。
#[windows::core::implement(IMFMediaEngineNotify)]
struct VideoEngineNotify {
    needs_layout: Arc<AtomicBool>,
    has_error: Arc<AtomicBool>,
}

impl IMFMediaEngineNotify_Impl for VideoEngineNotify_Impl {
    fn EventNotify(&self, event: u32, _param1: usize, _param2: u32) -> windows::core::Result<()> {
        if event == MF_MEDIA_ENGINE_EVENT_LOADEDMETADATA.0 as u32
            || event == MF_MEDIA_ENGINE_EVENT_LOADEDDATA.0 as u32
            || event == MF_MEDIA_ENGINE_EVENT_CANPLAY.0 as u32
            || event == MF_MEDIA_ENGINE_EVENT_FORMATCHANGE.0 as u32
        {
            self.needs_layout.store(true, Ordering::Release);
        } else if event == MF_MEDIA_ENGINE_EVENT_ERROR.0 as u32 {
            self.has_error.store(true, Ordering::Release);
            self.needs_layout.store(false, Ordering::Release);
        }
        Ok(())
    }
}

/// 单个显示器（或跨屏区域）上的原生视频壁纸播放槽（支持就地复用切换视频源，杜绝反复重建引擎导致的内存与线程泄漏）。
struct VideoSlot {
    hwnd: HWND,
    x: i32,
    y: i32,
    width: i32,
    height: i32,
    engine: Option<IMFMediaEngine>,
    engine_ex: Option<IMFMediaEngineEx>,
    _notify: IUnknown,
    needs_layout: Arc<AtomicBool>,
    has_error: Arc<AtomicBool>,
    layout_retries: u8,
    path: PathBuf,
}

impl VideoSlot {
    /// 就地切换当前播放槽的视频源（复用同一个 `HWND` 与 `IMFMediaEngine` 实例，零新线程、零句柄泄漏）。
    fn switch_source(
        &mut self,
        path: &Path,
        fit: WallpaperFit,
        paused: bool,
    ) -> Result<(), String> {
        let Some(engine) = &self.engine else {
            return Err("视频引擎已关闭".to_string());
        };
        unsafe {
            let _ = engine.Pause();
            let _ = engine.SetMuted(true);
            let _ = engine.SetVolume(0.0);
            let _ = engine.SetLoop(true);
            let _ = engine.SetAutoPlay(!paused);

            let clean_path = normalize_mf_path(path);
            let bstr = BSTR::from(clean_path.as_str());
            engine
                .SetSource(&bstr)
                .map_err(|e| format!("切换视频壁纸失败 ({}): {e}", path.display()))?;
            let _ = engine.SetMuted(true);
            let _ = engine.SetVolume(0.0);
            let _ = engine.Load();
            if !paused {
                let _ = engine.Play();
            }
        }
        self.path = path.to_path_buf();
        self.has_error.store(false, Ordering::Release);
        self.layout_retries = 0;
        self.needs_layout.store(true, Ordering::Release);
        let _ = self.apply_fit(fit);
        Ok(())
    }

    /// 根据当前 `WallpaperFit` 与视频原始分辨率，调用 `IMFMediaEngineEx::UpdateVideoStream` 实时更新画面裁剪与缩放。
    /// 返回 `true` 表示已完成有效布局更新，`false` 表示视频元数据尚未就绪需稍后重试。
    fn apply_fit(&self, fit: WallpaperFit) -> bool {
        let (Some(engine), Some(ex)) = (&self.engine, &self.engine_ex) else {
            return true;
        };
        let mut vid_w = 0u32;
        let mut vid_h = 0u32;
        unsafe {
            // 元数据/拓扑就绪后再次强制静音与零音量，彻底杜绝带音轨的 .mp4 视频壁纸漏音
            let _ = engine.SetMuted(true);
            let _ = engine.SetVolume(0.0);
            let border = MFARGB {
                rgbBlue: 0,
                rgbGreen: 0,
                rgbRed: 0,
                rgbAlpha: 255,
            };
            if fit == WallpaperFit::Stretch {
                let (src, dst) = compute_video_stream_layout(
                    self.width,
                    self.height,
                    self.width.max(1) as u32,
                    self.height.max(1) as u32,
                    fit,
                );
                let _ = ex.UpdateVideoStream(Some(&src), Some(&dst), Some(&border));
                return true;
            }
            if engine
                .GetNativeVideoSize(Some(&mut vid_w), Some(&mut vid_h))
                .is_err()
                || vid_w == 0
                || vid_h == 0
            {
                return false;
            }
            let (src, dst) =
                compute_video_stream_layout(self.width, self.height, vid_w, vid_h, fit);
            let _ = ex.UpdateVideoStream(Some(&src), Some(&dst), Some(&border));
            true
        }
    }
}

impl Drop for VideoSlot {
    fn drop(&mut self) {
        unsafe {
            // 先清空视频源、停止并 Shutdown，再释放 COM 接口引用，最后销毁窗口，避免 Media Foundation 残留内部句柄与线程
            if let Some(engine) = &self.engine {
                let _ = engine.Pause();
                let empty = BSTR::new();
                let _ = engine.SetSource(&empty);
                let _ = engine.Shutdown();
            }
            self.engine_ex = None;
            self.engine = None;
            if !self.hwnd.0.is_null() {
                let _ = DestroyWindow(self.hwnd);
                self.hwnd = HWND::default();
            }
        }
    }
}

/// 屏幕绝对像素矩形 `(left, top, right, bottom)`。
pub type ScreenRect = (i32, i32, i32, i32);

/// 多显示器动态视频壁纸管理器（按需激活，静态壁纸模式下保持完全空置）。
#[derive(Default)]
pub struct VideoWallpaperManager {
    workerw: Option<HWND>,
    slots: Vec<VideoSlot>,
    mode: Option<MonitorWallpaperMode>,
    fit: WallpaperFit,
    paused: bool,
}

impl Drop for VideoWallpaperManager {
    fn drop(&mut self) {
        self.stop_all();
    }
}

impl VideoWallpaperManager {
    pub fn new() -> Self {
        Self::default()
    }

    /// 当前是否有正在运行的动态视频壁纸。
    pub fn is_active(&self) -> bool {
        !self.slots.is_empty()
    }

    /// 返回当前视频层生效的多屏分发模式。
    pub fn active_mode(&self) -> Option<MonitorWallpaperMode> {
        if self.slots.is_empty() {
            None
        } else {
            self.mode
        }
    }

    /// 停止并销毁全部视频壁纸子窗口，立即还原下方的系统静态壁纸。
    pub fn stop_all(&mut self) {
        if self.slots.is_empty() {
            return;
        }
        self.slots.clear();
        self.mode = None;
        if let Some(w) = self.workerw {
            unsafe {
                let _ = InvalidateRect(w, None, true);
                let _ = UpdateWindow(w);
            }
        }
    }

    /// 暂停或恢复全部动态视频壁纸（用于全屏游戏/视频自动节能）。
    pub fn set_paused(&mut self, paused: bool) {
        if self.paused == paused {
            return;
        }
        self.paused = paused;
        for slot in &self.slots {
            if let Some(engine) = &slot.engine {
                unsafe {
                    if paused {
                        let _ = engine.Pause();
                    } else {
                        let _ = engine.Play();
                    }
                }
            }
        }
    }

    /// 实时更新全部活跃视频壁纸的缩放适配模式（`填充 / 适应 / 拉伸 / 居中 / 跨区`），无需重启视频。
    pub fn set_fit(&mut self, fit: WallpaperFit) {
        self.fit = fit;
        for slot in &mut self.slots {
            slot.layout_retries = 0;
            if !slot.apply_fit(fit) {
                slot.needs_layout.store(true, Ordering::Release);
            }
        }
    }

    /// 轮询并应用刚加载完元数据的视频槽位缩放布局（零开销原子检查，带重试上限防止异常视频 60 Hz 空转）。
    pub fn sync_layout_if_needed(&mut self) {
        for slot in &mut self.slots {
            if slot.needs_layout.load(Ordering::Acquire) {
                if slot.apply_fit(self.fit) {
                    slot.needs_layout.store(false, Ordering::Release);
                    slot.layout_retries = 0;
                } else {
                    slot.layout_retries = slot.layout_retries.saturating_add(1);
                    if slot.layout_retries >= 60 {
                        // 等待元数据事件重新触发，不再每帧盲目轮询 COM
                        slot.needs_layout.store(false, Ordering::Release);
                    }
                }
            }
        }
    }

    /// 1 Hz 健康巡检：检测异步解码错误或 `explorer.exe` 重启导致的 `WorkerW` / 子窗口失效。
    /// 返回 `Ok(true)` 表示需要重建恢复（例如资源管理器重启），`Err(msg)` 表示视频解码失败已清理。
    pub fn check_health(&mut self) -> Result<bool, String> {
        if self.slots.is_empty() {
            return Ok(false);
        }
        let workerw_dead = self
            .workerw
            .is_some_and(|w| unsafe { !IsWindow(w).as_bool() });
        let any_hwnd_dead = self
            .slots
            .iter()
            .any(|s| unsafe { !IsWindow(s.hwnd).as_bool() });
        if workerw_dead || any_hwnd_dead {
            self.stop_all();
            return Ok(true);
        }
        if let Some(failed) = self
            .slots
            .iter()
            .find(|s| s.has_error.load(Ordering::Acquire))
        {
            let name = failed
                .path
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("video")
                .to_string();
            self.stop_all();
            return Err(format!("视频壁纸解码失败（已自动停止）: {name}"));
        }
        Ok(false)
    }

    /// 为指定显示器矩形列表启动或**就地切换**动态视频壁纸（每项 `(显示器矩形, 视频路径)`）。
    /// 当目标槽位数量与屏幕矩形与当前活跃槽位一致且底层 `HWND` 均仍存活时，直接复用已有 `IMFMediaEngine` + `HWND` 仅切换 `SetSource`，
    /// 彻底避免长时轮播反复重建 COM 解码管线导致的内存/句柄/线程泄漏。
    pub fn apply_slots(
        &mut self,
        assignments: &[(ScreenRect, PathBuf)],
        mode: MonitorWallpaperMode,
        fit: WallpaperFit,
        paused: bool,
    ) -> Result<(), String> {
        self.fit = fit;
        if assignments.is_empty() {
            self.stop_all();
            return Ok(());
        }

        let (vx, vy) = virtual_screen_origin();
        let workerw_alive = self
            .workerw
            .is_some_and(|w| unsafe { IsWindow(w).as_bool() });
        let can_reuse = workerw_alive
            && self.slots.len() == assignments.len()
            && self.slots.iter().zip(assignments.iter()).all(
                |(slot, &((left, top, right, bottom), _))| {
                    (unsafe { IsWindow(slot.hwnd).as_bool() })
                        && !slot.has_error.load(Ordering::Acquire)
                        && slot.x == left - vx
                        && slot.y == top - vy
                        && slot.width == (right - left).max(1)
                        && slot.height == (bottom - top).max(1)
                },
            );

        if can_reuse {
            self.paused = paused;
            self.mode = Some(mode);
            let mut all_ok = true;
            for (slot, (_, path)) in self.slots.iter_mut().zip(assignments.iter()) {
                if slot.switch_source(path, fit, paused).is_err() {
                    all_ok = false;
                    break;
                }
            }
            if all_ok {
                return Ok(());
            }
            // 若极少数情况下原槽位异常，则销毁后重建
        }

        self.stop_all();
        ensure_mf_and_window_class()?;
        let workerw = find_wallpaper_workerw().ok_or_else(|| {
            "未能定位 Windows 桌面 WorkerW 图层（请确认资源管理器正在运行）".to_string()
        })?;
        self.workerw = Some(workerw);
        self.paused = paused;

        let mut created = Vec::with_capacity(assignments.len());

        for &((left, top, right, bottom), ref path) in assignments {
            let x = left - vx;
            let y = top - vy;
            let w = (right - left).max(1);
            let h = (bottom - top).max(1);
            match create_video_slot(workerw, x, y, w, h, path, paused) {
                Ok(slot) => {
                    slot.apply_fit(fit);
                    created.push(slot);
                }
                Err(e) => {
                    created.clear();
                    return Err(e);
                }
            }
        }

        self.slots = created;
        self.mode = Some(mode);
        Ok(())
    }

    /// 根据多显示器策略自动计算每个视频槽位的目标屏幕矩形。
    pub fn build_assignments(
        paths: &[PathBuf],
        mode: MonitorWallpaperMode,
        monitors: &[DisplayMonitor],
    ) -> Vec<(ScreenRect, PathBuf)> {
        if paths.is_empty() {
            return Vec::new();
        }
        let (vx, vy, vw, vh) = virtual_screen_rect();
        if monitors.is_empty() {
            return vec![((vx, vy, vx + vw, vy + vh), paths[0].clone())];
        }

        match mode {
            MonitorWallpaperMode::SpanAcross => {
                vec![((vx, vy, vx + vw, vy + vh), paths[0].clone())]
            }
            MonitorWallpaperMode::PrimaryOnly => {
                let primary = monitors
                    .iter()
                    .find(|m| m.is_primary)
                    .unwrap_or(&monitors[0]);
                vec![(
                    (
                        primary.monitor.left,
                        primary.monitor.top,
                        primary.monitor.right,
                        primary.monitor.bottom,
                    ),
                    paths[0].clone(),
                )]
            }
            MonitorWallpaperMode::SameAll => monitors
                .iter()
                .map(|m| {
                    (
                        (
                            m.monitor.left,
                            m.monitor.top,
                            m.monitor.right,
                            m.monitor.bottom,
                        ),
                        paths[0].clone(),
                    )
                })
                .collect(),
            MonitorWallpaperMode::PerMonitor => monitors
                .iter()
                .enumerate()
                .map(|(i, m)| {
                    let p = &paths[i % paths.len()];
                    (
                        (
                            m.monitor.left,
                            m.monitor.top,
                            m.monitor.right,
                            m.monitor.bottom,
                        ),
                        p.clone(),
                    )
                })
                .collect(),
        }
    }

    /// 返回当前播放中的首个视频路径（供诊断或测试检查）。
    #[allow(dead_code)]
    pub fn first_active_path(&self) -> Option<&Path> {
        self.slots.first().map(|s| s.path.as_path())
    }
}

/// 根据目标屏幕尺寸、视频原生分辨率与 `WallpaperFit` 计算 Media Foundation 源裁剪矩形与目标像素矩形。
pub fn compute_video_stream_layout(
    mon_w: i32,
    mon_h: i32,
    vid_w: u32,
    vid_h: u32,
    fit: WallpaperFit,
) -> (MFVideoNormalizedRect, RECT) {
    let mw = mon_w.max(1);
    let mh = mon_h.max(1);
    let vw = (vid_w.max(1)) as f64;
    let vh = (vid_h.max(1)) as f64;
    let full_src = MFVideoNormalizedRect {
        left: 0.0,
        top: 0.0,
        right: 1.0,
        bottom: 1.0,
    };
    let full_dst = RECT {
        left: 0,
        top: 0,
        right: mw,
        bottom: mh,
    };

    match fit {
        // 拉伸：忽略原始宽高比，完整铺满目标屏幕
        WallpaperFit::Stretch => (full_src, full_dst),

        // 填充 / 跨区：保持原始宽高比等比放大铺满全屏，居中裁掉超出边缘（零黑边、零畸变）
        WallpaperFit::Fill | WallpaperFit::Span => {
            let mon_ar = mw as f64 / mh as f64;
            let vid_ar = vw / vh;
            if (vid_ar - mon_ar).abs() < 1e-4 {
                (full_src, full_dst)
            } else if vid_ar > mon_ar {
                // 视频更宽：裁剪左右
                let keep_w = (mon_ar / vid_ar).clamp(0.01, 1.0);
                let margin = ((1.0 - keep_w) * 0.5) as f32;
                (
                    MFVideoNormalizedRect {
                        left: margin,
                        top: 0.0,
                        right: 1.0 - margin,
                        bottom: 1.0,
                    },
                    full_dst,
                )
            } else {
                // 视频更高（如竖屏视频）：裁剪上下
                let keep_h = (vid_ar / mon_ar).clamp(0.01, 1.0);
                let margin = ((1.0 - keep_h) * 0.5) as f32;
                (
                    MFVideoNormalizedRect {
                        left: 0.0,
                        top: margin,
                        right: 1.0,
                        bottom: 1.0 - margin,
                    },
                    full_dst,
                )
            }
        }

        // 适应：保持原始宽高比完整显示整幅画面，四周留黑边
        WallpaperFit::Fit => {
            let scale = (mw as f64 / vw).min(mh as f64 / vh);
            let dst_w = (vw * scale).round().clamp(1.0, mw as f64) as i32;
            let dst_h = (vh * scale).round().clamp(1.0, mh as f64) as i32;
            let dx = (mw - dst_w) / 2;
            let dy = (mh - dst_h) / 2;
            (
                full_src,
                RECT {
                    left: dx,
                    top: dy,
                    right: dx + dst_w,
                    bottom: dy + dst_h,
                },
            )
        }

        // 居中：按 1:1 原始像素尺寸居中显示（超出屏幕部分自动居中裁剪）
        WallpaperFit::Center => {
            let (src_l, src_r, dst_l, dst_r) = if vw <= mw as f64 {
                let dw = vw.round() as i32;
                let dx = (mw - dw) / 2;
                (0.0f32, 1.0f32, dx, dx + dw)
            } else {
                let keep = (mw as f64 / vw).clamp(0.01, 1.0);
                let m = ((1.0 - keep) * 0.5) as f32;
                (m, 1.0 - m, 0, mw)
            };
            let (src_t, src_b, dst_t, dst_b) = if vh <= mh as f64 {
                let dh = vh.round() as i32;
                let dy = (mh - dh) / 2;
                (0.0f32, 1.0f32, dy, dy + dh)
            } else {
                let keep = (mh as f64 / vh).clamp(0.01, 1.0);
                let m = ((1.0 - keep) * 0.5) as f32;
                (m, 1.0 - m, 0, mh)
            };
            (
                MFVideoNormalizedRect {
                    left: src_l,
                    top: src_t,
                    right: src_r,
                    bottom: src_b,
                },
                RECT {
                    left: dst_l,
                    top: dst_t,
                    right: dst_r,
                    bottom: dst_b,
                },
            )
        }
    }
}

unsafe extern "system" fn video_host_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

fn ensure_mf_and_window_class() -> Result<(), String> {
    MF_INIT_RESULT
        .get_or_init(|| unsafe {
            // UI 主线程由 winit/tray/Shell 初始化为 STA；此处显式校验返回码，放行 S_OK/S_FALSE/RPC_E_CHANGED_MODE
            let hr = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            if hr != S_OK && hr != S_FALSE && hr != RPC_E_CHANGED_MODE {
                return Err(format!("初始化 COM 线程套间失败: {hr:?}"));
            }
            MFStartup(MF_VERSION, MFSTARTUP_NOSOCKET)
                .map_err(|e| format!("初始化 Windows Media Foundation 失败: {e}"))
        })
        .clone()?;

    REGISTER_CLASS_RESULT
        .get_or_init(|| unsafe {
            let hinst = GetModuleHandleW(None).unwrap_or_default();
            let wc = WNDCLASSW {
                lpfnWndProc: Some(video_host_wnd_proc),
                hInstance: hinst.into(),
                hbrBackground: HBRUSH(GetStockObject(BLACK_BRUSH).0),
                lpszClassName: VIDEO_WND_CLASS,
                ..Default::default()
            };
            if RegisterClassW(&wc) == 0 {
                let err = GetLastError();
                if err != ERROR_CLASS_ALREADY_EXISTS {
                    return Err(format!("注册视频壁纸窗口类失败: {err:?}"));
                }
            }
            Ok(())
        })
        .clone()
}

/// 局部 RAII 窗口守卫：确保 `create_video_slot` 任意中间步骤报错提前返回时自动销毁已创建的子窗口，杜绝黑屏孤儿窗口。
struct HwndGuard(HWND);

impl HwndGuard {
    fn take(mut self) -> HWND {
        let h = self.0;
        self.0 = HWND::default();
        h
    }
}

impl Drop for HwndGuard {
    fn drop(&mut self) {
        if !self.0.0.is_null() {
            unsafe {
                let _ = DestroyWindow(self.0);
            }
        }
    }
}

fn create_video_slot(
    workerw: HWND,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    path: &Path,
    paused: bool,
) -> Result<VideoSlot, String> {
    unsafe {
        let hinst = GetModuleHandleW(None).unwrap_or_default();
        let hwnd = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            VIDEO_WND_CLASS,
            w!("XiaoruVideoWallpaper"),
            WS_CHILD | WS_VISIBLE | WS_DISABLED | WS_CLIPSIBLINGS | WS_CLIPCHILDREN,
            x,
            y,
            w,
            h,
            workerw,
            None,
            hinst,
            None,
        )
        .map_err(|e| format!("创建视频壁纸承载窗口失败: {e}"))?;
        let hwnd_guard = HwndGuard(hwnd);

        let _ = SetParent(hwnd_guard.0, workerw);
        let _ = SetWindowPos(
            hwnd_guard.0,
            HWND::default(),
            x,
            y,
            w,
            h,
            SWP_NOZORDER | SWP_NOACTIVATE,
        );
        let _ = ShowWindow(hwnd_guard.0, SW_SHOWNA);

        let needs_layout = Arc::new(AtomicBool::new(true));
        let has_error = Arc::new(AtomicBool::new(false));
        let notify_obj: IMFMediaEngineNotify = VideoEngineNotify {
            needs_layout: needs_layout.clone(),
            has_error: has_error.clone(),
        }
        .into();
        let notify_unk: IUnknown = notify_obj
            .cast()
            .map_err(|e| format!("转换 MediaEngine 回调接口失败: {e}"))?;

        let mut attrs_opt = None;
        MFCreateAttributes(&mut attrs_opt, 4)
            .map_err(|e| format!("创建 Media Foundation 属性集失败: {e}"))?;
        let attrs = attrs_opt.ok_or_else(|| "Media Foundation 属性集为空".to_string())?;
        attrs
            .SetUnknown(&MF_MEDIA_ENGINE_CALLBACK, &notify_unk)
            .map_err(|e| format!("绑定视频回调失败: {e}"))?;
        attrs
            .SetUINT64(
                &MF_MEDIA_ENGINE_PLAYBACK_HWND,
                hwnd_guard.0.0 as usize as u64,
            )
            .map_err(|e| format!("绑定视频渲染 HWND 失败: {e}"))?;

        let factory: IMFMediaEngineClassFactory =
            CoCreateInstance(&CLSID_MFMediaEngineClassFactory, None, CLSCTX_INPROC_SERVER)
                .map_err(|e| format!("创建 MediaEngine 工厂失败: {e}"))?;
        let engine = factory
            .CreateInstance(0, &attrs)
            .map_err(|e| format!("创建硬件视频解码引擎失败: {e}"))?;
        let engine_ex = engine.cast::<IMFMediaEngineEx>().ok();

        // 立刻移交进 VideoSlot（受 Drop 保护），此后 SetSource 若出错将自动执行 Shutdown + DestroyWindow
        let slot = VideoSlot {
            hwnd: hwnd_guard.take(),
            x,
            y,
            width: w,
            height: h,
            engine: Some(engine),
            engine_ex,
            _notify: notify_unk,
            needs_layout,
            has_error,
            layout_retries: 0,
            path: path.to_path_buf(),
        };

        if let Some(eng) = &slot.engine {
            let _ = eng.SetMuted(true);
            let _ = eng.SetVolume(0.0);
            let _ = eng.SetLoop(true);
            let _ = eng.SetAutoPlay(!paused);

            let clean_path = normalize_mf_path(path);
            let bstr = BSTR::from(clean_path.as_str());
            eng.SetSource(&bstr)
                .map_err(|e| format!("加载视频壁纸失败 ({}): {e}", path.display()))?;
            let _ = eng.SetMuted(true);
            let _ = eng.SetVolume(0.0);
            let _ = eng.Load();
            if !paused {
                let _ = eng.Play();
            }
        }

        Ok(slot)
    }
}

/// 剥离 Windows 扩展路径前缀 `\\?\`（Media Foundation `SetSource` 在部分系统上不接受扩展 UNC 前缀）。
fn strip_unc_prefix(raw: &str) -> String {
    raw.strip_prefix(r"\\?\").unwrap_or(raw).to_string()
}

/// 规范化本地视频路径，去除可能影响 Media Foundation 解析的 `\\?\` 扩展前缀。
fn normalize_mf_path(path: &Path) -> String {
    let raw = path
        .canonicalize()
        .unwrap_or_else(|_| path.to_path_buf())
        .to_string_lossy()
        .to_string();
    strip_unc_prefix(&raw)
}

fn virtual_screen_origin() -> (i32, i32) {
    unsafe {
        (
            GetSystemMetrics(SM_XVIRTUALSCREEN),
            GetSystemMetrics(SM_YVIRTUALSCREEN),
        )
    }
}

fn virtual_screen_rect() -> (i32, i32, i32, i32) {
    unsafe {
        (
            GetSystemMetrics(SM_XVIRTUALSCREEN),
            GetSystemMetrics(SM_YVIRTUALSCREEN),
            GetSystemMetrics(SM_CXVIRTUALSCREEN).max(1),
            GetSystemMetrics(SM_CYVIRTUALSCREEN).max(1),
        )
    }
}

/// 定位 Windows 10 与 Windows 11（含 24H2）桌面图标层下方的 `WorkerW` 渲染宿主窗口。
fn find_wallpaper_workerw() -> Option<HWND> {
    unsafe {
        let progman = FindWindowW(w!("Progman"), PCWSTR::null()).ok()?;
        if progman.0.is_null() {
            return None;
        }
        let mut result: usize = 0;
        let _ = SendMessageTimeoutW(
            progman,
            0x052C,
            WPARAM(0x000D),
            LPARAM(0x0001),
            SMTO_NORMAL,
            1000,
            Some(&mut result),
        );
        let _ = SendMessageTimeoutW(
            progman,
            0x052C,
            WPARAM(0),
            LPARAM(0),
            SMTO_NORMAL,
            1000,
            Some(&mut result),
        );

        // 1. 优先检查 Windows 11 24H2+ 结构：SHELLDLL_DefView 与 WorkerW 均为 Progman 的直接子窗口
        //    必须先于 EnumWindows 执行，防止 EnumWindows 误命中 Progman 后取到无关顶层 WorkerW
        if let Ok(def_view) = FindWindowExW(
            progman,
            HWND::default(),
            w!("SHELLDLL_DefView"),
            PCWSTR::null(),
        ) && !def_view.0.is_null()
            && let Ok(child_worker) =
                FindWindowExW(progman, HWND::default(), w!("WorkerW"), PCWSTR::null())
            && !child_worker.0.is_null()
        {
            return Some(child_worker);
        }

        // 2. Windows 10 & Windows 11 <= 23H2：顶层 EnumWindows 找到含 SHELLDLL_DefView 的窗口（跳过 Progman），其后的顶层 WorkerW 即壁纸层
        let mut ctx = EnumWorkerCtx {
            progman,
            found: HWND::default(),
        };
        let _ = EnumWindows(
            Some(enum_find_workerw_proc),
            LPARAM((&mut ctx as *mut EnumWorkerCtx) as isize),
        );
        if !ctx.found.0.is_null() {
            return Some(ctx.found);
        }

        // 兜底：若系统未拆出独立 WorkerW，则退回 Progman
        Some(progman)
    }
}

struct EnumWorkerCtx {
    progman: HWND,
    found: HWND,
}

unsafe extern "system" fn enum_find_workerw_proc(top_hwnd: HWND, lparam: LPARAM) -> BOOL {
    unsafe {
        let ctx = lparam.0 as *mut EnumWorkerCtx;
        if ctx.is_null() || top_hwnd == (*ctx).progman {
            return BOOL(1);
        }
        if let Ok(def_view) = FindWindowExW(
            top_hwnd,
            HWND::default(),
            w!("SHELLDLL_DefView"),
            PCWSTR::null(),
        ) && !def_view.0.is_null()
            && let Ok(workerw) =
                FindWindowExW(HWND::default(), top_hwnd, w!("WorkerW"), PCWSTR::null())
            && !workerw.0.is_null()
        {
            (*ctx).found = workerw;
            return BOOL(0);
        }
        BOOL(1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mf_path_normalization_strips_unc_prefix() {
        assert_eq!(
            strip_unc_prefix(r"\\?\C:\Wallpapers\demo.mp4"),
            r"C:\Wallpapers\demo.mp4"
        );
        assert_eq!(
            strip_unc_prefix(r"C:\Wallpapers\demo.mp4"),
            r"C:\Wallpapers\demo.mp4"
        );
        // 真实临时文件经 canonicalize() 后在 Windows 上会带 \\?\ 前缀，验证 normalize_mf_path 能正确剥离
        let tmp = std::env::temp_dir().join("xddt_mf_path_norm_test.mp4");
        let _ = std::fs::write(&tmp, b"dummy");
        let normalized = normalize_mf_path(&tmp);
        let _ = std::fs::remove_file(&tmp);
        assert!(
            !normalized.starts_with(r"\\?\"),
            "规范化路径不应残留 \\\\?\\ 前缀: {normalized}"
        );
    }

    #[test]
    fn compute_video_stream_layout_covers_all_fit_modes() {
        // 竖屏 1080x1920 视频播放到 1920x1080 横屏显示器
        let (src_fill, dst_fill) =
            compute_video_stream_layout(1920, 1080, 1080, 1920, WallpaperFit::Fill);
        assert_eq!(dst_fill.right - dst_fill.left, 1920);
        assert_eq!(dst_fill.bottom - dst_fill.top, 1080);
        assert!(
            src_fill.top > 0.3 && src_fill.bottom < 0.7,
            "填充应裁切上下"
        );

        let (src_fit, dst_fit) =
            compute_video_stream_layout(1920, 1080, 1080, 1920, WallpaperFit::Fit);
        assert_eq!(src_fit.top, 0.0);
        assert_eq!(dst_fit.bottom - dst_fit.top, 1080);
        assert!(
            dst_fit.right - dst_fit.left < 700,
            "适应应保持竖屏比例居中留黑边"
        );

        let (src_stretch, dst_stretch) =
            compute_video_stream_layout(1920, 1080, 1080, 1920, WallpaperFit::Stretch);
        assert_eq!(src_stretch.left, 0.0);
        assert_eq!(src_stretch.top, 0.0);
        assert_eq!(src_stretch.right, 1.0);
        assert_eq!(src_stretch.bottom, 1.0);
        assert_eq!(dst_stretch.right, 1920);
        assert_eq!(dst_stretch.bottom, 1080);

        // 小视频 1280x720 居中到 1920x1080 显示器
        let (_, dst_center) =
            compute_video_stream_layout(1920, 1080, 1280, 720, WallpaperFit::Center);
        assert_eq!(dst_center.left, 320);
        assert_eq!(dst_center.top, 180);
        assert_eq!(dst_center.right - dst_center.left, 1280);
        assert_eq!(dst_center.bottom - dst_center.top, 720);
    }

    #[test]
    fn build_assignments_handles_all_monitor_modes() {
        let mons = vec![
            DisplayMonitor {
                index: 0,
                monitor: RECT {
                    left: 0,
                    top: 0,
                    right: 1920,
                    bottom: 1080,
                },
                work: RECT {
                    left: 0,
                    top: 0,
                    right: 1920,
                    bottom: 1040,
                },
                is_primary: true,
            },
            DisplayMonitor {
                index: 1,
                monitor: RECT {
                    left: 1920,
                    top: 0,
                    right: 3840,
                    bottom: 1080,
                },
                work: RECT {
                    left: 1920,
                    top: 0,
                    right: 3840,
                    bottom: 1040,
                },
                is_primary: false,
            },
        ];
        let a = PathBuf::from("a.mp4");
        let b = PathBuf::from("b.mp4");

        let per = VideoWallpaperManager::build_assignments(
            &[a.clone(), b.clone()],
            MonitorWallpaperMode::PerMonitor,
            &mons,
        );
        assert_eq!(per.len(), 2);
        assert_eq!(per[0].1, a);
        assert_eq!(per[1].1, b);

        let same = VideoWallpaperManager::build_assignments(
            &[a.clone(), b.clone()],
            MonitorWallpaperMode::SameAll,
            &mons,
        );
        assert_eq!(same.len(), 2);
        assert_eq!(same[0].1, a);
        assert_eq!(same[1].1, a);

        let prim = VideoWallpaperManager::build_assignments(
            std::slice::from_ref(&a),
            MonitorWallpaperMode::PrimaryOnly,
            &mons,
        );
        assert_eq!(prim.len(), 1);
        assert_eq!(prim[0].0, (0, 0, 1920, 1080));
    }

    #[test]
    fn real_mf_engine_update_video_stream_smoke() {
        let Ok(sample_str) = std::env::var("XDDT_TEST_MP4") else {
            eprintln!("[skip] real_mf_engine_update_video_stream_smoke: XDDT_TEST_MP4 not set");
            return;
        };
        let sample = Path::new(&sample_str);
        if !sample.exists() {
            eprintln!(
                "[skip] real_mf_engine_update_video_stream_smoke: file not found ({})",
                sample.display()
            );
            return;
        }
        ensure_mf_and_window_class().unwrap();
        unsafe {
            let hinst = GetModuleHandleW(None).unwrap_or_default();
            let hwnd = CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                VIDEO_WND_CLASS,
                w!("XiaoruVideoTest"),
                WS_DISABLED,
                0,
                0,
                320,
                180,
                HWND::default(),
                None,
                hinst,
                None,
            )
            .unwrap();
            let ready = Arc::new(AtomicBool::new(false));
            let has_err = Arc::new(AtomicBool::new(false));
            let notify_obj: IMFMediaEngineNotify = VideoEngineNotify {
                needs_layout: ready.clone(),
                has_error: has_err,
            }
            .into();
            let notify_unk: IUnknown = notify_obj.cast().unwrap();
            let mut attrs_opt = None;
            MFCreateAttributes(&mut attrs_opt, 4).unwrap();
            let attrs = attrs_opt.unwrap();
            attrs
                .SetUnknown(&MF_MEDIA_ENGINE_CALLBACK, &notify_unk)
                .unwrap();
            attrs
                .SetUINT64(&MF_MEDIA_ENGINE_PLAYBACK_HWND, hwnd.0 as usize as u64)
                .unwrap();
            let factory: IMFMediaEngineClassFactory =
                CoCreateInstance(&CLSID_MFMediaEngineClassFactory, None, CLSCTX_INPROC_SERVER)
                    .unwrap();
            let engine = factory.CreateInstance(0, &attrs).unwrap();
            let ex: IMFMediaEngineEx = engine.cast().unwrap();
            let _ = engine.SetMuted(true);
            let bstr = BSTR::from(normalize_mf_path(sample).as_str());
            engine.SetSource(&bstr).unwrap();

            for _ in 0..40 {
                if ready.load(Ordering::Acquire) {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            let mut vw = 0u32;
            let mut vh = 0u32;
            let size_res = engine.GetNativeVideoSize(Some(&mut vw), Some(&mut vh));
            let (src, dst) = compute_video_stream_layout(
                1920,
                1080,
                vw.max(1920),
                vh.max(1080),
                WallpaperFit::Stretch,
            );
            let border = MFARGB {
                rgbBlue: 0,
                rgbGreen: 0,
                rgbRed: 0,
                rgbAlpha: 255,
            };
            let upd_res = ex.UpdateVideoStream(Some(&src), Some(&dst), Some(&border));
            eprintln!(
                "MF smoke: ready={}, size={:?} ({}x{}), UpdateVideoStream={:?}",
                ready.load(Ordering::Acquire),
                size_res,
                vw,
                vh,
                upd_res
            );
            let _ = engine.Shutdown();
            let _ = DestroyWindow(hwnd);
            assert!(upd_res.is_ok(), "UpdateVideoStream 失败: {:?}", upd_res);
        }
    }
}
