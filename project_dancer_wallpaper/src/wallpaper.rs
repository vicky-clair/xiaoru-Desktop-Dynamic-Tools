//! Windows 10 / 11 多显示器壁纸与海量图库轮播引擎。
//! - 全面使用微软官方 `IDesktopWallpaper` COM 接口（不修改注册表，零杀毒软件启发式风险）；
//! - 原生支持多显示器 4 种策略：全部同步 / 每屏独立不同壁纸 / 跨屏拼接 / 仅主屏；
//! - 完整支持 `JPG / JPEG / PNG / BMP / WebP / GIF / TIFF / HEIC / HEIF / AVIF`（借助 Windows 原生 WIC 解码 HEIC/AVIF）。

use crate::i18n::{Tr, UiLang, tr};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::ffi::{OsStr, c_void};
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_WICPixelFormat32bppRGBA, IWICImagingFactory,
    WICBitmapDitherTypeNone, WICBitmapPaletteTypeCustom, WICDecodeMetadataCacheOnLoad,
};
use windows::Win32::System::Com::{
    CLSCTX_ALL, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree,
};
use windows::Win32::UI::Shell::{
    DESKTOP_WALLPAPER_POSITION, DWPOS_CENTER, DWPOS_FILL, DWPOS_FIT, DWPOS_SPAN, DWPOS_STRETCH,
    DesktopWallpaper, IDesktopWallpaper,
};
use windows::Win32::UI::WindowsAndMessaging::{
    SPI_SETDESKWALLPAPER, SPIF_SENDCHANGE, SPIF_UPDATEINIFILE, SystemParametersInfoW,
};
use windows::core::PCWSTR;

/// Windows 桌面壁纸五种标准缩放适配模式。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum WallpaperFit {
    #[default]
    Fill,
    Fit,
    Stretch,
    Center,
    Span,
}

impl WallpaperFit {
    pub const ALL: [Self; 5] = [
        Self::Fill,
        Self::Fit,
        Self::Stretch,
        Self::Center,
        Self::Span,
    ];

    pub fn label(self, lang: UiLang) -> &'static str {
        let t: &Tr = tr(lang);
        match self {
            Self::Fill => t.wp_fit_fill,
            Self::Fit => t.wp_fit_fit,
            Self::Stretch => t.wp_fit_stretch,
            Self::Center => t.wp_fit_center,
            Self::Span => t.wp_fit_span,
        }
    }

    fn to_com_position(self) -> DESKTOP_WALLPAPER_POSITION {
        match self {
            Self::Fill => DWPOS_FILL,
            Self::Fit => DWPOS_FIT,
            Self::Stretch => DWPOS_STRETCH,
            Self::Center => DWPOS_CENTER,
            Self::Span => DWPOS_SPAN,
        }
    }
}

/// 多显示器壁纸分发策略。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum MonitorWallpaperMode {
    /// 所有显示器显示同一张壁纸
    #[default]
    SameAll,
    /// 每个显示器独立显示不同的壁纸（每次切图同步刷新各屏）
    PerMonitor,
    /// 一张超宽壁纸跨所有显示器拼接显示
    SpanAcross,
    /// 仅更新主显示器壁纸，不改动副屏
    PrimaryOnly,
}

impl MonitorWallpaperMode {
    pub const ALL: [Self; 4] = [
        Self::SameAll,
        Self::PerMonitor,
        Self::SpanAcross,
        Self::PrimaryOnly,
    ];

    pub fn label(self, lang: UiLang) -> &'static str {
        let t: &Tr = tr(lang);
        match self {
            Self::SameAll => t.mon_same_all,
            Self::PerMonitor => t.mon_per_monitor,
            Self::SpanAcross => t.mon_span,
            Self::PrimaryOnly => t.mon_primary_only,
        }
    }
}

/// 判断文件扩展名是否为受支持的壁纸格式（涵盖常见静态图、GIF 动图及 HEIC/AVIF）。
pub fn is_supported_image(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|ext| {
            matches!(
                ext.to_ascii_lowercase().as_str(),
                "jpg"
                    | "jpeg"
                    | "png"
                    | "bmp"
                    | "webp"
                    | "gif"
                    | "tif"
                    | "tiff"
                    | "heic"
                    | "heif"
                    | "avif"
            )
        })
}

/// 递归扫描壁纸目录与显式文件，返回去重有序路径索引（1 万张图约仅占 1 MB 内存）。
pub fn scan_wallpaper_sources(folders: &[PathBuf], files: &[PathBuf]) -> Vec<PathBuf> {
    let mut seen: HashSet<String> = HashSet::new();
    let mut out: Vec<PathBuf> = Vec::new();

    for f in files {
        if f.is_file() && is_supported_image(f) {
            let key = f.to_string_lossy().to_ascii_lowercase();
            if seen.insert(key) {
                out.push(f.clone());
            }
        }
    }

    let mut stack: Vec<PathBuf> = folders.iter().filter(|d| d.is_dir()).cloned().collect();
    while let Some(dir) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&dir) else {
            continue;
        };
        for ent in rd.flatten() {
            let p = ent.path();
            let Ok(ft) = ent.file_type() else {
                continue;
            };
            if ft.is_dir() {
                stack.push(p);
            } else if ft.is_file() && is_supported_image(&p) {
                let key = p.to_string_lossy().to_ascii_lowercase();
                if seen.insert(key) {
                    out.push(p);
                }
            }
        }
    }

    out.sort_by(|a, b| {
        a.to_string_lossy()
            .to_ascii_lowercase()
            .cmp(&b.to_string_lossy().to_ascii_lowercase())
    });
    out
}

/// 支持数万张图片的轻量级无重复洗牌轮播队列。
#[derive(Debug, Default)]
pub struct WallpaperPlaylist {
    entries: Vec<PathBuf>,
    shuffle_order: Vec<usize>,
    cursor: usize,
    rng_state: u64,
}

impl WallpaperPlaylist {
    pub fn new() -> Self {
        let seed = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(0x9E37_79B9_7F4A_7C15);
        Self {
            entries: Vec::new(),
            shuffle_order: Vec::new(),
            cursor: usize::MAX,
            rng_state: seed ^ 0xA076_1D64_78BD_642F,
        }
    }

    fn next_rand(&mut self) -> u64 {
        let mut x = self.rng_state;
        if x == 0 {
            x = 0x9E37_79B9_7F4A_7C15;
        }
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.rng_state = x;
        x
    }

    fn rebuild_shuffle(&mut self) {
        let n = self.entries.len();
        self.shuffle_order = (0..n).collect();
        for i in (1..n).rev() {
            let j = (self.next_rand() as usize) % (i + 1);
            self.shuffle_order.swap(i, j);
        }
    }

    pub fn set_entries(&mut self, entries: Vec<PathBuf>, current: Option<&Path>, shuffle: bool) {
        self.entries = entries;
        self.rebuild_shuffle();
        self.cursor = usize::MAX;
        if let Some(cur) = current {
            let cur_l = cur.to_string_lossy().to_ascii_lowercase();
            if let Some(idx) = self
                .entries
                .iter()
                .position(|p| p.to_string_lossy().to_ascii_lowercase() == cur_l)
            {
                if shuffle {
                    if let Some(pos) = self.shuffle_order.iter().position(|&v| v == idx) {
                        self.cursor = pos;
                    }
                } else {
                    self.cursor = idx;
                }
            }
        }
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn position_1based(&self) -> usize {
        if self.entries.is_empty() {
            0
        } else if self.cursor == usize::MAX {
            1
        } else {
            (self.cursor % self.entries.len()) + 1
        }
    }

    pub fn step_next(&mut self, shuffle: bool) -> Option<PathBuf> {
        let n = self.entries.len();
        if n == 0 {
            return None;
        }
        if self.cursor == usize::MAX {
            self.cursor = 0;
        } else {
            self.cursor += 1;
            if self.cursor >= n {
                self.cursor = 0;
                if shuffle && n > 2 {
                    self.rebuild_shuffle();
                }
            }
        }
        let idx = if shuffle {
            self.shuffle_order[self.cursor]
        } else {
            self.cursor
        };
        Some(self.entries[idx].clone())
    }

    /// 一次性连续取出 `count` 张壁纸（用于「每屏独立」多显示器轮播）。
    pub fn take_next_batch(&mut self, count: usize, shuffle: bool) -> Vec<PathBuf> {
        let k = count.max(1).min(self.entries.len().max(1));
        let mut batch = Vec::with_capacity(k);
        for _ in 0..k {
            if let Some(p) = self.step_next(shuffle) {
                batch.push(p);
            }
        }
        batch
    }

    pub fn step_prev(&mut self, shuffle: bool) -> Option<PathBuf> {
        let n = self.entries.len();
        if n == 0 {
            return None;
        }
        if self.cursor == usize::MAX || self.cursor == 0 {
            self.cursor = n - 1;
        } else {
            self.cursor -= 1;
        }
        let idx = if shuffle {
            self.shuffle_order[self.cursor]
        } else {
            self.cursor
        };
        Some(self.entries[idx].clone())
    }

    pub fn jump_random(&mut self, shuffle: bool) -> Option<PathBuf> {
        let n = self.entries.len();
        if n == 0 {
            return None;
        }
        let next = if n == 1 {
            0
        } else {
            let mut pick = (self.next_rand() as usize) % n;
            if pick == self.cursor {
                pick = (pick + 1) % n;
            }
            pick
        };
        self.cursor = next;
        let idx = if shuffle {
            self.shuffle_order[self.cursor]
        } else {
            self.cursor
        };
        Some(self.entries[idx].clone())
    }
}

fn to_wide_null(s: &OsStr) -> Vec<u16> {
    s.encode_wide().chain(std::iter::once(0)).collect()
}

/// 将任意受支持格式的图片准备为 Windows 原生壁纸路径。
/// - `jpg/jpeg/png/bmp` 直接规范化路径零拷贝使用；
/// - `webp/gif/tif` 由 `image` 解码并写入复用缓存；
/// - `heic/heif/avif` 等系统扩展格式由 Windows 原生 WIC（`IWICImagingFactory`）零风险解码为 PNG。
fn prepare_native_wallpaper(
    image_path: &Path,
    cache_dir: &Path,
    slot_idx: usize,
) -> Result<PathBuf, String> {
    if !image_path.exists() {
        return Err(format!("壁纸文件不存在: {}", image_path.display()));
    }

    let ext = image_path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();

    let target_path = if matches!(ext.as_str(), "jpg" | "jpeg" | "png" | "bmp") {
        std::fs::canonicalize(image_path).unwrap_or_else(|_| image_path.to_path_buf())
    } else {
        std::fs::create_dir_all(cache_dir).map_err(|e| format!("创建壁纸缓存目录失败: {e}"))?;
        let out = cache_dir.join(format!("active_wallpaper_{slot_idx}.png"));
        if let Ok(img) = image::open(image_path) {
            img.save(&out)
                .map_err(|e| format!("保存转换壁纸失败: {e}"))?;
        } else {
            decode_via_windows_wic_to_png(image_path, &out)?;
        }
        out
    };

    let clean_str = target_path.to_string_lossy();
    let clean_path = if let Some(stripped) = clean_str.strip_prefix(r"\\?\") {
        PathBuf::from(stripped)
    } else {
        target_path
    };
    Ok(clean_path)
}

/// 通过 Windows 原生 WIC（Windows Imaging Component）解码 `.heic / .heif / .avif` 等系统支持的图片格式。
fn decode_via_windows_wic_to_png(src: &Path, dst_png: &Path) -> Result<(), String> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let factory: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_ALL)
                .map_err(|e| format!("初始化 Windows WIC 图像组件失败: {e}"))?;
        let wide_src = to_wide_null(src.as_os_str());
        let decoder = factory
            .CreateDecoderFromFilename(
                PCWSTR(wide_src.as_ptr()),
                None,
                windows::Win32::Foundation::GENERIC_READ,
                WICDecodeMetadataCacheOnLoad,
            )
            .map_err(|e| format!("WIC 解码图片失败（请确认已安装系统 HEIF/AVIF 扩展）: {e}"))?;
        let frame = decoder
            .GetFrame(0)
            .map_err(|e| format!("读取图像首帧失败: {e}"))?;
        let mut w = 0u32;
        let mut h = 0u32;
        frame
            .GetSize(&mut w, &mut h)
            .map_err(|e| format!("读取图像尺寸失败: {e}"))?;
        let converter = factory
            .CreateFormatConverter()
            .map_err(|e| format!("创建像素格式转换器失败: {e}"))?;
        converter
            .Initialize(
                &frame,
                &GUID_WICPixelFormat32bppRGBA,
                WICBitmapDitherTypeNone,
                None,
                0.0,
                WICBitmapPaletteTypeCustom,
            )
            .map_err(|e| format!("转换图像格式失败: {e}"))?;
        let stride = w * 4;
        let mut buf = vec![0u8; (stride * h) as usize];
        converter
            .CopyPixels(std::ptr::null(), stride, &mut buf)
            .map_err(|e| format!("读取图像像素失败: {e}"))?;

        let img = image::RgbaImage::from_raw(w, h, buf)
            .ok_or_else(|| "构造 RGBA 图像失败".to_string())?;
        img.save(dst_png)
            .map_err(|e| format!("保存 WIC 转码壁纸失败: {e}"))?;
    }
    Ok(())
}

/// 读取当前主显示器生效的壁纸路径（通过官方 `IDesktopWallpaper` COM 接口）。
pub fn get_current_os_wallpaper() -> Option<PathBuf> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let dw: IDesktopWallpaper = CoCreateInstance(&DesktopWallpaper, None, CLSCTX_ALL).ok()?;
        let pw = dw.GetWallpaper(PCWSTR::null()).ok()?;
        let s = pw.to_string().ok();
        CoTaskMemFree(Some(pw.0 as *const c_void));
        let p = PathBuf::from(s?);
        p.exists().then_some(p)
    }
}

/// 查询当前系统通过 `IDesktopWallpaper` 可见的显示器数量。
pub fn desktop_monitor_count() -> usize {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        if let Ok(dw) =
            CoCreateInstance::<_, IDesktopWallpaper>(&DesktopWallpaper, None, CLSCTX_ALL)
            && let Ok(cnt) = dw.GetMonitorDevicePathCount()
            && cnt > 0
        {
            return cnt as usize;
        }
    }
    1
}

/// 应用壁纸至单屏或多显示器（优先使用官方 `IDesktopWallpaper` COM 接口，无注册表侵入）。
pub fn apply_os_wallpapers(
    image_paths: &[PathBuf],
    fit: WallpaperFit,
    mode: MonitorWallpaperMode,
    cache_dir: &Path,
) -> Result<PathBuf, String> {
    let first = image_paths
        .first()
        .ok_or_else(|| "未提供有效壁纸路径".to_string())?;

    let effective_fit = if mode == MonitorWallpaperMode::SpanAcross {
        WallpaperFit::Span
    } else {
        fit
    };

    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        if let Ok(dw) =
            CoCreateInstance::<_, IDesktopWallpaper>(&DesktopWallpaper, None, CLSCTX_ALL)
        {
            let _ = dw.SetPosition(effective_fit.to_com_position());
            match mode {
                MonitorWallpaperMode::SameAll | MonitorWallpaperMode::SpanAcross => {
                    let native = prepare_native_wallpaper(first, cache_dir, 0)?;
                    let wide = to_wide_null(native.as_os_str());
                    dw.SetWallpaper(PCWSTR::null(), PCWSTR(wide.as_ptr()))
                        .map_err(|e| format!("设置桌面壁纸失败: {e}"))?;
                }
                MonitorWallpaperMode::PrimaryOnly => {
                    let native = prepare_native_wallpaper(first, cache_dir, 0)?;
                    let wide = to_wide_null(native.as_os_str());
                    if let Ok(mon_id) = dw.GetMonitorDevicePathAt(0) {
                        let res = dw.SetWallpaper(PCWSTR(mon_id.0), PCWSTR(wide.as_ptr()));
                        CoTaskMemFree(Some(mon_id.0 as *const c_void));
                        res.map_err(|e| format!("设置主屏壁纸失败: {e}"))?;
                    } else {
                        dw.SetWallpaper(PCWSTR::null(), PCWSTR(wide.as_ptr()))
                            .map_err(|e| format!("设置桌面壁纸失败: {e}"))?;
                    }
                }
                MonitorWallpaperMode::PerMonitor => {
                    let count = dw.GetMonitorDevicePathCount().unwrap_or(1).max(1) as usize;
                    for i in 0..count {
                        let src = &image_paths[i % image_paths.len()];
                        let native = prepare_native_wallpaper(src, cache_dir, i)?;
                        let wide = to_wide_null(native.as_os_str());
                        if let Ok(mon_id) = dw.GetMonitorDevicePathAt(i as u32) {
                            let _ = dw.SetWallpaper(PCWSTR(mon_id.0), PCWSTR(wide.as_ptr()));
                            CoTaskMemFree(Some(mon_id.0 as *const c_void));
                        }
                    }
                }
            }
            return Ok(first.clone());
        }
    }

    // COM 不可用时的安全兜底
    let native = prepare_native_wallpaper(first, cache_dir, 0)?;
    let wide = to_wide_null(native.as_os_str());
    unsafe {
        SystemParametersInfoW(
            SPI_SETDESKWALLPAPER,
            0,
            Some(wide.as_ptr() as *mut c_void),
            SPIF_UPDATEINIFILE | SPIF_SENDCHANGE,
        )
        .map_err(|e| format!("设置系统壁纸失败: {e}"))?;
    }
    Ok(first.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn large_wallpaper_playlist_20k_images_shuffle_and_wrap() {
        let entries: Vec<PathBuf> = (0..20_000)
            .map(|i| PathBuf::from(format!(r"D:\Wallpapers\img_{i:05}.jpg")))
            .collect();
        let mut pl = WallpaperPlaylist::new();
        pl.set_entries(entries, None, true);
        assert_eq!(pl.len(), 20_000);

        let mut seen = HashSet::with_capacity(20_000);
        for _ in 0..20_000 {
            let p = pl.step_next(true).unwrap();
            assert!(seen.insert(p), "随机轮播在跑完一轮前出现了重复壁纸");
        }
        assert_eq!(seen.len(), 20_000);

        let batch = pl.take_next_batch(3, true);
        assert_eq!(batch.len(), 3);
    }

    #[test]
    fn supported_image_covers_heic_gif_webp() {
        for name in [
            "a.jpg", "b.PNG", "c.webp", "d.gif", "e.heic", "f.avif", "g.tiff",
        ] {
            assert!(is_supported_image(Path::new(name)), "应支持 {name}");
        }
        assert!(!is_supported_image(Path::new("readme.txt")));
    }
}
