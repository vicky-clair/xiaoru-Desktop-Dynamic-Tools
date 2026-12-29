//! 应用持久化配置（`config.json`）与 3D 角色/动作/舞曲/音频资产目录扫描索引。

use crate::choreo::resolve_sequence_sound;
use crate::ffi::SequenceHandle;
use crate::formation::cfg_has_valid_dancer;
use crate::i18n::{UiLang, UiTheme};
use crate::wallpaper::{MonitorWallpaperMode, WallpaperFit, get_current_os_wallpaper};
use directories::ProjectDirs;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::io::Read;
use std::path::{Path, PathBuf};

/// 用户持久化配置（保存在 `%APPDATA%\Xiaoru\XiaoruDesktopDynamicTools\config\config.json`）。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    /// 是否显示桌面 3D 人偶
    pub dancer_visible: bool,
    /// 是否暂停舞蹈与音乐
    pub dancer_paused: bool,
    /// 是否开启人偶窗口全区域鼠标穿透
    pub click_through: bool,
    /// 是否将人偶窗口置顶于普通窗口之上
    pub always_on_top: bool,
    /// 全屏游戏/视频时是否自动暂停渲染与音频以节省资源
    pub auto_pause_fullscreen: bool,
    /// 人偶窗口缩放倍率 `[0.5, 2.0]`
    pub dancer_scale: f32,
    /// 人偶全局不透明度 `[0.25, 1.0]`
    pub dancer_opacity: f32,
    /// 人偶水平旋转角度（度，`[-180, 180]`）
    pub dancer_yaw_deg: f32,
    /// 渲染帧率上限（15 / 30 / 60 FPS）
    pub target_fps: u32,
    /// 单段自由动作播放倍率 `[0.25, 2.0]`
    pub speed_multiplier: f32,
    /// 上次拖动保存的桌面人偶物理像素坐标
    pub dancer_pos: Option<(i32, i32)>,
    /// 当前选中的 3D 人偶模型路径
    pub selected_character: Option<PathBuf>,
    /// 当前选中的单段动作库路径
    pub selected_motion: Option<PathBuf>,
    /// 当前单段动作库中的片段下标
    pub selected_clip_idx: u32,
    /// 当前选中的 `.dsq` 整曲舞曲路径
    pub selected_sequence: Option<PathBuf>,
    /// 用户主动导入的本地覆盖配乐路径
    pub custom_music_path: Option<PathBuf>,
    /// 音乐音量 `[0.0, 1.0]`
    pub music_volume: f32,
    /// 是否静音
    pub music_muted: bool,
    /// 舞曲播完后是否自动连播下一首 `.dsq`
    pub music_auto_next: bool,
    /// 用户关联的外部资产根目录列表
    pub asset_folders: Vec<PathBuf>,
    /// 界面语言（中文 / English / 日本語）
    pub ui_lang: UiLang,
    /// 界面明暗主题（深色 / 浅色）
    pub ui_theme: UiTheme,
    /// 多显示器壁纸分发模式
    pub wallpaper_monitor_mode: MonitorWallpaperMode,
    /// 桌面 3D 人偶所在显示器索引（0 = 主屏）
    pub dancer_monitor_idx: usize,
    /// 系统壁纸适配模式
    pub wallpaper_fit: WallpaperFit,
    /// 当前生效的壁纸路径
    pub current_wallpaper: Option<PathBuf>,
    /// 最近使用过的壁纸历史记录（最多 8 条）
    pub wallpaper_history: Vec<PathBuf>,
    /// 已添加的壁纸图库文件夹列表
    pub wallpaper_folders: Vec<PathBuf>,
    /// 单独导入的壁纸图片文件列表
    pub wallpaper_files: Vec<PathBuf>,
    /// 是否开启壁纸定时自动轮播
    pub slideshow_enabled: bool,
    /// 壁纸轮播间隔（秒）
    pub slideshow_interval_secs: u64,
    /// 壁纸轮播是否采用随机顺序
    pub slideshow_shuffle: bool,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            dancer_visible: true,
            dancer_paused: false,
            click_through: false,
            always_on_top: true,
            auto_pause_fullscreen: true,
            dancer_scale: 1.0,
            dancer_opacity: 1.0,
            dancer_yaw_deg: 0.0,
            target_fps: 30,
            speed_multiplier: 1.0,
            dancer_pos: None,
            selected_character: None,
            selected_motion: None,
            selected_clip_idx: 0,
            selected_sequence: None,
            custom_music_path: None,
            music_volume: 0.65,
            music_muted: false,
            music_auto_next: true,
            asset_folders: Vec::new(),
            ui_lang: UiLang::Zh,
            ui_theme: UiTheme::Dark,
            wallpaper_monitor_mode: MonitorWallpaperMode::SameAll,
            dancer_monitor_idx: 0,
            wallpaper_fit: WallpaperFit::Fill,
            current_wallpaper: get_current_os_wallpaper(),
            wallpaper_history: Vec::new(),
            wallpaper_folders: Vec::new(),
            wallpaper_files: Vec::new(),
            slideshow_enabled: false,
            slideshow_interval_secs: 300,
            slideshow_shuffle: true,
        }
    }
}

impl AppConfig {
    /// 获取并自动创建应用程序配置与缓存目录。
    pub fn data_dir() -> PathBuf {
        if let Some(pd) = ProjectDirs::from("com", "Xiaoru", "XiaoruDesktopDynamicTools") {
            let dir = pd.config_dir().to_path_buf();
            let _ = std::fs::create_dir_all(&dir);
            return dir;
        }
        PathBuf::from(".")
    }

    /// 配置文件完整路径。
    pub fn config_path() -> PathBuf {
        Self::data_dir().join("config.json")
    }

    /// 加载配置文件，返回 `(已清洗的配置实例, 是否为首次运行)`。
    pub fn load() -> (Self, bool) {
        let p = Self::config_path();
        if let Ok(raw) = std::fs::read_to_string(&p)
            && let Ok(mut cfg) = serde_json::from_str::<Self>(&raw)
        {
            cfg.sanitize();
            if cfg.current_wallpaper.is_none() {
                cfg.current_wallpaper = get_current_os_wallpaper();
            }
            return (cfg, false);
        }
        let mut cfg = Self::default();
        if let Some(wp) = cfg.current_wallpaper.clone() {
            cfg.wallpaper_history.push(wp);
        }
        (cfg, true)
    }

    /// 清洗并限幅反序列化后的配置字段，防止损坏或手工误改 `config.json` 导致异常缩放/越界坐标。
    pub fn sanitize(&mut self) {
        let finite_or = |v: f32, def: f32| if v.is_finite() { v } else { def };
        self.dancer_scale = finite_or(self.dancer_scale, 1.0).clamp(0.5, 2.0);
        self.dancer_opacity = finite_or(self.dancer_opacity, 1.0).clamp(0.25, 1.0);
        self.dancer_yaw_deg = finite_or(self.dancer_yaw_deg, 0.0).clamp(-180.0, 180.0);
        self.target_fps = self.target_fps.clamp(15, 60);
        self.speed_multiplier = finite_or(self.speed_multiplier, 1.0).clamp(0.25, 2.0);
        self.music_volume = finite_or(self.music_volume, 0.65).clamp(0.0, 1.0);
        self.slideshow_interval_secs = self.slideshow_interval_secs.max(10);
        if let Some((x, y)) = self.dancer_pos
            && (x <= -30000 || y <= -30000)
        {
            self.dancer_pos = None;
        }
    }

    /// 将当前配置以格式化 JSON **原子写入**指定路径（先写 `.tmp` 再 rename）。
    pub fn save_to_path(&self, path: &Path) -> Result<(), String> {
        let json =
            serde_json::to_string_pretty(self).map_err(|e| format!("序列化配置失败: {e}"))?;
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| format!("创建配置目录失败: {e}"))?;
        }
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, &json).map_err(|e| format!("写入临时配置失败: {e}"))?;
        std::fs::rename(&tmp, path).or_else(|_| {
            // 极端情况下跨卷或杀软短暂占用时回退直接写盘，并清理临时文件
            let _ = std::fs::remove_file(&tmp);
            std::fs::write(path, &json).map_err(|e| format!("写入配置文件失败: {e}"))
        })
    }

    /// 将当前配置以格式化 JSON **原子写入**磁盘（先写 `.tmp` 再 rename，避免断电或崩溃损坏配置）。
    pub fn save(&self) -> Result<(), String> {
        self.save_to_path(&Self::config_path())
    }

    /// 记录最近应用的壁纸路径并按大小写无关去重保留最新 8 条。
    pub fn push_wallpaper_history(&mut self, path: PathBuf) -> Result<(), String> {
        let key = path.to_string_lossy().to_ascii_lowercase();
        self.current_wallpaper = Some(path.clone());
        self.wallpaper_history
            .retain(|p| p.to_string_lossy().to_ascii_lowercase() != key);
        self.wallpaper_history.insert(0, path);
        self.wallpaper_history.truncate(8);
        self.save()
    }

    /// 添加壁纸扫描目录（忽略重复项）。
    pub fn add_wallpaper_folder(&mut self, folder: PathBuf) -> Result<bool, String> {
        if push_unique_path(&mut self.wallpaper_folders, folder) {
            self.save()?;
            Ok(true)
        } else {
            Ok(false)
        }
    }

    /// 批量添加单张壁纸文件（自动去重）。
    pub fn add_wallpaper_files(&mut self, files: Vec<PathBuf>) -> Result<usize, String> {
        let mut existing: HashSet<String> = self
            .wallpaper_files
            .iter()
            .map(|p| p.to_string_lossy().to_ascii_lowercase())
            .collect();
        let mut added = 0;
        for f in files {
            let key = f.to_string_lossy().to_ascii_lowercase();
            if existing.insert(key) {
                self.wallpaper_files.push(f);
                added += 1;
            }
        }
        if added > 0 {
            self.save()?;
        }
        Ok(added)
    }

    /// 添加资产扫描目录（忽略重复项）。
    pub fn add_asset_folder(&mut self, folder: PathBuf) -> Result<bool, String> {
        if push_unique_path(&mut self.asset_folders, folder) {
            self.save()?;
            Ok(true)
        } else {
            Ok(false)
        }
    }
}

/// 将一条诊断错误日志追加写入本地受限日志文件（`%APPDATA%\...\config\last_run.log`，上限 256 KB）。
/// 零额外依赖，便于在 `windows_subsystem = "windows"` 无控制台模式下排查偶发 COM/音频/GPU 异常。
pub fn append_diag_log(msg: &str) {
    let path = AppConfig::data_dir().join("last_run.log");
    append_diag_log_to_path(&path, msg);
}

fn append_diag_log_to_path(path: &Path, msg: &str) {
    use std::io::Write;
    const MAX_LOG_BYTES: u64 = 256 * 1024;
    if let Ok(meta) = std::fs::metadata(path)
        && meta.len() >= MAX_LOG_BYTES
    {
        let _ = std::fs::write(path, b"");
    }
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
    {
        let ts = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let _ = writeln!(f, "[{ts}] {msg}");
    }
}

/// 列表内按大小写无关路径去重追加辅助函数。
fn push_unique_path(list: &mut Vec<PathBuf>, path: PathBuf) -> bool {
    let key = path.to_string_lossy().to_ascii_lowercase();
    if list
        .iter()
        .any(|p| p.to_string_lossy().to_ascii_lowercase() == key)
    {
        return false;
    }
    list.push(path);
    true
}

/// 单条可检索资产条目（用于面板下拉列表展示与路径索引）。
#[derive(Debug, Clone)]
pub struct AssetEntry {
    pub name: String,
    pub path: PathBuf,
}

/// 全量本地资产目录索引：涵盖角色、动作库、整曲舞曲、音频映射以及 `.dmp` 的 `pool_id` 速查表。
#[derive(Debug, Default)]
pub struct AssetCatalog {
    pub default_asset_root: Option<PathBuf>,
    pub characters: Vec<AssetEntry>,
    pub motions: Vec<AssetEntry>,
    pub sequences: Vec<AssetEntry>,
    /// 小写文件名 -> 音频文件完整路径（涵盖 `.mp3 / .emp / .wav / .flac / .ogg`）
    pub sounds: HashMap<String, PathBuf>,
    /// `.dmp` 动作池 32 位 `pool_id` -> 动作库文件路径
    pub pool_id_map: HashMap<u32, PathBuf>,
}

impl AssetCatalog {
    /// 递归扫描用户关联目录与自动发现的默认资产目录，构建完整索引。
    pub fn scan(extra_folders: &[PathBuf]) -> Self {
        let default_asset_root = find_default_asset_root();
        let mut cat = Self {
            default_asset_root: default_asset_root.clone(),
            ..Default::default()
        };

        let mut seen_chars = HashSet::new();
        let mut seen_motions = HashSet::new();
        let mut seen_seqs = HashSet::new();

        let mut scan_roots: Vec<PathBuf> = extra_folders
            .iter()
            .filter(|f| f.is_dir())
            .cloned()
            .collect();
        if let Some(root) = default_asset_root {
            scan_roots.push(root);
        }

        for root in scan_roots {
            collect_assets_recursive(
                &root,
                &mut cat,
                &mut seen_chars,
                &mut seen_motions,
                &mut seen_seqs,
            );
        }

        sort_asset_entries(&mut cat.characters);
        sort_asset_entries(&mut cat.motions);
        // 整曲舞曲优先按“完整长曲 (>=400 B) 在前、短片段在后 + 名称字典序”排序，
        // 使用 sort_by_cached_key 避免排序比较阶段重复触发磁盘元数据系统调用
        cat.sequences.sort_by_cached_key(|a| {
            let is_short = std::fs::metadata(&a.path).is_ok_and(|m| m.len() < 400);
            (is_short, a.name.to_lowercase())
        });
        cat
    }

    /// 返回当前最合适的资产根目录（优先使用用户手动关联的目录，其次使用自动探测目录），
    /// 供「导入 .dcz / .dmp / .dsq / 本地音乐」文件对话框设置默认打开路径。
    pub fn preferred_root(&self, user_folders: &[PathBuf]) -> Option<PathBuf> {
        user_folders
            .iter()
            .find(|p| p.is_dir())
            .cloned()
            .or_else(|| self.default_asset_root.clone())
    }

    /// 按文件名解析音频路径（精确小写匹配失败时，回退按文件主名跨扩展名匹配，如 `.mp3` ↔ `.emp`）。
    pub fn resolve_sound(&self, raw_name: &str) -> Option<PathBuf> {
        let trimmed = raw_name.trim().replace('\\', "/");
        let fname = trimmed.rsplit('/').next().unwrap_or(&trimmed);
        let lower = fname.to_ascii_lowercase();
        if let Some(p) = self.sounds.get(&lower) {
            return Some(p.clone());
        }
        let stem = Path::new(&lower)
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or(&lower);
        for (k, p) in &self.sounds {
            if Path::new(k)
                .file_stem()
                .and_then(|s| s.to_str())
                .is_some_and(|ks| ks == stem)
            {
                return Some(p.clone());
            }
        }
        None
    }

    /// 注册单个手动导入的角色文件至下拉目录。
    pub fn register_single_character(&mut self, path: &Path) {
        register_asset_entry(&mut self.characters, path);
    }

    /// 注册单个手动导入的动作库文件，并同步更新 `pool_id_map`。
    pub fn register_single_motion(&mut self, path: &Path) {
        if let Some(pid) = read_dmp_pool_id(path) {
            self.pool_id_map.insert(pid, path.to_path_buf());
        }
        register_asset_entry(&mut self.motions, path);
    }

    /// 注册单个手动导入的 `.dsq` 整曲序列文件。
    pub fn register_single_sequence(&mut self, path: &Path) {
        register_asset_entry(&mut self.sequences, path);
    }

    /// 首次启动时自动挑选默认展示角色。
    pub fn pick_default_character(&self) -> Option<PathBuf> {
        pick_preferred_entry(&self.characters, &["BoA_Black", "082", "BoA"])
    }

    /// 首次启动时自动挑选默认单段动作。
    pub fn pick_default_motion(&self) -> Option<PathBuf> {
        pick_preferred_entry(&self.motions, &["073", "001", "002"])
    }

    /// 首次启动时自动挑选默认整曲舞曲。
    pub fn pick_default_sequence(&self) -> Option<PathBuf> {
        pick_preferred_entry(
            &self.sequences,
            &["aiya", "No1", "HeyComeOn", "AtlantisPrincess"],
        )
    }

    /// 在舞曲列表中切换到上一首或下一首（支持首尾循环）。
    /// 当 `require_sound == true` 时，自动跳过无配乐的短片段 `.dsq`，确保音乐连续播放不断档。
    pub fn next_sequence(
        &self,
        current: Option<&Path>,
        step_back: bool,
        require_sound: bool,
    ) -> Option<PathBuf> {
        if self.sequences.is_empty() {
            return None;
        }
        let n = self.sequences.len();
        let start = current.and_then(|cp| {
            let cl = cp.to_string_lossy().to_ascii_lowercase();
            self.sequences
                .iter()
                .position(|e| e.path.to_string_lossy().to_ascii_lowercase() == cl)
        });

        for step in 1..=n {
            let idx = match start {
                Some(i) if step_back => (i + n - (step % n)) % n,
                Some(i) => (i + step) % n,
                None => (step - 1) % n,
            };
            let cand = &self.sequences[idx].path;
            if !require_sound {
                return Some(cand.clone());
            }
            if let Ok(sh) = SequenceHandle::load_file(cand)
                && resolve_sequence_sound(cand, &sh.sound_file, self).is_some()
            {
                return Some(cand.clone());
            }
        }
        Some(self.sequences[0].path.clone())
    }
}

/// 扫描指定音频文件所在目录下的全部受支持本地音乐，用于本地音乐连续顺序播放。
pub fn scan_sibling_audio_files(file: &Path) -> Vec<PathBuf> {
    let Some(dir) = file.parent() else {
        return vec![file.to_path_buf()];
    };
    let Ok(rd) = std::fs::read_dir(dir) else {
        return vec![file.to_path_buf()];
    };
    let mut list: Vec<PathBuf> = rd
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.is_file()
                && p.extension().and_then(|e| e.to_str()).is_some_and(|ext| {
                    matches!(
                        ext.to_ascii_lowercase().as_str(),
                        "mp3" | "wav" | "flac" | "ogg" | "m4a" | "emp"
                    )
                })
        })
        .collect();
    list.sort_by(|a, b| {
        a.file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .to_lowercase()
            .cmp(
                &b.file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .to_lowercase(),
            )
    });
    if list.is_empty() {
        list.push(file.to_path_buf());
    }
    list
}

fn sort_asset_entries(list: &mut [AssetEntry]) {
    list.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
}

fn register_asset_entry(list: &mut Vec<AssetEntry>, path: &Path) {
    let key = path.to_string_lossy().to_ascii_lowercase();
    if !list
        .iter()
        .any(|e| e.path.to_string_lossy().to_ascii_lowercase() == key)
    {
        let name = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("unknown")
            .to_string();
        list.push(AssetEntry {
            name,
            path: path.to_path_buf(),
        });
        sort_asset_entries(list);
    }
}

fn pick_preferred_entry(list: &[AssetEntry], preferred: &[&str]) -> Option<PathBuf> {
    for target in preferred {
        if let Some(e) = list
            .iter()
            .find(|item| item.name.eq_ignore_ascii_case(target))
        {
            return Some(e.path.clone());
        }
    }
    list.first().map(|item| item.path.clone())
}

/// 仅读取 `.dmp` 文件前 9 字节头部即可提取 `pool_id`（单文件耗时 < 0.02 ms）。
fn read_dmp_pool_id(path: &Path) -> Option<u32> {
    let mut f = std::fs::File::open(path).ok()?;
    let mut hdr = [0u8; 9];
    f.read_exact(&mut hdr).ok()?;
    if &hdr[0..2] == b"MP" && hdr[2] == 1 {
        Some(u32::from_le_bytes([hdr[3], hdr[4], hdr[5], hdr[6]]))
    } else {
        None
    }
}

/// 自动探测常见本地资产目录位置：
/// 1. 环境变量 `XDDT_ASSETS_DIR`；
/// 2. 当前工作目录及父目录中的 `importable_assets` / `assets`；
/// 3. 可执行文件所在目录及向上最多 5 级祖先目录。
fn find_default_asset_root() -> Option<PathBuf> {
    let mut candidates = Vec::new();
    if let Ok(env_dir) = std::env::var("XDDT_ASSETS_DIR") {
        candidates.push(PathBuf::from(env_dir));
    }
    if let Ok(cwd) = std::env::current_dir() {
        candidates.push(cwd.join("importable_assets"));
        candidates.push(cwd.join("assets"));
        candidates.push(cwd.clone());
        if let Some(p) = cwd.parent() {
            candidates.push(p.join("importable_assets"));
            candidates.push(p.join("assets"));
            candidates.push(p.to_path_buf());
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        let mut cur = exe.parent();
        for _ in 0..5 {
            if let Some(d) = cur {
                candidates.push(d.join("importable_assets"));
                candidates.push(d.join("assets"));
                candidates.push(d.to_path_buf());
                cur = d.parent();
            }
        }
    }

    candidates.into_iter().find(|c| {
        c.join("Characters").is_dir()
            && (c.join("Motions").is_dir() || c.join("Sequences").is_dir())
    })
}

/// 判断 `.dcz` / `.dco` 文件是否属于极小体积的非人形道具（如 216B 海报面片/方块）。
/// `.cfg` 文本组合配置文件本身小于 4 KB，不判定为道具。
pub fn is_likely_prop_dcz(path: &Path) -> bool {
    let is_mesh = path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("dcz") || e.eq_ignore_ascii_case("dco"));
    is_mesh && std::fs::metadata(path).is_ok_and(|m| m.len() < 4096)
}

/// 递归遍历资产目录，将 `.dcz / .dco / .dmp / .dsq` 及各类音频文件分类归档至索引。
fn collect_assets_recursive(
    dir: &Path,
    cat: &mut AssetCatalog,
    seen_chars: &mut HashSet<String>,
    seen_motions: &mut HashSet<String>,
    seen_seqs: &mut HashSet<String>,
) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    for ent in rd.flatten() {
        let path = ent.path();
        let Ok(ft) = ent.file_type() else {
            continue;
        };
        if ft.is_dir() {
            collect_assets_recursive(&path, cat, seen_chars, seen_motions, seen_seqs);
        } else if ft.is_file() {
            let ext = path
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            let key = path.to_string_lossy().to_ascii_lowercase();
            let name = path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("unknown")
                .to_string();
            match ext.as_str() {
                "dcz" | "dco" => {
                    // 目录批量索引时自动跳过 < 4 KB 的平面海报/道具面片，确保下拉框均为完整 3D 人偶
                    if !is_likely_prop_dcz(&path) && seen_chars.insert(key) {
                        cat.characters.push(AssetEntry { name, path });
                    }
                }
                "cfg" => {
                    // 索引包含有效 3D 人偶的角色组合/编队配置（标记 [组合] 便于筛选）
                    if cfg_has_valid_dancer(&path) && seen_chars.insert(key) {
                        cat.characters.push(AssetEntry {
                            name: format!("{name} [组合]"),
                            path,
                        });
                    }
                }
                "dmp" => {
                    if seen_motions.insert(key) {
                        if let Some(pid) = read_dmp_pool_id(&path) {
                            cat.pool_id_map.insert(pid, path.clone());
                        }
                        cat.motions.push(AssetEntry { name, path });
                    }
                }
                "dsq" => {
                    if seen_seqs.insert(key) {
                        cat.sequences.push(AssetEntry { name, path });
                    }
                }
                "mp3" | "emp" | "wav" | "flac" | "ogg" | "m4a" => {
                    if let Some(fname) = path.file_name().and_then(|s| s.to_str()) {
                        cat.sounds.entry(fname.to_ascii_lowercase()).or_insert(path);
                    }
                }
                _ => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn app_config_sanitize_and_atomic_save_roundtrip() {
        let mut cfg = AppConfig {
            dancer_scale: 99.0,
            dancer_opacity: f32::NAN,
            dancer_yaw_deg: -999.0,
            target_fps: 500,
            speed_multiplier: 0.0,
            music_volume: -1.0,
            slideshow_interval_secs: 1,
            dancer_pos: Some((-32000, -32000)),
            ..AppConfig::default()
        };
        cfg.sanitize();
        assert_eq!(cfg.dancer_scale, 2.0);
        assert_eq!(cfg.dancer_opacity, 1.0);
        assert_eq!(cfg.dancer_yaw_deg, -180.0);
        assert_eq!(cfg.target_fps, 60);
        assert_eq!(cfg.speed_multiplier, 0.25);
        assert_eq!(cfg.music_volume, 0.0);
        assert_eq!(cfg.slideshow_interval_secs, 10);
        assert_eq!(cfg.dancer_pos, None);

        let tmp = std::env::temp_dir().join("xddt_config_atomic_test.json");
        let _ = std::fs::remove_file(&tmp);
        cfg.save_to_path(&tmp).expect("原子写盘应成功");
        let loaded: AppConfig =
            serde_json::from_str(&std::fs::read_to_string(&tmp).unwrap()).unwrap();
        let _ = std::fs::remove_file(&tmp);
        assert_eq!(loaded.dancer_scale, 2.0);
        assert_eq!(loaded.target_fps, 60);

        let log_path = std::env::temp_dir().join("xddt_diag_log_test.log");
        let _ = std::fs::remove_file(&log_path);
        append_diag_log_to_path(&log_path, "test error entry");
        let log_content = std::fs::read_to_string(&log_path).unwrap();
        let _ = std::fs::remove_file(&log_path);
        assert!(log_content.contains("test error entry"));
    }

    #[test]
    fn catalog_filters_prop_dcz_and_prioritizes_full_songs() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .join("importable_assets");
        if !root.exists() {
            return;
        }
        let cat = AssetCatalog::scan(std::slice::from_ref(&root));
        assert!(cat.characters.len() >= 300, "应索引 300+ 完整人形角色");
        assert!(
            cat.characters.iter().all(|c| !is_likely_prop_dcz(&c.path)),
            "目录索引不应混入 <4KB 平面道具模型"
        );
        assert!(
            !cat.sequences.is_empty()
                && std::fs::metadata(&cat.sequences[0].path).is_ok_and(|m| m.len() >= 400),
            "舞曲列表首位应为完整长曲而非短片段: {:?}",
            cat.sequences.first()
        );
        assert!(
            cat.pick_default_character()
                .unwrap()
                .file_stem()
                .unwrap()
                .to_string_lossy()
                .eq_ignore_ascii_case("BoA_Black")
        );
        assert!(
            cat.pick_default_sequence()
                .unwrap()
                .file_stem()
                .unwrap()
                .to_string_lossy()
                .eq_ignore_ascii_case("aiya")
        );
    }
}
