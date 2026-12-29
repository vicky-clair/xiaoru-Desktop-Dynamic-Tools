//! Windows 10 / 11 原生桌面窗口、多显示器枚举、单实例互斥锁与系统集成层。
//! 全程仅调用微软官方公开 Win32 / DWM / Shell API，不注入系统进程、不挂全局钩子，
//! 确保与系统及其他应用零冲突、杀毒软件零误报。

use std::ffi::c_void;
use windows::Win32::Foundation::{
    BOOL, COLORREF, CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE, HWND, LPARAM, POINT,
    RECT, SIZE,
};
use windows::Win32::Graphics::Dwm::{
    DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND,
    DwmSetWindowAttribute,
};
use windows::Win32::Graphics::Gdi::{
    AC_SRC_ALPHA, AC_SRC_OVER, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION,
    CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DeleteDC, DeleteObject,
    EnumDisplayMonitors, GetDC, GetMonitorInfoW, HBITMAP, HDC, HGDIOBJ, HMONITOR, MONITORINFO,
    ReleaseDC, SelectObject,
};
use windows::Win32::System::ProcessStatus::{
    EmptyWorkingSet, GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS,
};
use windows::Win32::System::Threading::{CreateMutexW, GetCurrentProcess};
use windows::Win32::UI::Shell::{
    QUNS_BUSY, QUNS_RUNNING_D3D_FULL_SCREEN, SHQueryUserNotificationState,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GWL_EXSTYLE, GetWindowLongPtrW, HWND_NOTOPMOST, HWND_TOPMOST, MONITORINFOF_PRIMARY,
    SPI_GETWORKAREA, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
    SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SetWindowLongPtrW, SetWindowPos, SystemParametersInfoW,
    ULW_ALPHA, UpdateLayeredWindow, WS_EX_APPWINDOW, WS_EX_LAYERED, WS_EX_TOOLWINDOW,
    WS_EX_TRANSPARENT,
};
use windows::core::PCWSTR;

/// 单实例命名互斥锁句柄，防止重复启动多个进程互相争夺配置、壁纸与音频资源。
pub struct SingleInstanceGuard {
    handle: HANDLE,
}

impl SingleInstanceGuard {
    /// 尝试获取本用户会话内的单实例锁；若已有实例运行则返回 `None`。
    pub fn acquire() -> Option<Self> {
        let name: Vec<u16> = "Local\\XiaoruDesktopDynamicTools_SingleInstance\0"
            .encode_utf16()
            .collect();
        unsafe {
            let h = CreateMutexW(None, false, PCWSTR(name.as_ptr())).ok()?;
            if GetLastError() == ERROR_ALREADY_EXISTS {
                let _ = CloseHandle(h);
                return None;
            }
            Some(Self { handle: h })
        }
    }
}

impl Drop for SingleInstanceGuard {
    fn drop(&mut self) {
        if !self.handle.is_invalid() {
            unsafe {
                let _ = CloseHandle(self.handle);
            }
        }
    }
}

/// 已连接显示器的完整屏幕与工作区几何信息。
#[derive(Debug, Clone)]
pub struct DisplayMonitor {
    pub index: usize,
    pub monitor: RECT,
    pub work: RECT,
    pub is_primary: bool,
}

impl DisplayMonitor {
    pub fn width(&self) -> i32 {
        (self.work.right - self.work.left).max(1)
    }

    pub fn height(&self) -> i32 {
        (self.work.bottom - self.work.top).max(1)
    }
}

/// 枚举当前系统全部活跃显示器（主显示器固定排在第 0 位）。
pub fn enumerate_monitors() -> Vec<DisplayMonitor> {
    unsafe extern "system" fn enum_cb(
        hmon: HMONITOR,
        _hdc: HDC,
        _rect: *mut RECT,
        data: LPARAM,
    ) -> BOOL {
        let list = unsafe { &mut *(data.0 as *mut Vec<(RECT, RECT, bool)>) };
        let mut mi = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if unsafe { GetMonitorInfoW(hmon, &mut mi).as_bool() } {
            let is_primary = (mi.dwFlags & MONITORINFOF_PRIMARY) != 0;
            list.push((mi.rcMonitor, mi.rcWork, is_primary));
        }
        BOOL(1)
    }

    let mut raw: Vec<(RECT, RECT, bool)> = Vec::new();
    unsafe {
        let _ = EnumDisplayMonitors(
            HDC::default(),
            None,
            Some(enum_cb),
            LPARAM(&mut raw as *mut _ as isize),
        );
    }

    // 主屏排首位，其余按从左到右、从上到下排序
    raw.sort_by(|a, b| {
        b.2.cmp(&a.2)
            .then_with(|| a.0.left.cmp(&b.0.left))
            .then_with(|| a.0.top.cmp(&b.0.top))
    });

    if raw.is_empty()
        && let Some(work) = primary_work_area()
    {
        raw.push((work, work, true));
    }

    raw.into_iter()
        .enumerate()
        .map(|(index, (monitor, work, is_primary))| DisplayMonitor {
            index,
            monitor,
            work,
            is_primary,
        })
        .collect()
}

/// 原子化 Win32 逐像素透明呈现器（`WS_EX_LAYERED` + `UpdateLayeredWindow` + `AC_SRC_ALPHA`）。
pub struct LayeredPresenter {
    hwnd: HWND,
    mem_dc: HDC,
    bitmap: HBITMAP,
    old_obj: HGDIOBJ,
    bits_ptr: *mut u8,
    width: u32,
    height: u32,
}

impl LayeredPresenter {
    pub fn new(hwnd_raw: isize, width: u32, height: u32) -> Result<Self, String> {
        let hwnd = HWND(hwnd_raw as *mut c_void);
        let w = width.max(1);
        let h = height.max(1);
        let (mem_dc, bitmap, old_obj, bits_ptr) = create_dib(w, h)?;
        Ok(Self {
            hwnd,
            mem_dc,
            bitmap,
            old_obj,
            bits_ptr,
            width: w,
            height: h,
        })
    }

    pub fn resize(&mut self, width: u32, height: u32) -> Result<(), String> {
        let w = width.max(1);
        let h = height.max(1);
        if self.width == w && self.height == h {
            return Ok(());
        }
        // 先创建新 DIB 成功后再销毁旧 DIB，确保 GDI 分配失败时原画面不丢失
        let (mem_dc, bitmap, old_obj, bits_ptr) = create_dib(w, h)?;
        if bits_ptr.is_null() {
            return Err("创建 DIBSection 返回空像素指针".to_string());
        }
        self.destroy_dib();
        self.mem_dc = mem_dc;
        self.bitmap = bitmap;
        self.old_obj = old_obj;
        self.bits_ptr = bits_ptr;
        self.width = w;
        self.height = h;
        Ok(())
    }

    pub fn present_bgra(&self, src: &[u8], src_bytes_per_row: usize) {
        let dst_row_bytes = (self.width as usize) * 4;
        if self.bits_ptr.is_null() || src_bytes_per_row < dst_row_bytes {
            return;
        }
        unsafe {
            let dst = std::slice::from_raw_parts_mut(
                self.bits_ptr,
                dst_row_bytes * (self.height as usize),
            );
            for y in 0..(self.height as usize) {
                let s_off = y * src_bytes_per_row;
                let d_off = y * dst_row_bytes;
                if s_off + dst_row_bytes <= src.len() {
                    dst[d_off..d_off + dst_row_bytes]
                        .copy_from_slice(&src[s_off..s_off + dst_row_bytes]);
                }
            }

            let screen_dc = GetDC(HWND::default());
            let size = SIZE {
                cx: self.width as i32,
                cy: self.height as i32,
            };
            let src_pt = POINT { x: 0, y: 0 };
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: 255,
                AlphaFormat: AC_SRC_ALPHA as u8,
            };
            let _ = UpdateLayeredWindow(
                self.hwnd,
                screen_dc,
                None,
                Some(&size),
                self.mem_dc,
                Some(&src_pt),
                COLORREF(0),
                Some(&blend),
                ULW_ALPHA,
            );
            let _ = ReleaseDC(HWND::default(), screen_dc);
        }
    }

    fn destroy_dib(&mut self) {
        unsafe {
            if !self.mem_dc.is_invalid() {
                if !self.old_obj.is_invalid() {
                    let _ = SelectObject(self.mem_dc, self.old_obj);
                }
                if !self.bitmap.is_invalid() {
                    let _ = DeleteObject(self.bitmap);
                }
                let _ = DeleteDC(self.mem_dc);
            }
        }
        self.mem_dc = HDC::default();
        self.bitmap = HBITMAP::default();
        self.old_obj = HGDIOBJ::default();
        self.bits_ptr = std::ptr::null_mut();
    }
}

impl Drop for LayeredPresenter {
    fn drop(&mut self) {
        self.destroy_dib();
    }
}

fn create_dib(width: u32, height: u32) -> Result<(HDC, HBITMAP, HGDIOBJ, *mut u8), String> {
    unsafe {
        let screen_dc = GetDC(HWND::default());
        let mem_dc = CreateCompatibleDC(screen_dc);
        let _ = ReleaseDC(HWND::default(), screen_dc);
        if mem_dc.is_invalid() {
            return Err("CreateCompatibleDC 失败".to_string());
        }

        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width as i32,
                biHeight: -(height as i32),
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };

        let mut bits: *mut c_void = std::ptr::null_mut();
        let bitmap =
            CreateDIBSection(mem_dc, &bmi, DIB_RGB_COLORS, &mut bits, None, 0).map_err(|e| {
                let _ = DeleteDC(mem_dc);
                format!("CreateDIBSection 失败: {e}")
            })?;
        let old_obj = SelectObject(mem_dc, bitmap);
        Ok((mem_dc, bitmap, old_obj, bits as *mut u8))
    }
}

/// 配置 3D 桌面人偶浮窗扩展样式。
pub fn apply_dancer_window_style(hwnd_raw: isize, click_through: bool, always_on_top: bool) {
    unsafe {
        let hwnd = HWND(hwnd_raw as *mut c_void);
        let mut ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        ex |= (WS_EX_TOOLWINDOW.0 | WS_EX_LAYERED.0) as isize;
        ex &= !(WS_EX_APPWINDOW.0 as isize);
        if click_through {
            ex |= WS_EX_TRANSPARENT.0 as isize;
        } else {
            ex &= !(WS_EX_TRANSPARENT.0 as isize);
        }
        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex);

        let z_order = if always_on_top {
            HWND_TOPMOST
        } else {
            HWND_NOTOPMOST
        };
        let _ = SetWindowPos(
            hwnd,
            z_order,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_FRAMECHANGED,
        );
    }
}

/// 修饰迷你托盘控制面板：隐藏任务栏按钮、应用 Win11 系统圆角与明暗模式。
pub fn style_tray_panel(hwnd_raw: isize, dark_mode: bool) {
    unsafe {
        let hwnd = HWND(hwnd_raw as *mut c_void);
        let mut ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        ex |= WS_EX_TOOLWINDOW.0 as isize;
        ex &= !(WS_EX_APPWINDOW.0 as isize);
        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex);

        let corner = DWMWCP_ROUND;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            &corner as *const _ as *const c_void,
            std::mem::size_of_val(&corner) as u32,
        );
        set_panel_dark_mode(hwnd_raw, dark_mode);

        let _ = SetWindowPos(
            hwnd,
            HWND_TOPMOST,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_FRAMECHANGED,
        );
    }
}

/// 动态切换控制面板的 Win11 DWM 深色/浅色标题栏与边框外观。
pub fn set_panel_dark_mode(hwnd_raw: isize, dark_mode: bool) {
    unsafe {
        let hwnd = HWND(hwnd_raw as *mut c_void);
        let dark: i32 = i32::from(dark_mode);
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            &dark as *const _ as *const c_void,
            std::mem::size_of_val(&dark) as u32,
        );
    }
}

/// 动态切换控制面板的置顶状态（打开系统文件/文件夹对话框时临时取消置顶，避免遮挡对话框）。
pub fn set_panel_topmost(hwnd_raw: isize, topmost: bool) {
    unsafe {
        let hwnd = HWND(hwnd_raw as *mut c_void);
        let z_order = if topmost {
            HWND_TOPMOST
        } else {
            HWND_NOTOPMOST
        };
        let _ = SetWindowPos(
            hwnd,
            z_order,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        );
    }
}

fn primary_work_area() -> Option<RECT> {
    let mut work = RECT::default();
    unsafe {
        SystemParametersInfoW(
            SPI_GETWORKAREA,
            0,
            Some(&mut work as *mut RECT as *mut c_void),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
        .ok()
        .map(|()| work)
    }
}

/// 计算托盘弹出面板坐标（贴靠主屏任务栏上方右下角）。
pub fn compute_tray_panel_pos(panel_w_phys: i32, panel_h_phys: i32) -> (i32, i32) {
    if let Some(work) = primary_work_area() {
        let margin = 12;
        let x = (work.right - panel_w_phys - margin).max(work.left + margin);
        let y = (work.bottom - panel_h_phys - margin).max(work.top + margin);
        return (x, y);
    }
    (1200, 420)
}

/// 在指定编号的显示器上计算人偶默认位置（右下角或正中央）。
pub fn compute_dancer_pos_on_monitor(
    mon_idx: usize,
    w_phys: i32,
    h_phys: i32,
    centered: bool,
) -> (i32, i32) {
    let mons = enumerate_monitors();
    let work = mons
        .get(mon_idx)
        .or_else(|| mons.first())
        .map(|m| m.work)
        .or_else(primary_work_area);

    if let Some(w) = work {
        if centered {
            let x = w.left + (w.right - w.left - w_phys) / 2;
            let y = w.top + (w.bottom - w.top - h_phys) / 2;
            return (x, y);
        }
        let x = (w.right - w_phys - 48).max(w.left + 20);
        let y = (w.bottom - h_phys - 16).max(w.top + 20);
        return (x, y);
    }
    (960, 460)
}

/// 请求操作系统回收当前进程闲置工作集内存。
pub fn trim_working_set() {
    unsafe {
        let _ = EmptyWorkingSet(GetCurrentProcess());
    }
}

/// 低开销检测前台是否处于全屏独占游戏或全屏视频播放状态。
pub fn is_fullscreen_app_active() -> bool {
    unsafe {
        if let Ok(state) = SHQueryUserNotificationState() {
            return state == QUNS_RUNNING_D3D_FULL_SCREEN || state == QUNS_BUSY;
        }
    }
    false
}

/// 读取当前进程物理工作集内存占用（MiB）。
pub fn current_process_memory_mb() -> f32 {
    unsafe {
        let mut pmc = PROCESS_MEMORY_COUNTERS {
            cb: std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32,
            ..Default::default()
        };
        if GetProcessMemoryInfo(GetCurrentProcess(), &mut pmc, pmc.cb).is_ok() {
            return pmc.WorkingSetSize as f32 / (1024.0 * 1024.0);
        }
    }
    0.0
}
