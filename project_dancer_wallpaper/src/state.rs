use crate::wallpaper::{get_current_os_wallpaper, WallpaperFit};
use directories::ProjectDirs;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::io::Read;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    pub dancer_visible: bool,
    pub dancer_paused: bool,
    pub click_through: bool,
    pub always_on_top: bool,
    pub auto_pause_fullscreen: bool,
    pub dancer_scale: f32,
    pub dancer_opacity: f32,
    pub dancer_yaw_deg: f32,
    pub target_fps: u32,
    pub speed_multiplier: f32,
    pub dancer_pos: Option<(i32, i32)>,
    pub selected_character: Option<PathBuf>,
    pub selected_motion: Option<PathBuf>,
    pub selected_clip_idx: u32,
    pub selected_sequence: Option<PathBuf>,
    pub custom_music_path: Option<PathBuf>,
    pub music_volume: f32,
    pub music_muted: bool,
    pub music_auto_next: bool,
    pub asset_folders: Vec<PathBuf>,
    pub wallpaper_fit: WallpaperFit,
    pub current_wallpaper: Option<PathBuf>,
    pub wallpaper_history: Vec<PathBuf>,
    pub wallpaper_folders: Vec<PathBuf>,
    pub wallpaper_files: Vec<PathBuf>,
    pub slideshow_enabled: bool,
    pub slideshow_interval_secs: u64,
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
    pub fn data_dir() -> PathBuf {
        if let Some(pd) = ProjectDirs::from("com", "DancerWallpaper", "DancerWallpaper") {
            let dir = pd.config_dir().to_path_buf();
            let _ = std::fs::create_dir_all(&dir);
            return dir;
        }
        PathBuf::from(".")
    }

    pub fn config_path() -> PathBuf {
        Self::data_dir().join("config.json")
    }

    /// Returns (config, is_first_run).
    pub fn load() -> (Self, bool) {
        let p = Self::config_path();
        if let Ok(raw) = std::fs::read_to_string(&p) {
            if let Ok(mut cfg) = serde_json::from_str::<Self>(&raw) {
                if cfg.current_wallpaper.is_none() {
                    cfg.current_wallpaper = get_current_os_wallpaper();
                }
                return (cfg, false);
            }
        }
        let mut cfg = Self::default();
        if let Some(wp) = cfg.current_wallpaper.clone() {
            cfg.wallpaper_history.push(wp);
        }
        (cfg, true)
    }

    pub fn save(&self) {
        if let Ok(json) = serde_json::to_string_pretty(self) {
            let _ = std::fs::write(Self::config_path(), json);
        }
    }

    pub fn push_wallpaper_history(&mut self, path: PathBuf) {
        self.current_wallpaper = Some(path.clone());
        self.wallpaper_history.retain(|p| p != &path);
        self.wallpaper_history.insert(0, path);
        self.wallpaper_history.truncate(8);
        self.save();
    }

    pub fn add_wallpaper_folder(&mut self, folder: PathBuf) -> bool {
        let key = folder.to_string_lossy().to_ascii_lowercase();
        if self
            .wallpaper_folders
            .iter()
            .any(|p| p.to_string_lossy().to_ascii_lowercase() == key)
        {
            return false;
        }
        self.wallpaper_folders.push(folder);
        self.save();
        true
    }

    pub fn add_wallpaper_files(&mut self, files: Vec<PathBuf>) -> usize {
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
            self.save();
        }
        added
    }

    pub fn add_asset_folder(&mut self, folder: PathBuf) -> bool {
        let key = folder.to_string_lossy().to_ascii_lowercase();
        if self
            .asset_folders
            .iter()
            .any(|p| p.to_string_lossy().to_ascii_lowercase() == key)
        {
            return false;
        }
        self.asset_folders.push(folder);
        self.save();
        true
    }
}

#[derive(Debug, Clone)]
pub struct AssetEntry {
    pub name: String,
    pub path: PathBuf,
}

#[derive(Debug, Default)]
pub struct AssetCatalog {
    pub default_asset_root: Option<PathBuf>,
    pub characters: Vec<AssetEntry>,
    pub motions: Vec<AssetEntry>,
    pub sequences: Vec<AssetEntry>,
    pub sounds: HashMap<String, PathBuf>,
    pub pool_id_map: HashMap<u32, PathBuf>,
}

impl AssetCatalog {
    pub fn scan(extra_folders: &[PathBuf]) -> Self {
        let default_asset_root = find_default_asset_root();
        let mut cat = Self {
            default_asset_root: default_asset_root.clone(),
            characters: Vec::new(),
            motions: Vec::new(),
            sequences: Vec::new(),
            sounds: HashMap::new(),
            pool_id_map: HashMap::new(),
        };

        let mut seen_chars = HashSet::new();
        let mut seen_motions = HashSet::new();
        let mut seen_seqs = HashSet::new();

        let mut scan_roots: Vec<PathBuf> = Vec::new();
        for f in extra_folders {
            if f.is_dir() {
                scan_roots.push(f.clone());
            }
        }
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

        cat.characters
            .sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
        cat.motions
            .sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
        cat.sequences
            .sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
        cat
    }

    pub fn resolve_sound(&self, raw_name: &str) -> Option<PathBuf> {
        let trimmed = raw_name.trim().replace('\\', "/");
        let fname = trimmed.rsplit('/').next().unwrap_or(&trimmed);
        let lower = fname.to_ascii_lowercase();
        if let Some(p) = self.sounds.get(&lower) {
            return Some(p.clone());
        }
        // Fallback: match by file stem (handles .mp3 <-> .emp naming differences)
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

    pub fn register_single_character(&mut self, path: &Path) {
        let key = path.to_string_lossy().to_ascii_lowercase();
        if !self
            .characters
            .iter()
            .any(|e| e.path.to_string_lossy().to_ascii_lowercase() == key)
        {
            let name = path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("unknown")
                .to_string();
            self.characters.push(AssetEntry {
                name,
                path: path.to_path_buf(),
            });
            self.characters
                .sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
        }
    }

    pub fn register_single_motion(&mut self, path: &Path) {
        let key = path.to_string_lossy().to_ascii_lowercase();
        if let Some(pid) = read_dmp_pool_id(path) {
            self.pool_id_map.insert(pid, path.to_path_buf());
        }
        if !self
            .motions
            .iter()
            .any(|e| e.path.to_string_lossy().to_ascii_lowercase() == key)
        {
            let name = path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("unknown")
                .to_string();
            self.motions.push(AssetEntry {
                name,
                path: path.to_path_buf(),
            });
            self.motions
                .sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
        }
    }

    pub fn register_single_sequence(&mut self, path: &Path) {
        let key = path.to_string_lossy().to_ascii_lowercase();
        if !self
            .sequences
            .iter()
            .any(|e| e.path.to_string_lossy().to_ascii_lowercase() == key)
        {
            let name = path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("unknown")
                .to_string();
            self.sequences.push(AssetEntry {
                name,
                path: path.to_path_buf(),
            });
            self.sequences
                .sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
        }
    }

    pub fn pick_default_character(&self) -> Option<PathBuf> {
        for preferred in ["BoA_Black", "082", "BoA"] {
            if let Some(e) = self
                .characters
                .iter()
                .find(|c| c.name.eq_ignore_ascii_case(preferred))
            {
                return Some(e.path.clone());
            }
        }
        self.characters.first().map(|c| c.path.clone())
    }

    pub fn pick_default_motion(&self) -> Option<PathBuf> {
        for preferred in ["073", "001", "002"] {
            if let Some(e) = self
                .motions
                .iter()
                .find(|m| m.name.eq_ignore_ascii_case(preferred))
            {
                return Some(e.path.clone());
            }
        }
        self.motions.first().map(|m| m.path.clone())
    }

    pub fn pick_default_sequence(&self) -> Option<PathBuf> {
        for preferred in ["aiya", "No1", "ComeOn", "AtlantisPrincess"] {
            if let Some(e) = self
                .sequences
                .iter()
                .find(|s| s.name.eq_ignore_ascii_case(preferred))
            {
                return Some(e.path.clone());
            }
        }
        self.sequences.first().map(|s| s.path.clone())
    }

    pub fn next_sequence(&self, current: Option<&Path>, step_back: bool) -> Option<PathBuf> {
        if self.sequences.is_empty() {
            return None;
        }
        let n = self.sequences.len();
        let cur_idx = current.and_then(|cp| {
            let cl = cp.to_string_lossy().to_ascii_lowercase();
            self.sequences
                .iter()
                .position(|e| e.path.to_string_lossy().to_ascii_lowercase() == cl)
        });
        let next_idx = match cur_idx {
            Some(i) if step_back => (i + n - 1) % n,
            Some(i) => (i + 1) % n,
            None => 0,
        };
        Some(self.sequences[next_idx].path.clone())
    }
}

/// Fast 9-byte header read of .dmp Motion Pool to map `pool_id -> file_path` in < 0.02 ms/file.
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

fn find_default_asset_root() -> Option<PathBuf> {
    let mut candidates = Vec::new();
    if let Ok(cwd) = std::env::current_dir() {
        candidates.push(cwd.join("importable_assets"));
        candidates.push(cwd.clone());
        if let Some(p) = cwd.parent() {
            candidates.push(p.join("importable_assets"));
            candidates.push(p.to_path_buf());
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        let mut cur = exe.parent();
        for _ in 0..5 {
            if let Some(d) = cur {
                candidates.push(d.join("importable_assets"));
                candidates.push(d.to_path_buf());
                cur = d.parent();
            }
        }
    }
    candidates.push(PathBuf::from(r"c:\XMWJJ\xiaorui-D-Player\importable_assets"));

    for c in candidates {
        if c.join("Characters").is_dir()
            && (c.join("Motions").is_dir() || c.join("Sequences").is_dir())
        {
            return Some(c);
        }
    }
    None
}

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
                "dcz" => {
                    if seen_chars.insert(key) {
                        cat.characters.push(AssetEntry { name, path });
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
                "mp3" | "emp" | "wav" | "flac" | "ogg" => {
                    if let Some(fname) = path.file_name().and_then(|s| s.to_str()) {
                        cat.sounds
                            .entry(fname.to_ascii_lowercase())
                            .or_insert(path);
                    }
                }
                _ => {}
            }
        }
    }
}
