//! Xiaoru Desktop Dynamic Tools 主程序入口与事件循环调度中心。
//! 协调以下子系统在单线程消息循环与后台扫描线程间低占用协作：
//! - 桌面透明 3D 跳舞人偶窗口（DirectX 12 离屏渲染 + Win32 Layered Alpha）；
//! - WASAPI 音频播放与 `.dsq` 整曲节拍编舞同步；
//! - 海量图片壁纸异步扫描与定时轮播；
//! - 常驻系统托盘图标与 Bing 风格迷你弹出控制面板；
//! - 全屏独占游戏/视频自动节能暂停与内存工作集裁剪。

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod audio;
mod choreo;
mod dcomp;
mod ffi;
mod panel;
mod renderer;
mod state;
mod tray;
mod wallpaper;

use crate::audio::AudioPlayer;
use crate::choreo::LoadedSequence;
use crate::dcomp::{
    apply_dancer_window_style, compute_dancer_center_pos, compute_dancer_default_pos,
    compute_tray_panel_pos, current_process_memory_mb, is_fullscreen_app_active, set_panel_topmost,
    style_tray_panel, trim_working_set,
};
use crate::ffi::{CharacterHandle, MotionPoolHandle};
use crate::panel::{PanelTelemetry, TrayPanel};
use crate::renderer::{DancerRenderer, GpuContext};
use crate::state::{AppConfig, AssetCatalog, is_likely_prop_dcz};
use crate::tray::{TrayController, UserEvent};
use crate::wallpaper::{WallpaperPlaylist, apply_os_wallpaper, scan_wallpaper_sources};

use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};
use winit::application::ApplicationHandler;
use winit::dpi::{LogicalSize, PhysicalPosition, PhysicalSize};
use winit::event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
use winit::keyboard::{KeyCode, PhysicalKey};
use winit::window::{Window, WindowAttributes, WindowId};

/// 3D 桌面人偶 1.0x 默认逻辑窗口尺寸（像素）
const BASE_DANCER_W: f32 = 300.0;
const BASE_DANCER_H: f32 = 420.0;
/// 托盘迷你控制面板逻辑窗口尺寸（像素）
const PANEL_W: f64 = 384.0;
const PANEL_H: f64 = 668.0;

/// 应用主状态机，统一持有窗口、渲染器、音频、编舞、壁纸轮播与持久化配置。
struct App {
    proxy: EventLoopProxy<UserEvent>,
    cfg: AppConfig,
    catalog: AssetCatalog,
    gpu: Option<GpuContext>,
    tray: Option<TrayController>,

    dancer_window: Option<Arc<Window>>,
    dancer_renderer: Option<DancerRenderer>,
    character: Option<CharacterHandle>,
    motion: Option<MotionPoolHandle>,
    sequence: Option<LoadedSequence>,
    audio: AudioPlayer,
    seq_clock_secs: f32,

    panel: Option<TrayPanel>,
    panel_visible: bool,

    playlist: WallpaperPlaylist,
    scanning_wallpapers: bool,
    next_slide_at: Option<Instant>,

    frame_f: f32,
    last_tick: Instant,
    next_frame_at: Instant,
    last_telemetry_at: Instant,
    cached_mem_mb: f32,
    effective_fps: f32,
    fullscreen_auto_paused: bool,
    show_panel_on_start: bool,
    /// 后台系统文件/文件夹选择对话框防重入标记
    dialog_open: bool,
}

impl App {
    fn new(proxy: EventLoopProxy<UserEvent>, force_show_panel: bool) -> Self {
        let (mut cfg, is_first_run) = AppConfig::load();
        let catalog = AssetCatalog::scan(&cfg.asset_folders);

        let mut healed = false;
        if cfg
            .selected_character
            .as_ref()
            .is_none_or(|p| !p.exists() || is_likely_prop_dcz(p))
            && let Some(def_ch) = catalog.pick_default_character()
        {
            cfg.selected_character = Some(def_ch);
            healed = true;
        }
        if cfg.selected_motion.as_ref().is_none_or(|p| !p.exists()) {
            cfg.selected_motion = catalog.pick_default_motion();
            healed = true;
        }
        // 若当前选中的 .dsq 不存在或属于极短无配乐片段（<400B），自动回退到完整原曲舞曲
        if cfg
            .selected_sequence
            .as_ref()
            .is_none_or(|p| !p.exists() || std::fs::metadata(p).is_ok_and(|m| m.len() < 400))
            && let Some(def_seq) = catalog.pick_default_sequence()
        {
            cfg.selected_sequence = Some(def_seq);
            healed = true;
        }
        if is_first_run || healed {
            cfg.save();
        }

        let show_panel = force_show_panel || is_first_run;
        let now = Instant::now();
        let next_slide_at = if cfg.slideshow_enabled {
            Some(now + Duration::from_secs(cfg.slideshow_interval_secs.max(10)))
        } else {
            None
        };

        let audio = AudioPlayer::new(cfg.music_volume, cfg.music_muted);

        let mut app = Self {
            proxy,
            cfg,
            catalog,
            gpu: None,
            tray: None,
            dancer_window: None,
            dancer_renderer: None,
            character: None,
            motion: None,
            sequence: None,
            audio,
            seq_clock_secs: 0.0,
            panel: None,
            panel_visible: show_panel,
            playlist: WallpaperPlaylist::new(),
            scanning_wallpapers: false,
            next_slide_at,
            frame_f: 0.0,
            last_tick: now,
            next_frame_at: now,
            last_telemetry_at: now,
            cached_mem_mb: current_process_memory_mb(),
            effective_fps: 0.0,
            fullscreen_auto_paused: false,
            show_panel_on_start: show_panel,
            dialog_open: false,
        };
        app.trigger_wallpaper_scan();
        app
    }

    fn hwnd_of(window: &Window) -> Option<isize> {
        match window.window_handle().ok()?.as_raw() {
            RawWindowHandle::Win32(h) => Some(h.hwnd.get()),
            _ => None,
        }
    }

    fn trigger_wallpaper_scan(&mut self) {
        if self.cfg.wallpaper_folders.is_empty() && self.cfg.wallpaper_files.is_empty() {
            self.playlist.set_entries(
                Vec::new(),
                self.cfg.current_wallpaper.as_deref(),
                self.cfg.slideshow_shuffle,
            );
            self.scanning_wallpapers = false;
            return;
        }
        self.scanning_wallpapers = true;
        let folders = self.cfg.wallpaper_folders.clone();
        let files = self.cfg.wallpaper_files.clone();
        let proxy = self.proxy.clone();
        std::thread::spawn(move || {
            let entries = scan_wallpaper_sources(&folders, &files);
            let _ = proxy.send_event(UserEvent::WallpaperLibraryScanned(entries));
        });
    }

    fn reset_slideshow_timer(&mut self) {
        if self.cfg.slideshow_enabled && !self.playlist.is_empty() {
            let secs = self.cfg.slideshow_interval_secs.max(10);
            self.next_slide_at = Some(Instant::now() + Duration::from_secs(secs));
        } else {
            self.next_slide_at = None;
        }
        self.sync_tray_checks();
    }

    fn sync_audio_state(&mut self) {
        self.audio.set_volume(self.cfg.music_volume);
        self.audio.set_muted(self.cfg.music_muted);
        let should_pause =
            !self.cfg.dancer_visible || self.cfg.dancer_paused || self.fullscreen_auto_paused;
        self.audio.set_paused(should_pause);
        self.sync_tray_checks();
    }

    fn load_character_path(&mut self, path: PathBuf) {
        match CharacterHandle::load_file(&path) {
            Ok(ch) => {
                if let (Some(gpu), Some(ren)) = (&self.gpu, &mut self.dancer_renderer) {
                    ren.upload_character(gpu, &ch);
                }
                self.catalog.register_single_character(&path);
                let name = path
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or("人偶")
                    .to_string();
                let vcount = ch.vertex_count;
                self.character = Some(ch);
                self.cfg.selected_character = Some(path);
                if !self.cfg.dancer_visible {
                    self.cfg.dancer_visible = true;
                    self.sync_dancer_window_style();
                }
                self.cfg.save();
                self.render_dancer_now();
                let note = if vcount < 100 {
                    format!("已加载模型：{name}（仅 {vcount} 顶点，可能为场景道具而非人物）")
                } else {
                    format!("已加载人偶：{name}")
                };
                self.set_toast(note);
            }
            Err(e) => self.set_toast(e),
        }
    }

    fn load_motion_path(&mut self, path: PathBuf) {
        match MotionPoolHandle::load_file(&path) {
            Ok(pool) => {
                self.catalog.register_single_motion(&path);
                let name = path
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("动画")
                    .to_string();
                let clips = pool.clip_count;
                self.sequence = None; // 退出 .dsq 整曲模式，切入单段自由动作模式
                self.motion = Some(pool);
                self.cfg.selected_motion = Some(path);
                self.cfg.selected_clip_idx = 0;
                self.cfg.dancer_paused = false;
                self.frame_f = 0.0;
                self.cfg.save();
                self.sync_audio_state();
                self.render_dancer_now();
                self.set_toast(format!("已切换单段动作：{name} ({clips} 段)"));
            }
            Err(e) => self.set_toast(e),
        }
    }

    fn load_sequence_path(&mut self, path: PathBuf, auto_play_audio: bool) {
        match LoadedSequence::load(&path, &self.catalog) {
            Ok(loaded) => {
                self.catalog.register_single_sequence(&path);
                let seq_name = path
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("舞曲")
                    .to_string();
                let sound_msg = if auto_play_audio {
                    if let Some(sp) = &loaded.matched_sound {
                        match self.audio.play_file(sp) {
                            Ok(_) => format!("（已同步配乐 {}）", loaded.seq.sound_file),
                            Err(e) => format!("（配乐加载失败: {e}）"),
                        }
                    } else if !loaded.seq.sound_file.is_empty() {
                        self.audio.stop();
                        format!("（未找到配乐 {}）", loaded.seq.sound_file)
                    } else {
                        self.audio.stop();
                        "（该序列无配乐）".to_string()
                    }
                } else {
                    String::new()
                };

                self.sequence = Some(loaded);
                self.seq_clock_secs = 0.0;
                self.cfg.selected_sequence = Some(path);
                self.cfg.custom_music_path = None;
                self.cfg.dancer_paused = false;
                if !self.cfg.dancer_visible {
                    self.cfg.dancer_visible = true;
                    self.sync_dancer_window_style();
                }
                self.cfg.save();
                self.sync_audio_state();
                self.render_dancer_now();
                self.set_toast(format!("正在跳整曲：{seq_name} {sound_msg}"));
            }
            Err(e) => self.set_toast(e),
        }
    }

    fn load_custom_music_path(&mut self, path: PathBuf) {
        match self.audio.play_file(&path) {
            Ok(_) => {
                let name = path
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or("音乐")
                    .to_string();
                self.cfg.custom_music_path = Some(path);
                self.cfg.dancer_paused = false;
                self.cfg.music_muted = false;
                self.cfg.save();
                self.sync_audio_state();
                self.set_toast(format!("正在播放自定义音乐：{name}"));
            }
            Err(e) => self.set_toast(e),
        }
    }

    fn step_sequence(&mut self, step_back: bool) {
        if let Some(next_p) = self
            .catalog
            .next_sequence(self.cfg.selected_sequence.as_deref(), step_back)
        {
            self.load_sequence_path(next_p, true);
        } else {
            self.set_toast("未找到 .dsq 舞曲，请先关联资产目录或导入 .dsq".to_string());
        }
    }

    fn apply_wallpaper(&mut self, path: PathBuf) {
        let cache = AppConfig::data_dir().join("wallpapers");
        match apply_os_wallpaper(&path, self.cfg.wallpaper_fit, &cache) {
            Ok(applied) => {
                self.cfg.push_wallpaper_history(applied.clone());
                let name = applied
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or("壁纸");
                self.set_toast(format!("已应用壁纸：{name}"));
            }
            Err(e) => self.set_toast(e),
        }
    }

    fn step_wallpaper_next(&mut self) {
        if let Some(p) = self.playlist.step_next(self.cfg.slideshow_shuffle) {
            self.apply_wallpaper(p);
            self.reset_slideshow_timer();
        } else {
            self.set_toast("壁纸图库为空，请先添加壁纸文件夹或图片".to_string());
        }
    }

    fn step_wallpaper_prev(&mut self) {
        if let Some(p) = self.playlist.step_prev(self.cfg.slideshow_shuffle) {
            self.apply_wallpaper(p);
            self.reset_slideshow_timer();
        } else {
            self.set_toast("壁纸图库为空，请先添加壁纸文件夹或图片".to_string());
        }
    }

    fn step_wallpaper_random(&mut self) {
        if let Some(p) = self.playlist.jump_random(self.cfg.slideshow_shuffle) {
            self.apply_wallpaper(p);
            self.reset_slideshow_timer();
        }
    }

    fn set_toast(&mut self, msg: String) {
        if let Some(p) = &mut self.panel {
            p.status_toast = Some(msg);
            if self.panel_visible {
                p.window.request_redraw();
            }
        }
    }

    fn sync_tray_checks(&self) {
        if let Some(tray) = &self.tray {
            tray.sync_checks(
                self.cfg.slideshow_enabled,
                self.cfg.music_muted,
                self.cfg.dancer_visible,
                self.cfg.dancer_paused,
                self.cfg.click_through,
                self.cfg.always_on_top,
            );
        }
    }

    fn sync_dancer_window_style(&mut self) {
        if let Some(win) = &self.dancer_window {
            win.set_visible(self.cfg.dancer_visible);
            if let Some(hwnd) = Self::hwnd_of(win) {
                apply_dancer_window_style(hwnd, self.cfg.click_through, self.cfg.always_on_top);
            }
        }
        self.sync_audio_state();
    }

    fn apply_dancer_scale(&mut self) {
        if let Some(win) = &self.dancer_window {
            let w = (BASE_DANCER_W * self.cfg.dancer_scale).round() as u32;
            let h = (BASE_DANCER_H * self.cfg.dancer_scale).round() as u32;
            let _ = win.request_inner_size(LogicalSize::new(w, h));
        }
    }

    fn toggle_panel(&mut self) {
        self.panel_visible = !self.panel_visible;
        if let Some(p) = &self.panel {
            if self.panel_visible {
                let sz = p.window.outer_size();
                let (x, y) = compute_tray_panel_pos(sz.width as i32, sz.height as i32);
                p.window.set_outer_position(PhysicalPosition::new(x, y));
                p.window.set_visible(true);
                p.window.focus_window();
                p.window.request_redraw();
            } else {
                p.window.set_visible(false);
                trim_working_set();
            }
        }
    }

    fn hide_panel(&mut self) {
        self.panel_visible = false;
        if let Some(p) = &self.panel {
            p.window.set_visible(false);
        }
        trim_working_set();
    }

    fn center_dancer(&mut self) {
        self.cfg.dancer_visible = true;
        if let Some(win) = &self.dancer_window {
            let sz = win.outer_size();
            let (cx, cy) = compute_dancer_center_pos(sz.width as i32, sz.height as i32);
            win.set_outer_position(PhysicalPosition::new(cx, cy));
            self.cfg.dancer_pos = Some((cx, cy));
            self.cfg.save();
            win.request_redraw();
        }
        self.sync_dancer_window_style();
        self.set_toast("已将桌面人偶居中到主屏幕".to_string());
    }

    /// 在独立后台线程启动原生系统对话框，避免阻塞 winit 事件循环重绘，
    /// 同时临时取消面板置顶防止遮挡对话框。
    fn spawn_file_dialog<F>(&mut self, task: F)
    where
        F: FnOnce(EventLoopProxy<UserEvent>) + Send + 'static,
    {
        if self.dialog_open {
            return;
        }
        self.dialog_open = true;
        if let Some(p) = &self.panel
            && let Some(hwnd) = Self::hwnd_of(&p.window)
        {
            set_panel_topmost(hwnd, false);
        }
        let proxy = self.proxy.clone();
        std::thread::spawn(move || {
            task(proxy);
        });
    }

    /// 后台对话框关闭后恢复面板置顶状态并解除重入锁。
    fn finish_file_dialog(&mut self) {
        self.dialog_open = false;
        if let Some(p) = &self.panel
            && let Some(hwnd) = Self::hwnd_of(&p.window)
        {
            set_panel_topmost(hwnd, true);
            if self.panel_visible {
                p.window.request_redraw();
            }
        }
    }

    /// 打开多选文件对话框导入单张或多张壁纸图片。
    fn pick_and_import_wallpaper_files(&mut self) {
        self.spawn_file_dialog(|proxy| {
            let ev = match rfd::FileDialog::new()
                .set_title("导入一张或多张壁纸图片 (支持多选轮播)")
                .add_filter("图片文件", &["jpg", "jpeg", "png", "bmp", "webp"])
                .pick_files()
            {
                Some(paths) if !paths.is_empty() => UserEvent::DialogPickedWallpaperFiles(paths),
                _ => UserEvent::DialogCancelled,
            };
            let _ = proxy.send_event(ev);
        });
    }

    /// 打开目录选择框添加壁纸文件夹并启动后台异步索引。
    fn pick_and_import_wallpaper_folder(&mut self) {
        self.spawn_file_dialog(|proxy| {
            let ev = match rfd::FileDialog::new()
                .set_title("选择壁纸文件夹 (支持海量图片递归扫描与轮播)")
                .pick_folder()
            {
                Some(folder) => UserEvent::DialogPickedWallpaperFolder(folder),
                None => UserEvent::DialogCancelled,
            };
            let _ = proxy.send_event(ev);
        });
    }

    /// 打开文件对话框导入单个 3D 角色模型（`.dcz` / `.dco`）。
    fn pick_and_import_character(&mut self) {
        let start_dir = self
            .catalog
            .preferred_root(&self.cfg.asset_folders)
            .map(|r| {
                let sub = r.join("Characters");
                if sub.is_dir() { sub } else { r }
            });
        self.spawn_file_dialog(move |proxy| {
            let mut dlg = rfd::FileDialog::new()
                .set_title("导入 3D 人偶模型 (.dcz / .dco)")
                .add_filter("3D 角色模型", &["dcz", "dco"]);
            if let Some(dir) = start_dir {
                dlg = dlg.set_directory(dir);
            }
            let ev = match dlg.pick_file() {
                Some(path) => UserEvent::DialogPickedCharacter(path),
                None => UserEvent::DialogCancelled,
            };
            let _ = proxy.send_event(ev);
        });
    }

    /// 打开文件对话框导入单段骨骼动作库（`.dmp`）。
    fn pick_and_import_motion(&mut self) {
        let start_dir = self
            .catalog
            .preferred_root(&self.cfg.asset_folders)
            .map(|r| {
                let sub = r.join("Motions");
                if sub.is_dir() { sub } else { r }
            });
        self.spawn_file_dialog(move |proxy| {
            let mut dlg = rfd::FileDialog::new()
                .set_title("导入单段舞蹈动作库 (.dmp)")
                .add_filter("骨骼动作库", &["dmp"]);
            if let Some(dir) = start_dir {
                dlg = dlg.set_directory(dir);
            }
            let ev = match dlg.pick_file() {
                Some(path) => UserEvent::DialogPickedMotion(path),
                None => UserEvent::DialogCancelled,
            };
            let _ = proxy.send_event(ev);
        });
    }

    /// 打开文件对话框导入整曲编舞序列（`.dsq`），自动匹配原曲音频与所需动作池。
    fn pick_and_import_sequence(&mut self) {
        let start_dir = self
            .catalog
            .preferred_root(&self.cfg.asset_folders)
            .map(|r| {
                let sub = r.join("Sequences");
                if sub.is_dir() { sub } else { r }
            });
        self.spawn_file_dialog(move |proxy| {
            let mut dlg = rfd::FileDialog::new()
                .set_title("导入整曲舞蹈序列 (.dsq，自动匹配配乐与全套动作)")
                .add_filter("整曲编舞序列", &["dsq"]);
            if let Some(dir) = start_dir {
                dlg = dlg.set_directory(dir);
            }
            let ev = match dlg.pick_file() {
                Some(path) => UserEvent::DialogPickedSequence(path),
                None => UserEvent::DialogCancelled,
            };
            let _ = proxy.send_event(ev);
        });
    }

    /// 打开文件对话框导入本地音乐覆盖当前伴奏。
    fn pick_and_import_custom_music(&mut self) {
        let start_dir = self
            .catalog
            .preferred_root(&self.cfg.asset_folders)
            .map(|r| {
                let sub = r.join("Sounds");
                if sub.is_dir() { sub } else { r }
            });
        self.spawn_file_dialog(move |proxy| {
            let mut dlg = rfd::FileDialog::new()
                .set_title("导入本地音乐伴奏 (.mp3 / .wav / .flac / .ogg / .emp)")
                .add_filter("音频文件", &["mp3", "wav", "flac", "ogg", "m4a", "emp"]);
            if let Some(dir) = start_dir {
                dlg = dlg.set_directory(dir);
            }
            let ev = match dlg.pick_file() {
                Some(path) => UserEvent::DialogPickedCustomMusic(path),
                None => UserEvent::DialogCancelled,
            };
            let _ = proxy.send_event(ev);
        });
    }

    /// 关联外部资产目录并在后台弹出文件夹选择框。
    fn pick_and_import_asset_folder(&mut self) {
        let start_dir = self.catalog.preferred_root(&self.cfg.asset_folders);
        self.spawn_file_dialog(move |proxy| {
            let mut dlg =
                rfd::FileDialog::new().set_title("选择人偶与舞曲资产目录 (例如 importable_assets)");
            if let Some(dir) = start_dir {
                dlg = dlg.set_directory(dir);
            }
            let ev = match dlg.pick_folder() {
                Some(folder) => UserEvent::DialogPickedAssetFolder(folder),
                None => UserEvent::DialogCancelled,
            };
            let _ = proxy.send_event(ev);
        });
    }

    /// 重建资产索引；若当前未加载有效人偶（或仅加载了小道具）或未在播音乐，自动装载默认人偶与整曲。
    fn reload_asset_catalog(&mut self, new_folder: Option<PathBuf>) {
        if let Some(folder) = new_folder {
            self.cfg.add_asset_folder(folder);
        }
        self.catalog = AssetCatalog::scan(&self.cfg.asset_folders);
        let msg = format!(
            "已索引：{} 人偶 / {} 舞曲 / {} 动作 / {} 音频",
            self.catalog.characters.len(),
            self.catalog.sequences.len(),
            self.catalog.motions.len(),
            self.catalog.sounds.len()
        );

        let need_char = self.character.as_ref().is_none_or(|c| c.vertex_count < 100);
        if need_char && let Some(p) = self.catalog.pick_default_character() {
            self.load_character_path(p);
        }
        let need_seq = self.sequence.is_none() || !self.audio.has_track();
        if need_seq && let Some(p) = self.catalog.pick_default_sequence() {
            self.load_sequence_path(p, true);
        }
        self.set_toast(msg);
    }

    fn render_dancer_now(&mut self) {
        let (Some(gpu), Some(ren)) = (&self.gpu, &mut self.dancer_renderer) else {
            return;
        };

        if let Some(seq) = &self.sequence {
            let pos = if self.audio.has_track() {
                self.audio.position_secs()
            } else {
                self.seq_clock_secs
            };
            if let Some((pool, clip_idx, frame_f)) = seq.sample_at(pos, self.audio.duration_secs())
            {
                ren.render_frame(
                    gpu,
                    self.character.as_ref(),
                    Some(pool),
                    clip_idx,
                    frame_f,
                    self.cfg.dancer_yaw_deg,
                    self.cfg.dancer_opacity,
                );
                return;
            }
        }

        ren.render_frame(
            gpu,
            self.character.as_ref(),
            self.motion.as_ref(),
            self.cfg.selected_clip_idx,
            self.frame_f,
            self.cfg.dancer_yaw_deg,
            self.cfg.dancer_opacity,
        );
    }
}

impl ApplicationHandler<UserEvent> for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.gpu.is_some() {
            return;
        }

        let gpu = match GpuContext::new() {
            Ok(g) => g,
            Err(e) => {
                eprintln!("GPU 初始化失败: {e}");
                event_loop.exit();
                return;
            }
        };

        let init_w = (BASE_DANCER_W * self.cfg.dancer_scale).round() as u32;
        let init_h = (BASE_DANCER_H * self.cfg.dancer_scale).round() as u32;
        let dancer_attrs = WindowAttributes::default()
            .with_title("Xiaoru Desktop Dynamic Tools - 3D Dancer")
            .with_decorations(false)
            .with_resizable(false)
            .with_visible(self.cfg.dancer_visible)
            .with_inner_size(LogicalSize::new(init_w, init_h));

        let dancer_win = Arc::new(
            event_loop
                .create_window(dancer_attrs)
                .expect("创建桌面人偶窗口失败"),
        );

        let dancer_sz = dancer_win.inner_size();
        let (dx, dy) = self.cfg.dancer_pos.unwrap_or_else(|| {
            compute_dancer_default_pos(dancer_sz.width as i32, dancer_sz.height as i32)
        });
        dancer_win.set_outer_position(PhysicalPosition::new(dx, dy));

        let dancer_hwnd = Self::hwnd_of(&dancer_win).expect("获取人偶窗口 HWND 失败");
        apply_dancer_window_style(dancer_hwnd, self.cfg.click_through, self.cfg.always_on_top);

        let mut dancer_renderer =
            DancerRenderer::new(&gpu, dancer_hwnd, dancer_sz.width, dancer_sz.height)
                .expect("创建桌面人偶渲染器失败");

        if let Some(cpath) = self.cfg.selected_character.clone()
            && let Ok(ch) = CharacterHandle::load_file(&cpath)
        {
            dancer_renderer.upload_character(&gpu, &ch);
            self.character = Some(ch);
        }
        if let Some(mpath) = self.cfg.selected_motion.clone()
            && let Ok(pool) = MotionPoolHandle::load_file(&mpath)
        {
            if self.cfg.selected_clip_idx >= pool.clip_count {
                self.cfg.selected_clip_idx = 0;
            }
            self.motion = Some(pool);
        }

        // 创建 Bing 风格紧凑托盘控制面板窗口
        let panel_attrs = WindowAttributes::default()
            .with_title("Xiaoru Desktop Dynamic Tools")
            .with_decorations(false)
            .with_resizable(false)
            .with_visible(self.show_panel_on_start)
            .with_inner_size(LogicalSize::new(PANEL_W, PANEL_H));

        let panel_win = Arc::new(
            event_loop
                .create_window(panel_attrs)
                .expect("创建托盘控制面板窗口失败"),
        );
        if let Some(phwnd) = Self::hwnd_of(&panel_win) {
            style_tray_panel(phwnd);
        }
        let psz = panel_win.outer_size();
        let (px, py) = compute_tray_panel_pos(psz.width as i32, psz.height as i32);
        panel_win.set_outer_position(PhysicalPosition::new(px, py));

        let panel = TrayPanel::new(&gpu, panel_win).expect("初始化托盘控制面板失败");

        let tray = match TrayController::new(
            self.proxy.clone(),
            self.cfg.slideshow_enabled,
            self.cfg.music_muted,
            self.cfg.dancer_visible,
            self.cfg.dancer_paused,
            self.cfg.click_through,
            self.cfg.always_on_top,
        ) {
            Ok(t) => Some(t),
            Err(e) => {
                eprintln!("系统托盘初始化警告（已降级运行，自动展示控制面板）: {e}");
                self.panel_visible = true;
                panel.window.set_visible(true);
                None
            }
        };

        self.gpu = Some(gpu);
        self.dancer_window = Some(dancer_win);
        self.dancer_renderer = Some(dancer_renderer);
        self.panel = Some(panel);
        self.tray = tray;

        // 自动启动初始 `.dsq` 整曲音乐舞蹈或用户自定义伴奏
        if let Some(custom_mp3) = self.cfg.custom_music_path.clone()
            && custom_mp3.exists()
        {
            self.load_custom_music_path(custom_mp3);
        } else if let Some(seq_path) = self.cfg.selected_sequence.clone()
            && seq_path.exists()
        {
            self.load_sequence_path(seq_path, true);
        }

        // 立即提交首帧画面，确保启动后透明桌面人偶第一时间可见
        self.render_dancer_now();
    }

    fn user_event(&mut self, event_loop: &ActiveEventLoop, event: UserEvent) {
        match event {
            UserEvent::TogglePanel => self.toggle_panel(),
            UserEvent::ImportWallpaperFiles => self.pick_and_import_wallpaper_files(),
            UserEvent::ImportWallpaperFolder => self.pick_and_import_wallpaper_folder(),
            UserEvent::WallpaperNext => self.step_wallpaper_next(),
            UserEvent::WallpaperPrev => self.step_wallpaper_prev(),
            UserEvent::ToggleSlideshow => {
                self.cfg.slideshow_enabled = !self.cfg.slideshow_enabled;
                self.cfg.save();
                self.reset_slideshow_timer();
            }
            UserEvent::WallpaperLibraryScanned(entries) => {
                self.scanning_wallpapers = false;
                let total = entries.len();
                let had_current = self.cfg.current_wallpaper.is_some();
                self.playlist.set_entries(
                    entries,
                    self.cfg.current_wallpaper.as_deref(),
                    self.cfg.slideshow_shuffle,
                );
                if total > 0
                    && !had_current
                    && let Some(first) = self.playlist.step_next(self.cfg.slideshow_shuffle)
                {
                    self.apply_wallpaper(first);
                }
                self.reset_slideshow_timer();
                self.set_toast(format!("壁纸图库扫描完成：共 {total} 张图片"));
            }
            UserEvent::ImportCharacter => self.pick_and_import_character(),
            UserEvent::ImportMotion => self.pick_and_import_motion(),
            UserEvent::ImportSequence => self.pick_and_import_sequence(),
            UserEvent::ImportCustomMusic => self.pick_and_import_custom_music(),
            UserEvent::SequenceNext => self.step_sequence(false),
            UserEvent::ToggleMute => {
                self.cfg.music_muted = !self.cfg.music_muted;
                self.cfg.save();
                self.sync_audio_state();
            }
            UserEvent::ImportAssetFolder => self.pick_and_import_asset_folder(),
            UserEvent::ToggleVisible => {
                self.cfg.dancer_visible = !self.cfg.dancer_visible;
                self.cfg.save();
                self.sync_dancer_window_style();
            }
            UserEvent::TogglePause => {
                self.cfg.dancer_paused = !self.cfg.dancer_paused;
                self.cfg.save();
                self.sync_dancer_window_style();
            }
            UserEvent::ToggleClickThrough => {
                self.cfg.click_through = !self.cfg.click_through;
                self.cfg.save();
                self.sync_dancer_window_style();
            }
            UserEvent::ToggleTopMost => {
                self.cfg.always_on_top = !self.cfg.always_on_top;
                self.cfg.save();
                self.sync_dancer_window_style();
            }
            UserEvent::DialogPickedWallpaperFiles(paths) => {
                self.finish_file_dialog();
                if let Some(first) = paths.first().cloned() {
                    let count = paths.len();
                    self.cfg.add_wallpaper_files(paths);
                    if count > 1 && !self.cfg.slideshow_enabled {
                        self.cfg.slideshow_enabled = true;
                        self.cfg.save();
                    }
                    self.apply_wallpaper(first);
                    self.trigger_wallpaper_scan();
                }
            }
            UserEvent::DialogPickedWallpaperFolder(folder) => {
                self.finish_file_dialog();
                self.cfg.add_wallpaper_folder(folder);
                if !self.cfg.slideshow_enabled {
                    self.cfg.slideshow_enabled = true;
                    self.cfg.save();
                }
                self.set_toast("正在后台扫描壁纸文件夹...".to_string());
                self.trigger_wallpaper_scan();
            }
            UserEvent::DialogPickedCharacter(path) => {
                self.finish_file_dialog();
                self.load_character_path(path);
            }
            UserEvent::DialogPickedMotion(path) => {
                self.finish_file_dialog();
                self.load_motion_path(path);
            }
            UserEvent::DialogPickedSequence(path) => {
                self.finish_file_dialog();
                self.load_sequence_path(path, true);
            }
            UserEvent::DialogPickedCustomMusic(path) => {
                self.finish_file_dialog();
                self.load_custom_music_path(path);
            }
            UserEvent::DialogPickedAssetFolder(folder) => {
                self.finish_file_dialog();
                self.reload_asset_catalog(Some(folder));
            }
            UserEvent::DialogCancelled => {
                self.finish_file_dialog();
            }
            UserEvent::Quit => {
                self.audio.stop();
                self.cfg.save();
                event_loop.exit();
            }
        }
    }

    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        window_id: WindowId,
        event: WindowEvent,
    ) {
        let is_dancer = self
            .dancer_window
            .as_ref()
            .is_some_and(|w| w.id() == window_id);
        let is_panel = self
            .panel
            .as_ref()
            .is_some_and(|p| p.window.id() == window_id);

        if is_dancer {
            match event {
                WindowEvent::CloseRequested => {
                    self.cfg.dancer_visible = false;
                    self.cfg.save();
                    self.sync_dancer_window_style();
                }
                WindowEvent::Resized(PhysicalSize { width, height }) => {
                    if let (Some(gpu), Some(ren)) = (&self.gpu, &mut self.dancer_renderer) {
                        ren.resize(gpu, width, height);
                    }
                }
                WindowEvent::Moved(pos) => {
                    self.cfg.dancer_pos = Some((pos.x, pos.y));
                    self.cfg.save();
                }
                WindowEvent::MouseInput {
                    state: ElementState::Pressed,
                    button: MouseButton::Left,
                    ..
                } => {
                    if !self.cfg.click_through
                        && let Some(w) = &self.dancer_window
                    {
                        let _ = w.drag_window();
                    }
                }
                WindowEvent::MouseInput {
                    state: ElementState::Released,
                    button: MouseButton::Right,
                    ..
                } => {
                    self.toggle_panel();
                }
                WindowEvent::MouseWheel { delta, .. } => {
                    let dy = match delta {
                        MouseScrollDelta::LineDelta(_, y) => y,
                        MouseScrollDelta::PixelDelta(p) => (p.y as f32) / 40.0,
                    };
                    self.cfg.dancer_scale = (self.cfg.dancer_scale + dy * 0.08).clamp(0.5, 2.0);
                    self.cfg.save();
                    self.apply_dancer_scale();
                }
                WindowEvent::RedrawRequested => {
                    self.render_dancer_now();
                }
                _ => {}
            }
            return;
        }

        if is_panel {
            if let Some(panel) = &mut self.panel {
                let _ = panel.on_window_event(&event);
            }
            match event {
                WindowEvent::CloseRequested => self.hide_panel(),
                WindowEvent::KeyboardInput { event: kev, .. }
                    if kev.state == ElementState::Pressed
                        && kev.physical_key == PhysicalKey::Code(KeyCode::Escape) =>
                {
                    self.hide_panel();
                }
                WindowEvent::Resized(PhysicalSize { width, height }) => {
                    if let (Some(gpu), Some(panel)) = (&self.gpu, &mut self.panel) {
                        panel.resize(gpu, width, height);
                    }
                }
                WindowEvent::RedrawRequested => {
                    if !self.panel_visible {
                        return;
                    }
                    let now = Instant::now();
                    let next_slide_secs = self
                        .next_slide_at
                        .map(|t| t.saturating_duration_since(now).as_secs());
                    let tel = PanelTelemetry {
                        clip_count: self.motion.as_ref().map_or(0, |m| m.clip_count),
                        mem_mb: self.cached_mem_mb,
                        effective_fps: self.effective_fps,
                        auto_paused: self.fullscreen_auto_paused,
                        playlist_pos: self.playlist.position_1based(),
                        playlist_total: self.playlist.len(),
                        scanning_wallpapers: self.scanning_wallpapers,
                        next_slide_secs,
                        active_track_name: self.audio.current_track_name(),
                        audio_pos_secs: self.audio.position_secs(),
                        audio_dur_secs: self.audio.duration_secs(),
                        in_sequence_mode: self.sequence.is_some(),
                    };

                    let actions = if let (Some(gpu), Some(panel)) = (&self.gpu, &mut self.panel) {
                        panel.render(gpu, &mut self.cfg, &self.catalog, &tel)
                    } else {
                        return;
                    };

                    if actions.close_panel {
                        self.hide_panel();
                    }
                    if actions.import_wallpaper_files {
                        self.pick_and_import_wallpaper_files();
                    }
                    if actions.import_wallpaper_folder {
                        self.pick_and_import_wallpaper_folder();
                    }
                    if actions.clear_wallpaper_sources {
                        self.cfg.wallpaper_folders.clear();
                        self.cfg.wallpaper_files.clear();
                        self.cfg.slideshow_enabled = false;
                        self.cfg.save();
                        self.trigger_wallpaper_scan();
                        self.reset_slideshow_timer();
                        self.set_toast("已清空壁纸轮播图库".to_string());
                    }
                    if let Some(idx) = actions.remove_wallpaper_folder
                        && idx < self.cfg.wallpaper_folders.len()
                    {
                        self.cfg.wallpaper_folders.remove(idx);
                        self.cfg.save();
                        self.trigger_wallpaper_scan();
                    }
                    if actions.refresh_wallpaper_library {
                        self.set_toast("正在重新扫描壁纸图库...".to_string());
                        self.trigger_wallpaper_scan();
                    }
                    if actions.wp_prev {
                        self.step_wallpaper_prev();
                    }
                    if actions.wp_next {
                        self.step_wallpaper_next();
                    }
                    if actions.wp_random {
                        self.step_wallpaper_random();
                    }
                    if let Some(wp) = actions.apply_wallpaper_path {
                        self.apply_wallpaper(wp);
                    }
                    if actions.wallpaper_fit_changed
                        && let Some(wp) = self.cfg.current_wallpaper.clone()
                    {
                        self.apply_wallpaper(wp);
                    }
                    if actions.slideshow_changed {
                        self.reset_slideshow_timer();
                    }
                    if actions.import_sequence {
                        self.pick_and_import_sequence();
                    }
                    if let Some(sp) = actions.select_sequence {
                        self.load_sequence_path(sp, true);
                    }
                    if actions.seq_prev {
                        self.step_sequence(true);
                    }
                    if actions.seq_next {
                        self.step_sequence(false);
                    }
                    if actions.import_custom_music {
                        self.pick_and_import_custom_music();
                    }
                    if actions.stop_music {
                        self.audio.stop();
                        self.cfg.custom_music_path = None;
                        self.cfg.save();
                        self.set_toast("已停止音乐播放".to_string());
                    }
                    if actions.audio_changed {
                        self.sync_audio_state();
                    }
                    if actions.import_character {
                        self.pick_and_import_character();
                    }
                    if let Some(cp) = actions.select_character {
                        self.load_character_path(cp);
                    }
                    if actions.import_motion {
                        self.pick_and_import_motion();
                    }
                    if let Some(mp) = actions.select_motion {
                        self.load_motion_path(mp);
                    }
                    if actions.import_asset_folder {
                        self.pick_and_import_asset_folder();
                    }
                    if let Some(idx) = actions.remove_asset_folder
                        && idx < self.cfg.asset_folders.len()
                    {
                        self.cfg.asset_folders.remove(idx);
                        self.cfg.save();
                        self.reload_asset_catalog(None);
                    }
                    if actions.refresh_asset_catalog {
                        self.reload_asset_catalog(None);
                    }
                    if actions.clip_changed {
                        self.frame_f = 0.0;
                    }
                    if actions.style_changed {
                        self.sync_dancer_window_style();
                    }
                    if actions.scale_changed {
                        self.apply_dancer_scale();
                    }
                    if actions.center_dancer {
                        self.center_dancer();
                    }
                    if actions.config_dirty {
                        self.cfg.save();
                    }
                    if actions.quit_app {
                        self.audio.stop();
                        self.cfg.save();
                        event_loop.exit();
                    }
                }
                _ => {
                    if self.panel_visible
                        && let Some(p) = &self.panel
                    {
                        p.window.request_redraw();
                    }
                }
            }
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        let now = Instant::now();

        // 1 Hz low-overhead housekeeping: memory, fullscreen auto-pause, slideshow & song-end check
        if now.duration_since(self.last_telemetry_at) >= Duration::from_secs(1) {
            self.last_telemetry_at = now;
            self.cached_mem_mb = current_process_memory_mb();
            let prev_fs = self.fullscreen_auto_paused;
            self.fullscreen_auto_paused =
                self.cfg.auto_pause_fullscreen && is_fullscreen_app_active();
            if prev_fs != self.fullscreen_auto_paused {
                self.sync_audio_state();
            }

            if self.cfg.slideshow_enabled && !self.playlist.is_empty() {
                if let Some(due) = self.next_slide_at {
                    if now >= due {
                        if let Some(next_wp) = self.playlist.step_next(self.cfg.slideshow_shuffle) {
                            self.apply_wallpaper(next_wp);
                        }
                        self.reset_slideshow_timer();
                    }
                } else {
                    self.reset_slideshow_timer();
                }
            }

            // Handle song completion (loop or auto-next .dsq)
            if self.audio.is_finished() && !self.cfg.dancer_paused && !self.fullscreen_auto_paused {
                if self.sequence.is_some()
                    && self.cfg.music_auto_next
                    && self.catalog.sequences.len() > 1
                {
                    self.step_sequence(false);
                } else {
                    let _ = self.audio.restart_current();
                    self.seq_clock_secs = 0.0;
                }
            }
        }

        let dancer_active =
            self.cfg.dancer_visible && !self.cfg.dancer_paused && !self.fullscreen_auto_paused;

        if !dancer_active && !self.panel_visible {
            self.effective_fps = 0.0;
            event_loop.set_control_flow(ControlFlow::WaitUntil(now + Duration::from_secs(1)));
            return;
        }

        let target_fps = self.cfg.target_fps.clamp(15, 60);
        let frame_interval = Duration::from_secs_f64(1.0 / target_fps as f64);

        if now >= self.next_frame_at {
            let dt = now.duration_since(self.last_tick).as_secs_f32().min(0.1);
            self.last_tick = now;

            if dancer_active {
                if let Some(seq) = &self.sequence {
                    if !self.audio.has_track() {
                        self.seq_clock_secs += dt;
                        if self.seq_clock_secs >= seq.fallback_duration_secs {
                            self.seq_clock_secs = 0.0;
                        }
                    }
                } else {
                    self.frame_f += dt * 30.0 * self.cfg.speed_multiplier;
                    if let Some(pool) = &self.motion {
                        let fc = pool.clip_frames(self.cfg.selected_clip_idx).max(1) as f32;
                        if self.frame_f >= fc {
                            self.frame_f %= fc;
                        }
                    }
                }

                self.effective_fps = if dt > 1e-4 {
                    (1.0 / dt).min(target_fps as f32)
                } else {
                    target_fps as f32
                };
                if let Some(w) = &self.dancer_window {
                    w.request_redraw();
                }
            } else {
                self.effective_fps = 0.0;
                if self.cfg.dancer_visible
                    && let Some(w) = &self.dancer_window
                {
                    w.request_redraw();
                }
            }

            if self.panel_visible
                && let Some(p) = &self.panel
            {
                p.window.request_redraw();
            }

            self.next_frame_at = now + frame_interval;
        }

        event_loop.set_control_flow(ControlFlow::WaitUntil(self.next_frame_at));
    }
}

fn main() {
    let show_panel = std::env::args().any(|a| a == "--show-panel");

    let event_loop = EventLoop::<UserEvent>::with_user_event()
        .build()
        .expect("创建 Windows 事件循环失败");
    let proxy = event_loop.create_proxy();

    let mut app = App::new(proxy, show_panel);
    event_loop.run_app(&mut app).expect("事件循环运行异常");
}
