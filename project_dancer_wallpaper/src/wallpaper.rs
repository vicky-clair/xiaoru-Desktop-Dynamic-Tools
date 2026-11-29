//! Windows 10 / 11 系统壁纸设置与海量图库轮播引擎。
//! - 仅在内存中保存路径字符串索引（10,000 张壁纸约占 1 MB 内存，零像素预解码）；
//! - 采用 Fisher-Yates 洗牌队列确保一轮完整播完前绝不重复；
//! - 自动写入 `HKCU\Control Panel\Desktop` 适配模式并通过 `SystemParametersInfoW` 即时生效。

use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::ffi::{OsStr, c_void};
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_READ, KEY_WRITE, REG_SZ, RegCloseKey, RegOpenKeyExW,
    RegQueryValueExW, RegSetValueExW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    SPI_SETDESKWALLPAPER, SPIF_SENDCHANGE, SPIF_UPDATEINIFILE, SystemParametersInfoW,
};
use windows::core::PCWSTR;

/// Windows 桌面壁纸五种标准适配模式。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum WallpaperFit {
    /// 填充（等比裁切铺满屏幕，默认推荐）
    Fill,
    /// 适应（完整显示整张图片，可能留黑边）
    Fit,
    /// 拉伸（非等比铺满）
    Stretch,
    /// 居中（原始像素尺寸居中显示）
    Center,
    /// 跨区（多显示器拼接显示）
    Span,
}

impl WallpaperFit {
    /// 返回界面展示用中文标签。
    pub fn label(self) -> &'static str {
        match self {
            Self::Fill => "填充",
            Self::Fit => "适应",
            Self::Stretch => "拉伸",
            Self::Center => "居中",
            Self::Span => "跨区",
        }
    }

    pub const ALL: [Self; 5] = [
        Self::Fill,
        Self::Fit,
        Self::Stretch,
        Self::Center,
        Self::Span,
    ];

    /// 映射为 Windows 注册表 `(WallpaperStyle, TileWallpaper)` 键值。
    fn registry_values(self) -> (&'static str, &'static str) {
        match self {
            Self::Fill => ("10", "0"),
            Self::Fit => ("6", "0"),
            Self::Stretch => ("2", "0"),
            Self::Center => ("0", "0"),
            Self::Span => ("22", "0"),
        }
    }
}

/// 判断文件扩展名是否为受支持的壁纸图片格式。
pub fn is_supported_image(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|ext| {
            matches!(
                ext.to_ascii_lowercase().as_str(),
                "jpg" | "jpeg" | "png" | "bmp" | "webp"
            )
        })
}

/// 递归扫描全部壁纸目录与显式导入图片，返回去重且按路径字典序排列的索引列表。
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

/// 支持数万张图片的轻量级轮播队列，单次切图时间复杂度 `O(1)`。
#[derive(Debug, Default)]
pub struct WallpaperPlaylist {
    entries: Vec<PathBuf>,
    shuffle_order: Vec<usize>,
    /// 当前游标（`usize::MAX` 表示尚未步进第一张，首次 `step_next` 将返回第 0 项）
    cursor: usize,
    rng_state: u64,
}

impl WallpaperPlaylist {
    /// 以当前系统纳秒时间戳初始化 Xorshift64 伪随机种子。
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

    /// 轻量级 Xorshift64 随机数生成器（无需额外外部依赖）。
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

    /// 生成完整的 Fisher-Yates 无重复洗牌索引表。
    fn rebuild_shuffle(&mut self) {
        let n = self.entries.len();
        self.shuffle_order = (0..n).collect();
        for i in (1..n).rev() {
            let j = (self.next_rand() as usize) % (i + 1);
            self.shuffle_order.swap(i, j);
        }
    }

    /// 替换图库索引，并尽量保持当前正在显示的壁纸位置连续。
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

    /// 返回面向用户展示的 1-based 当前序号。
    pub fn position_1based(&self) -> usize {
        if self.entries.is_empty() {
            0
        } else if self.cursor == usize::MAX {
            1
        } else {
            (self.cursor % self.entries.len()) + 1
        }
    }

    /// 切换下一张壁纸；随机模式下跑完一整轮后自动重新洗牌。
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

    /// 切换上一张壁纸（自动首尾回绕）。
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

    /// 随机跳转至一张与当前不同的壁纸。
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

fn str_to_wide_null(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// 从注册表 `HKCU\Control Panel\Desktop\WallPaper` 读取系统当前生效的壁纸路径。
pub fn get_current_os_wallpaper() -> Option<PathBuf> {
    unsafe {
        let subkey = str_to_wide_null("Control Panel\\Desktop");
        let mut hkey = HKEY::default();
        if RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey.as_ptr()),
            0,
            KEY_READ,
            &mut hkey,
        )
        .is_err()
        {
            return None;
        }
        let val_name = str_to_wide_null("WallPaper");
        let mut buf = vec![0u16; 1024];
        let mut byte_len = (buf.len() * 2) as u32;
        let res = RegQueryValueExW(
            hkey,
            PCWSTR(val_name.as_ptr()),
            None,
            None,
            Some(buf.as_mut_ptr() as *mut u8),
            Some(&mut byte_len),
        );
        let _ = RegCloseKey(hkey);
        if res.is_ok() && byte_len >= 2 {
            let u16_len = (byte_len as usize / 2).saturating_sub(1);
            let s = String::from_utf16_lossy(&buf[..u16_len]);
            let p = PathBuf::from(s);
            if p.exists() {
                return Some(p);
            }
        }
    }
    None
}

/// 写入壁纸适配模式到当前用户注册表。
fn set_registry_fit(fit: WallpaperFit) -> Result<(), String> {
    let (style, tile) = fit.registry_values();
    unsafe {
        let subkey = str_to_wide_null("Control Panel\\Desktop");
        let mut hkey = HKEY::default();
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey.as_ptr()),
            0,
            KEY_WRITE,
            &mut hkey,
        )
        .ok()
        .map_err(|e| format!("打开桌面注册表键失败: {e}"))?;

        let set_sz = |name: &str, val: &str| -> Result<(), String> {
            let wname = str_to_wide_null(name);
            let wval = str_to_wide_null(val);
            let bytes = std::slice::from_raw_parts(wval.as_ptr() as *const u8, wval.len() * 2);
            RegSetValueExW(hkey, PCWSTR(wname.as_ptr()), 0, REG_SZ, Some(bytes))
                .ok()
                .map_err(|e| format!("写入 {name} 失败: {e}"))
        };

        let r1 = set_sz("WallpaperStyle", style);
        let r2 = set_sz("TileWallpaper", tile);
        let _ = RegCloseKey(hkey);
        r1?;
        r2?;
    }
    Ok(())
}

/// 将任意受支持格式的图片（JPG / PNG / BMP / WebP）应用为 Windows 桌面壁纸。
/// 对系统原生 API 不直接支持的 WebP 等格式，自动转码至单个复用的 PNG 缓存文件，避免占用磁盘空间。
pub fn apply_os_wallpaper(
    image_path: &Path,
    fit: WallpaperFit,
    cache_dir: &Path,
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
        let out = cache_dir.join("active_converted_wallpaper.png");
        let img = image::open(image_path).map_err(|e| format!("解码图片失败: {e}"))?;
        img.save(&out)
            .map_err(|e| format!("保存转换后壁纸失败: {e}"))?;
        out
    };

    // 剥离 `\\?\` 扩展路径前缀，防止部分 Windows 桌面外壳拒绝识别
    let clean_str = target_path.to_string_lossy();
    let clean_path = if let Some(stripped) = clean_str.strip_prefix(r"\\?\") {
        PathBuf::from(stripped)
    } else {
        target_path
    };

    set_registry_fit(fit)?;

    let wide = to_wide_null(clean_path.as_os_str());
    unsafe {
        SystemParametersInfoW(
            SPI_SETDESKWALLPAPER,
            0,
            Some(wide.as_ptr() as *mut c_void),
            SPIF_UPDATEINIFILE | SPIF_SENDCHANGE,
        )
        .map_err(|e| format!("设置系统壁纸失败: {e}"))?;
    }

    Ok(image_path.to_path_buf())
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

        let prev = pl.step_prev(false).unwrap();
        assert!(!prev.as_os_str().is_empty());
    }
}
