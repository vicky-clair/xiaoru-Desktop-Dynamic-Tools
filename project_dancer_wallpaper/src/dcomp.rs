//! Windows 10 / 11 原生桌面窗口与系统集成层。
//! - `LayeredPresenter`：基于 `WS_EX_LAYERED` + `UpdateLayeredWindow(ULW_ALPHA)` + 预乘 BGRA DIBSection，
//!   实现跨显卡/驱动零闪烁逐像素透明合成，且透明区域（`alpha == 0`）天然鼠标穿透；
//! - 提供窗口样式控制、Win11 圆角深色托盘面板修饰、工作区定位、全屏独占检测与工作集内存回收。

use std::ffi::c_void;
use windows::Win32::Foundation::{COLORREF, HWND, POINT, RECT, SIZE};
use windows::Win32::Graphics::Dwm::{
    DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND,
    DwmSetWindowAttribute,
};
use windows::Win32::Graphics::Gdi::{
    AC_SRC_ALPHA, AC_SRC_OVER, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION,
    CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDC, HBITMAP,
    HDC, HGDIOBJ, ReleaseDC, SelectObject,
};
use windows::Win32::System::ProcessStatus::{
    EmptyWorkingSet, GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS,
};
use windows::Win32::System::Threading::GetCurrentProcess;
use windows::Win32::UI::Shell::{
    QUNS_BUSY, QUNS_RUNNING_D3D_FULL_SCREEN, SHQueryUserNotificationState,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GWL_EXSTYLE, GetWindowLongPtrW, HWND_NOTOPMOST, HWND_TOPMOST, SPI_GETWORKAREA,
    SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS,
    SetWindowLongPtrW, SetWindowPos, SystemParametersInfoW, ULW_ALPHA, UpdateLayeredWindow,
    WS_EX_APPWINDOW, WS_EX_LAYERED, WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT,
};

/// 原子化 Win32 逐像素透明呈现器（`WS_EX_LAYERED` + `UpdateLayeredWindow` + `AC_SRC_ALPHA`）。
/// 配合 DirectX 12 离屏预乘 BGRA8 渲染目标，在所有 Windows 10/11 显卡驱动上均保持一致的透明效果。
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
    /// 为目标窗口句柄初始化内存 DC 与 32 位自顶向下 DIBSection。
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

    /// 窗口尺寸变化时重建 DIBSection（尺寸未变则直接跳过）。
    pub fn resize(&mut self, width: u32, height: u32) -> Result<(), String> {
        let w = width.max(1);
        let h = height.max(1);
        if self.width == w && self.height == h {
            return Ok(());
        }
        self.destroy_dib();
        let (mem_dc, bitmap, old_obj, bits_ptr) = create_dib(w, h)?;
        self.mem_dc = mem_dc;
        self.bitmap = bitmap;
        self.old_obj = old_obj;
        self.bits_ptr = bits_ptr;
        self.width = w;
        self.height = h;
        Ok(())
    }

    /// 将 GPU 读回的预乘 BGRA8 像素行（支持 256 字节行对齐步长）拷贝至 DIBSection，
    /// 并通过 `UpdateLayeredWindow` 原子提交至桌面窗口管理器（DWM）。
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

    /// 安全释放 GDI 内存 DC 与位图对象，防止 GDI 句柄泄漏。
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

/// 创建自顶向下（`biHeight < 0`）32 位 BGRA DIBSection，行序与 GPU 纹理一致。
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
                biHeight: -(height as i32), // 负高度表示自顶向下像素排列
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

/// 配置 3D 桌面人偶浮窗扩展样式：启用 `WS_EX_LAYERED`，隐藏任务栏与 Alt+Tab 图标，
/// 并同步「鼠标穿透」与「置顶显示」状态。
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

/// 修饰迷你托盘控制面板：隐藏任务栏按钮、应用 Win11 系统圆角与深色外观并置顶显示。
pub fn style_tray_panel(hwnd_raw: isize) {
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

        let dark: i32 = 1;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            &dark as *const _ as *const c_void,
            std::mem::size_of_val(&dark) as u32,
        );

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

/// 动态切换控制面板的置顶状态（打开系统文件/文件夹对话框时临时取消置顶，避免遮挡系统对话框）。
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

/// 查询主显示器可用桌面工作区（自动排除任务栏区域）。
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

/// 计算托盘弹出面板坐标（贴靠任务栏上方右下角）。
pub fn compute_tray_panel_pos(panel_w_phys: i32, panel_h_phys: i32) -> (i32, i32) {
    if let Some(work) = primary_work_area() {
        let margin = 12;
        let x = (work.right - panel_w_phys - margin).max(work.left + margin);
        let y = (work.bottom - panel_h_phys - margin).max(work.top + margin);
        return (x, y);
    }
    (1200, 420)
}

/// 计算桌面 3D 人偶默认首次出现坐标（主屏工作区右下角）。
pub fn compute_dancer_default_pos(w_phys: i32, h_phys: i32) -> (i32, i32) {
    if let Some(work) = primary_work_area() {
        let x = (work.right - w_phys - 48).max(work.left + 20);
        let y = (work.bottom - h_phys - 16).max(work.top + 20);
        return (x, y);
    }
    (960, 460)
}

/// 计算主屏正中央坐标（供「居中人偶」一键复位按钮使用）。
pub fn compute_dancer_center_pos(w_phys: i32, h_phys: i32) -> (i32, i32) {
    if let Some(work) = primary_work_area() {
        let x = work.left + (work.right - work.left - w_phys) / 2;
        let y = work.top + (work.bottom - work.top - h_phys) / 2;
        return (x, y);
    }
    (700, 300)
}

/// 请求操作系统回收当前进程闲置工作集内存（用于 8K/12K 大图缩略图解码或隐藏面板后立即降内存）。
pub fn trim_working_set() {
    unsafe {
        let _ = EmptyWorkingSet(GetCurrentProcess());
    }
}

/// 低开销检测前台是否处于全屏独占游戏或全屏视频播放状态（用于节能自动暂停）。
pub fn is_fullscreen_app_active() -> bool {
    unsafe {
        if let Ok(state) = SHQueryUserNotificationState() {
            return state == QUNS_RUNNING_D3D_FULL_SCREEN || state == QUNS_BUSY;
        }
    }
    false
}

/// 读取当前进程物理工作集内存占用（MiB），供控制面板顶部状态栏实时展示。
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
