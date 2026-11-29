//! Windows 10 / 11 原生硬件解码动态视频壁纸引擎（Media Foundation `IMFMediaEngine` + `WorkerW` 桌面底层）。
//! - 零外部依赖（不打包 FFmpeg），直接调用系统自带 DXVA/D3D11 硬件解码播放 `.mp4 / .m4v / .mov / .wmv / .mkv / .webm`；
//! - 兼容 Windows 10 与 Windows 11（含 24H2 新版 `Progman` 结构）桌面 `WorkerW` 图层挂载，不遮挡桌面图标与 3D 人偶；
//! - 与现有静态壁纸完全解耦：切回静态图或退出程序时立即销毁视频子窗口并刷新桌面，零残留、零冲突。

use crate::dcomp::DisplayMonitor;
use crate::wallpaper::MonitorWallpaperMode;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::Once;
use std::sync::atomic::{AtomicBool, Ordering};
use windows::Win32::Foundation::{BOOL, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BLACK_BRUSH, GetStockObject, HBRUSH, InvalidateRect, UpdateWindow,
};
use windows::Win32::Media::MediaFoundation::{
    CLSID_MFMediaEngineClassFactory, IMFMediaEngine, IMFMediaEngineClassFactory,
    IMFMediaEngineNotify, IMFMediaEngineNotify_Impl, MF_MEDIA_ENGINE_CALLBACK,
    MF_MEDIA_ENGINE_EVENT_CANPLAY, MF_MEDIA_ENGINE_EVENT_LOADEDDATA, MF_MEDIA_ENGINE_PLAYBACK_HWND,
    MF_VERSION, MFCreateAttributes, MFSTARTUP_NOSOCKET, MFStartup,
};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, EnumWindows, FindWindowExW, FindWindowW,
    GetSystemMetrics, RegisterClassW, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN,
    SM_YVIRTUALSCREEN, SMTO_NORMAL, SW_SHOWNA, SWP_NOACTIVATE, SWP_NOZORDER, SendMessageTimeoutW,
    SetParent, SetWindowPos, ShowWindow, WNDCLASSW, WS_CHILD, WS_CLIPCHILDREN, WS_CLIPSIBLINGS,
    WS_DISABLED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_VISIBLE,
};
use windows::core::{BSTR, IUnknown, Interface, PCWSTR, w};

const VIDEO_WND_CLASS: PCWSTR = w!("XiaoruDesktopVideoWallpaperHost");
static REGISTER_CLASS_ONCE: Once = Once::new();
static MF_INIT_ONCE: Once = Once::new();

/// Media Foundation 异步回调实现（必须提供给 `IMFMediaEngine` 以正常驱动播放状态机）。
#[windows::core::implement(IMFMediaEngineNotify)]
struct VideoEngineNotify {
    ready: Arc<AtomicBool>,
}

impl IMFMediaEngineNotify_Impl for VideoEngineNotify_Impl {
    fn EventNotify(&self, event: u32, _param1: usize, _param2: u32) -> windows::core::Result<()> {
        if event == MF_MEDIA_ENGINE_EVENT_LOADEDDATA.0 as u32
            || event == MF_MEDIA_ENGINE_EVENT_CANPLAY.0 as u32
        {
            self.ready.store(true, Ordering::Relaxed);
        }
        Ok(())
    }
}

/// 单个显示器（或跨屏区域）上的原生视频壁纸播放槽。
struct VideoSlot {
    hwnd: HWND,
    engine: IMFMediaEngine,
    _notify: IUnknown,
    _ready: Arc<AtomicBool>,
    path: PathBuf,
}

impl Drop for VideoSlot {
    fn drop(&mut self) {
        unsafe {
            let _ = self.engine.Pause();
            let _ = self.engine.Shutdown();
            if !self.hwnd.0.is_null() {
                let _ = DestroyWindow(self.hwnd);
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

    /// 停止并销毁全部视频壁纸子窗口，立即还原下方的系统静态壁纸。
    pub fn stop_all(&mut self) {
        if self.slots.is_empty() {
            return;
        }
        self.slots.clear();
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
            unsafe {
                if paused {
                    let _ = slot.engine.Pause();
                } else {
                    let _ = slot.engine.Play();
                }
            }
        }
    }

    /// 为指定显示器矩形列表启动动态视频壁纸（每项 `(显示器矩形, 视频路径)`）。
    /// 支持 `SameAll`、`PerMonitor`、`SpanAcross`、`PrimaryOnly` 以及混合静/动态多屏场景。
    pub fn apply_slots(
        &mut self,
        assignments: &[(ScreenRect, PathBuf)],
        paused: bool,
    ) -> Result<(), String> {
        // 先停止旧槽位，避免残留窗口或硬件解码器堆积
        self.stop_all();
        if assignments.is_empty() {
            return Ok(());
        }

        ensure_mf_and_window_class()?;
        let workerw = find_wallpaper_workerw().ok_or_else(|| {
            "未能定位 Windows 桌面 WorkerW 图层（请确认资源管理器正在运行）".to_string()
        })?;
        self.workerw = Some(workerw);
        self.paused = paused;

        let (vx, vy) = virtual_screen_origin();
        let mut created = Vec::with_capacity(assignments.len());

        for &((left, top, right, bottom), ref path) in assignments {
            let x = left - vx;
            let y = top - vy;
            let w = (right - left).max(1);
            let h = (bottom - top).max(1);
            match create_video_slot(workerw, x, y, w, h, path, paused) {
                Ok(slot) => created.push(slot),
                Err(e) => {
                    // 回滚已创建的槽位，确保无半残窗口
                    created.clear();
                    return Err(e);
                }
            }
        }

        self.slots = created;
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

unsafe extern "system" fn video_host_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

fn ensure_mf_and_window_class() -> Result<(), String> {
    let mut mf_err: Option<String> = None;
    MF_INIT_ONCE.call_once(|| unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        if let Err(e) = MFStartup(MF_VERSION, MFSTARTUP_NOSOCKET) {
            mf_err = Some(format!("初始化 Windows Media Foundation 失败: {e}"));
        }
    });
    if let Some(e) = mf_err {
        return Err(e);
    }

    REGISTER_CLASS_ONCE.call_once(|| unsafe {
        let hinst = GetModuleHandleW(None).unwrap_or_default();
        let wc = WNDCLASSW {
            lpfnWndProc: Some(video_host_wnd_proc),
            hInstance: hinst.into(),
            hbrBackground: HBRUSH(GetStockObject(BLACK_BRUSH).0),
            lpszClassName: VIDEO_WND_CLASS,
            ..Default::default()
        };
        let _ = RegisterClassW(&wc);
    });
    Ok(())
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

        let _ = SetParent(hwnd, workerw);
        let _ = SetWindowPos(
            hwnd,
            HWND::default(),
            x,
            y,
            w,
            h,
            SWP_NOZORDER | SWP_NOACTIVATE,
        );
        let _ = ShowWindow(hwnd, SW_SHOWNA);

        let ready = Arc::new(AtomicBool::new(false));
        let notify_obj: IMFMediaEngineNotify = VideoEngineNotify {
            ready: ready.clone(),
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
            .SetUINT64(&MF_MEDIA_ENGINE_PLAYBACK_HWND, hwnd.0 as usize as u64)
            .map_err(|e| format!("绑定视频渲染 HWND 失败: {e}"))?;

        let factory: IMFMediaEngineClassFactory =
            CoCreateInstance(&CLSID_MFMediaEngineClassFactory, None, CLSCTX_INPROC_SERVER)
                .map_err(|e| format!("创建 MediaEngine 工厂失败: {e}"))?;
        let engine = factory
            .CreateInstance(0, &attrs)
            .map_err(|e| format!("创建硬件视频解码引擎失败: {e}"))?;

        let _ = engine.SetMuted(true);
        let _ = engine.SetLoop(true);
        let _ = engine.SetAutoPlay(!paused);

        let clean_path = normalize_mf_path(path);
        let bstr = BSTR::from(clean_path.as_str());
        engine
            .SetSource(&bstr)
            .map_err(|e| format!("加载视频壁纸失败 ({}): {e}", path.display()))?;
        if !paused {
            let _ = engine.Play();
        }

        Ok(VideoSlot {
            hwnd,
            engine,
            _notify: notify_unk,
            _ready: ready,
            path: path.to_path_buf(),
        })
    }
}

/// 规范化本地视频路径，去除可能影响 Media Foundation 解析的 `\\?\` 扩展前缀。
fn normalize_mf_path(path: &Path) -> String {
    let raw = path
        .canonicalize()
        .unwrap_or_else(|_| path.to_path_buf())
        .to_string_lossy()
        .to_string();
    if let Some(stripped) = raw.strip_prefix(r"\\?\") {
        stripped.to_string()
    } else {
        raw
    }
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
            GetSystemMetrics(SM_CXVIRTUALSCREEN).max(1920),
            GetSystemMetrics(SM_CYVIRTUALSCREEN).max(1080),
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

        // 1. Windows 10 & Windows 11 <= 23H2：顶层 EnumWindows 找到含 SHELLDLL_DefView 的窗口，其后的顶层 WorkerW 即壁纸层
        let mut found = HWND::default();
        let _ = EnumWindows(
            Some(enum_find_workerw_proc),
            LPARAM((&mut found as *mut HWND) as isize),
        );
        if !found.0.is_null() {
            return Some(found);
        }

        // 2. Windows 11 24H2+：SHELLDLL_DefView 与 WorkerW 均为 Progman 的直接子窗口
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

        // 兜底：若系统未拆出独立 WorkerW，则退回 Progman
        Some(progman)
    }
}

unsafe extern "system" fn enum_find_workerw_proc(top_hwnd: HWND, lparam: LPARAM) -> BOOL {
    unsafe {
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
            let out = lparam.0 as *mut HWND;
            if !out.is_null() {
                *out = workerw;
            }
            return BOOL(0);
        }
        BOOL(1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::Foundation::RECT;

    #[test]
    fn mf_path_normalization_strips_unc_prefix() {
        let p = Path::new(r"\\?\C:\Wallpapers\demo.mp4");
        assert_eq!(normalize_mf_path(p), r"C:\Wallpapers\demo.mp4");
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
}
