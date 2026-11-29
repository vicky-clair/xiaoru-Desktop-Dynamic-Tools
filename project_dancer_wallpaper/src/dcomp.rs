use std::ffi::c_void;
use windows::Win32::Foundation::{COLORREF, HWND, POINT, RECT, SIZE};
use windows::Win32::Graphics::Dwm::{
    DwmSetWindowAttribute, DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE,
    DWMWCP_ROUND,
};
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GetDC, ReleaseDC, SelectObject,
    AC_SRC_ALPHA, AC_SRC_OVER, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, BLENDFUNCTION, DIB_RGB_COLORS,
    HBITMAP, HDC, HGDIOBJ,
};
use windows::Win32::System::ProcessStatus::{
    EmptyWorkingSet, GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS,
};
use windows::Win32::System::Threading::GetCurrentProcess;
use windows::Win32::UI::Shell::{
    SHQueryUserNotificationState, QUNS_BUSY, QUNS_RUNNING_D3D_FULL_SCREEN,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetWindowLongPtrW, SetWindowLongPtrW, SetWindowPos, SystemParametersInfoW, UpdateLayeredWindow,
    GWL_EXSTYLE, HWND_NOTOPMOST, HWND_TOPMOST, SPI_GETWORKAREA, SWP_FRAMECHANGED, SWP_NOACTIVATE,
    SWP_NOMOVE, SWP_NOSIZE, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, ULW_ALPHA, WS_EX_APPWINDOW,
    WS_EX_LAYERED, WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT,
};

/// Atomic Win32 per-pixel alpha presenter (`WS_EX_LAYERED` + `UpdateLayeredWindow` + `AC_SRC_ALPHA`).
/// Works identically across all Windows 10/11 GPUs/drivers (bypasses wgpu-hal 24 DX12's
/// `DXGI_ALPHA_MODE_IGNORE` limitation) AND gives automatic per-pixel click-through on alpha==0!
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

    /// Copy tightly-packed premultiplied BGRA8 rows (with optional row stride) into the DIBSection
    /// and atomically commit to DWM via `UpdateLayeredWindow`.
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
                biHeight: -(height as i32), // Top-down DIB matching GPU texture row order
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };

        let mut bits: *mut c_void = std::ptr::null_mut();
        let bitmap = CreateDIBSection(mem_dc, &bmi, DIB_RGB_COLORS, &mut bits, None, 0)
            .map_err(|e| {
                let _ = DeleteDC(mem_dc);
                format!("CreateDIBSection 失败: {e}")
            })?;
        let old_obj = SelectObject(mem_dc, bitmap);
        Ok((mem_dc, bitmap, old_obj, bits as *mut u8))
    }
}

/// Configure the 3D dancer overlay window: `WS_EX_LAYERED` (for ULW_ALPHA), hide from taskbar/Alt-Tab,
/// toggle full click-through and always-on-top.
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

/// Style the compact Bing Wallpaper-inspired settings popover with Win11 rounded corners & dark chrome.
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

/// Compute bottom-right screen coordinates (physical pixels) right above the taskbar for the tray popover.
pub fn compute_tray_panel_pos(panel_w_phys: i32, panel_h_phys: i32) -> (i32, i32) {
    let mut work = RECT::default();
    unsafe {
        let ok = SystemParametersInfoW(
            SPI_GETWORKAREA,
            0,
            Some(&mut work as *mut RECT as *mut c_void),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        );
        if ok.is_ok() {
            let margin = 12;
            let x = (work.right - panel_w_phys - margin).max(work.left + margin);
            let y = (work.bottom - panel_h_phys - margin).max(work.top + margin);
            return (x, y);
        }
    }
    (1200, 420)
}

/// Compute default initial position for the desktop dancer (bottom-right area of desktop work area).
pub fn compute_dancer_default_pos(w_phys: i32, h_phys: i32) -> (i32, i32) {
    let mut work = RECT::default();
    unsafe {
        let ok = SystemParametersInfoW(
            SPI_GETWORKAREA,
            0,
            Some(&mut work as *mut RECT as *mut c_void),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        );
        if ok.is_ok() {
            let x = (work.right - w_phys - 48).max(work.left + 20);
            let y = (work.bottom - h_phys - 16).max(work.top + 20);
            return (x, y);
        }
    }
    (960, 460)
}

/// Compute center position on the primary work area (for the "居中人偶" recovery button).
pub fn compute_dancer_center_pos(w_phys: i32, h_phys: i32) -> (i32, i32) {
    let mut work = RECT::default();
    unsafe {
        let ok = SystemParametersInfoW(
            SPI_GETWORKAREA,
            0,
            Some(&mut work as *mut RECT as *mut c_void),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        );
        if ok.is_ok() {
            let x = work.left + (work.right - work.left - w_phys) / 2;
            let y = work.top + (work.bottom - work.top - h_phys) / 2;
            return (x, y);
        }
    }
    (700, 300)
}

/// Ask Windows to reclaim temporary heap pages (e.g. right after decoding an 8K/12K wallpaper thumbnail).
pub fn trim_working_set() {
    unsafe {
        let _ = EmptyWorkingSet(GetCurrentProcess());
    }
}

/// Low-overhead check for fullscreen games / videos (auto-pause power saving).
pub fn is_fullscreen_app_active() -> bool {
    unsafe {
        if let Ok(state) = SHQueryUserNotificationState() {
            return state == QUNS_RUNNING_D3D_FULL_SCREEN || state == QUNS_BUSY;
        }
    }
    false
}

/// Current process working set memory in MiB (for live telemetry).
pub fn current_process_memory_mb() -> f32 {
    unsafe {
        let mut pmc = PROCESS_MEMORY_COUNTERS::default();
        pmc.cb = std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
        if GetProcessMemoryInfo(GetCurrentProcess(), &mut pmc, pmc.cb).is_ok() {
            return pmc.WorkingSetSize as f32 / (1024.0 * 1024.0);
        }
    }
    0.0
}
