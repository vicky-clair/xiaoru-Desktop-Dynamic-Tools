//! Xiaoru Desktop Dynamic Tools 主程序入口与事件循环调度中心。
//! 协调以下子系统在单实例保护下低占用协作：
//! - 桌面透明 3D 人偶与 `.cfg` 多人同屏编队渲染（DX12 离屏 + Win32 Layered Alpha）；
//! - WASAPI 连续音频播放（`.dsq` 整曲与本地音乐目录均支持无缝连播）；
//! - 基于微软官方 `IDesktopWallpaper` COM 接口的多显示器壁纸轮播；
//! - 精简三标签页托盘控制面板（中/英/日三语、深浅双主题）。

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod audio;
mod choreo;
mod dcomp;
mod ffi;
mod formation;
mod i18n;
mod panel;
mod renderer;
mod state;
mod tray;
mod video_wallpaper;
mod wallpaper;

use crate::audio::AudioPlayer;
use crate::choreo::LoadedSequence;
use crate::dcomp::{
    DisplayMonitor, SingleInstanceGuard, apply_dancer_window_style, compute_dancer_pos_on_monitor,
    compute_tray_panel_pos, current_process_memory_mb, enumerate_monitors,
    is_fullscreen_app_active, set_panel_dark_mode, set_panel_topmost, style_tray_panel,
    trim_working_set,
};
use crate::ffi::MotionPoolHandle;
use crate::formation::CharacterGroup;
use crate::i18n::{UiTheme, tr};
use crate::panel::{PanelTelemetry, PreloadedFonts, TrayPanel, preload_cjk_fonts_async};
use crate::renderer::{DancerRenderer, GpuContext};
use crate::state::{AppConfig, AssetCatalog, is_likely_prop_dcz, scan_sibling_audio_files};
use crate::tray::{TrayController, UserEvent};
use crate::video_wallpaper::VideoWallpaperManager;
use crate::wallpaper::{
    MonitorWallpaperMode, WallpaperPlaylist, apply_os_wallpapers, apply_static_wallpapers_to_rects,
    desktop_monitor_count, is_video_wallpaper, scan_wallpaper_sources,
};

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

/// 3D 桌面人偶 1.0x 基础逻辑尺寸（多人 `.cfg` 编队按 `width_ratio` 自动扩宽）
const BASE_DANCER_W: f32 = 300.0;
const BASE_DANCER_H: f32 = 420.0;
/// 精简三标签页托盘面板逻辑尺寸（无壁纸预览图，更紧凑轻盈）
const PANEL_W: f64 = 376.0;
const PANEL_H: f64 = 480.0;

struct App {
    proxy: EventLoopProxy<UserEvent>,
    cfg: AppConfig,
    catalog: AssetCatalog,
    monitors: Vec<DisplayMonitor>,
    gpu: Option<GpuContext>,
    tray: Option<TrayController>,

    dancer_window: Option<Arc<Window>>,
    dancer_renderer: Option<DancerRenderer>,
    character: Option<CharacterGroup>,
    motion: Option<MotionPoolHandle>,
    sequence: Option<LoadedSequence>,
    audio: AudioPlayer,
    audio_stopped_by_user: bool,
    custom_music_playlist: Vec<PathBuf>,
    seq_clock_secs: f32,

    panel: Option<TrayPanel>,
    panel_visible: bool,
    font_preload: Option<std::thread::JoinHandle<PreloadedFonts>>,

    playlist: WallpaperPlaylist,
    current_monitor_wallpapers: Vec<PathBuf>,
    video_wallpaper: VideoWallpaperManager,
    scanning_wallpapers: bool,
    wallpaper_scan_gen: u64,
    next_slide_at: Option<Instant>,
    config_dirty_since: Option<Instant>,
    last_idle_panel_redraw_at: Instant,

    frame_f: f32,
    last_tick: Instant,
    next_frame_at: Instant,
    last_telemetry_at: Instant,
    cached_mem_mb: f32,
    effective_fps: f32,
    fullscreen_auto_paused: bool,
    show_panel_on_start: bool,
    dialog_open: bool,
}

impl App {
    fn new(proxy: EventLoopProxy<UserEvent>, force_show_panel: bool) -> Self {
        // 立刻在后台线程并行预读中日文字体，与资产目录扫描及 GPU 初始化重叠执行
        let font_preload = Some(preload_cjk_fonts_async());
        let (mut cfg, is_first_run) = AppConfig::load();
        let catalog = AssetCatalog::scan(&cfg.asset_folders);
        let monitors = enumerate_monitors();

        let mut healed = false;
        if cfg.dancer_monitor_idx >= monitors.len().max(1) {
            cfg.dancer_monitor_idx = 0;
            healed = true;
        }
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
        if cfg
            .selected_sequence
            .as_ref()
            .is_none_or(|p| !p.exists() || std::fs::metadata(p).is_ok_and(|m| m.len() < 400))
            && let Some(def_seq) = catalog.pick_default_sequence()
        {
            cfg.selected_sequence = Some(def_seq);
            healed = true;
        }
        if (is_first_run || healed)
            && let Err(e) = cfg.save()
        {
            eprintln!("初始配置保存警告: {e}");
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
            monitors,
            gpu: None,
            tray: None,
            dancer_window: None,
            dancer_renderer: None,
            character: None,
            motion: None,
            sequence: None,
            audio,
            audio_stopped_by_user: false,
            custom_music_playlist: Vec::new(),
            seq_clock_secs: 0.0,
            panel: None,
            panel_visible: show_panel,
            font_preload,
            playlist: WallpaperPlaylist::new(),
            current_monitor_wallpapers: Vec::new(),
            video_wallpaper: VideoWallpaperManager::new(),
            scanning_wallpapers: false,
            wallpaper_scan_gen: 0,
            next_slide_at,
            config_dirty_since: None,
            last_idle_panel_redraw_at: now,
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
        self.wallpaper_scan_gen = self.wallpaper_scan_gen.wrapping_add(1);
        let scan_id = self.wallpaper_scan_gen;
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
            let _ = proxy.send_event(UserEvent::WallpaperLibraryScanned(scan_id, entries));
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

    /// 加载单人模型（`.dcz`/`.dco`）或多人/多层组合（`.cfg`），并自适应调整窗口宽度。
    fn load_character_path(&mut self, path: PathBuf) {
        let lang = self.cfg.ui_lang;
        match CharacterGroup::load(&path) {
            Ok(group) => {
                if let (Some(gpu), Some(ren)) = (&self.gpu, &mut self.dancer_renderer) {
                    ren.upload_group(gpu, &group);
                }
                self.catalog.register_single_character(&path);
                let name = path
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or("Model")
                    .to_string();
                let actors = group.actors.len();
                let verts = group.total_vertices();
                let skipped = group.skipped_props;
                self.character = Some(group);
                self.cfg.selected_character = Some(path);
                if !self.cfg.dancer_visible {
                    self.cfg.dancer_visible = true;
                    self.sync_dancer_window_style();
                }
                self.apply_dancer_scale();
                self.save_config();
                self.render_dancer_now();

                let note = if actors > 1 {
                    i18n::fmt_loaded_group(lang, &name, actors)
                } else if skipped > 0 {
                    i18n::fmt_loaded_group_filtered(lang, &name, skipped)
                } else if verts < 100 {
                    i18n::fmt_loaded_prop(lang, &name, verts)
                } else {
                    i18n::fmt_loaded_char(lang, &name)
                };
                self.set_toast(note);
            }
            Err(e) => self.set_error_toast(e),
        }
    }

    fn load_motion_path(&mut self, path: PathBuf) {
        let lang = self.cfg.ui_lang;
        match MotionPoolHandle::load_file(&path) {
            Ok(pool) => {
                self.catalog.register_single_motion(&path);
                let name = path
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("Motion")
                    .to_string();
                let clips = pool.clip_count;
                self.sequence = None;
                self.motion = Some(pool);
                self.cfg.selected_motion = Some(path);
                self.cfg.selected_clip_idx = 0;
                self.cfg.dancer_paused = false;
                self.frame_f = 0.0;
                self.save_config();
                self.sync_audio_state();
                self.render_dancer_now();
                self.set_toast(i18n::fmt_loaded_motion(lang, &name, clips));
            }
            Err(e) => self.set_error_toast(e),
        }
    }

    fn load_sequence_path(&mut self, path: PathBuf, auto_play_audio: bool) {
        let lang = self.cfg.ui_lang;
        let t = tr(lang);
        match LoadedSequence::load(&path, &self.catalog) {
            Ok(loaded) => {
                self.catalog.register_single_sequence(&path);
                let seq_name = path
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("Song")
                    .to_string();
                let sound_msg = if auto_play_audio {
                    if let Some(sp) = &loaded.matched_sound {
                        match self.audio.play_file(sp) {
                            Ok(_) => format!("({})", loaded.seq.sound_file),
                            Err(e) => i18n::fmt_audio_err_tag(lang, &e),
                        }
                    } else {
                        self.audio.stop();
                        t.toast_no_audio_tag.to_string()
                    }
                } else {
                    String::new()
                };

                self.sequence = Some(loaded);
                self.seq_clock_secs = 0.0;
                self.cfg.selected_sequence = Some(path);
                self.cfg.custom_music_path = None;
                self.custom_music_playlist.clear();
                self.cfg.dancer_paused = false;
                if !self.cfg.dancer_visible {
                    self.cfg.dancer_visible = true;
                    self.sync_dancer_window_style();
                }
                self.save_config();
                self.sync_audio_state();
                self.render_dancer_now();
                self.set_toast(i18n::fmt_now_playing(lang, &seq_name, &sound_msg));
            }
            Err(e) => self.set_error_toast(e),
        }
    }

    /// 播放本地音乐并自动扫描同目录全部音频作为连续播放队列。
    /// 仅当 `user_initiated == true`（用户主动导入）时解除静音；后台自动连播严格保持用户静音设置。
    fn load_custom_music_path(&mut self, path: PathBuf, user_initiated: bool) {
        let lang = self.cfg.ui_lang;
        match self.audio.play_file(&path) {
            Ok(_) => {
                self.custom_music_playlist = scan_sibling_audio_files(&path);
                let total = self.custom_music_playlist.len();
                let name = path
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or("Audio")
                    .to_string();
                self.cfg.custom_music_path = Some(path);
                self.cfg.dancer_paused = false;
                if user_initiated {
                    self.audio_stopped_by_user = false;
                    self.cfg.music_muted = false;
                }
                self.save_config();
                self.sync_audio_state();
                self.set_toast(i18n::fmt_local_music(lang, &name, total));
            }
            Err(e) => self.set_error_toast(e),
        }
    }

    /// 切换上一首 / 下一首（本地音乐模式切同目录下一首，`.dsq` 模式自动跳过无声片段）。
    fn step_music_or_sequence(&mut self, step_back: bool, user_initiated: bool) {
        if user_initiated {
            self.audio_stopped_by_user = false;
        }
        if let Some(cur_custom) = self.cfg.custom_music_path.clone()
            && !self.custom_music_playlist.is_empty()
        {
            let n = self.custom_music_playlist.len();
            let cur_l = cur_custom.to_string_lossy().to_ascii_lowercase();
            let idx = self
                .custom_music_playlist
                .iter()
                .position(|p| p.to_string_lossy().to_ascii_lowercase() == cur_l)
                .unwrap_or(0);
            let next_idx = if step_back {
                (idx + n - 1) % n
            } else {
                (idx + 1) % n
            };
            let next_path = self.custom_music_playlist[next_idx].clone();
            self.load_custom_music_path(next_path, false);
            return;
        }

        // `.dsq` 舞曲模式：自动连播时要求具备有效配乐，彻底避免撞到无声片段后断播；
        // 若用户曾点击「停止」，自动切下一曲编舞时继续保持无声，绝不擅自恢复发声
        let auto_play_audio = !self.audio_stopped_by_user;
        if let Some(next_p) = self.catalog.next_sequence(
            self.cfg.selected_sequence.as_deref(),
            step_back,
            self.cfg.music_auto_next && auto_play_audio,
        ) {
            self.load_sequence_path(next_p, auto_play_audio);
        } else {
            self.set_toast(tr(self.cfg.ui_lang).toast_no_dsq.to_string());
        }
    }

    fn apply_wallpapers_batch(&mut self, paths: Vec<PathBuf>) {
        if paths.is_empty() {
            return;
        }
        let cache = AppConfig::data_dir().join("wallpapers");
        let mode = self.cfg.wallpaper_monitor_mode;
        let lang = self.cfg.ui_lang;
        let has_video = paths.iter().any(|p| is_video_wallpaper(p));

        if !has_video {
            // 纯静态壁纸：先关闭动态视频层，100% 走原有官方 IDesktopWallpaper 流程，零影响
            self.video_wallpaper.stop_all();
            match apply_os_wallpapers(&paths, self.cfg.wallpaper_fit, mode, &cache) {
                Ok(applied) => {
                    self.current_monitor_wallpapers = paths.clone();
                    if let Err(e) = self.cfg.push_wallpaper_history(applied.clone()) {
                        self.set_error_toast(i18n::fmt_save_failed(lang, &e));
                        return;
                    }
                    let msg = if mode == MonitorWallpaperMode::PerMonitor && paths.len() > 1 {
                        i18n::fmt_wp_multi_applied(lang, paths.len())
                    } else {
                        let name = applied
                            .file_name()
                            .and_then(|s| s.to_str())
                            .unwrap_or("Wallpaper");
                        i18n::fmt_wp_applied(lang, name)
                    };
                    self.set_toast(msg);
                }
                Err(e) => self.set_error_toast(e),
            }
            return;
        }

        // 含动态视频壁纸（.mp4 等）：按多屏策略分发；若混合静态图则按精确屏幕矩形应用静态层，再挂载硬件解码视频层
        self.monitors = enumerate_monitors();
        let all_assigns = VideoWallpaperManager::build_assignments(&paths, mode, &self.monitors);
        let static_assigns: Vec<((i32, i32, i32, i32), PathBuf)> = all_assigns
            .iter()
            .filter(|(_, p)| !is_video_wallpaper(p))
            .cloned()
            .collect();
        if !static_assigns.is_empty()
            && let Err(e) =
                apply_static_wallpapers_to_rects(&static_assigns, self.cfg.wallpaper_fit, &cache)
        {
            self.set_error_toast(e);
        }

        let video_assigns: Vec<((i32, i32, i32, i32), PathBuf)> = all_assigns
            .into_iter()
            .filter(|(_, p)| is_video_wallpaper(p))
            .collect();

        match self.video_wallpaper.apply_slots(
            &video_assigns,
            mode,
            self.cfg.wallpaper_fit,
            self.fullscreen_auto_paused,
        ) {
            Ok(()) => {
                self.current_monitor_wallpapers = paths.clone();
                let first = paths[0].clone();
                if let Err(e) = self.cfg.push_wallpaper_history(first.clone()) {
                    self.set_error_toast(i18n::fmt_save_failed(lang, &e));
                    return;
                }
                let msg = if mode == MonitorWallpaperMode::PerMonitor && video_assigns.len() > 1 {
                    i18n::fmt_wp_multi_applied(lang, video_assigns.len())
                } else {
                    let name = first
                        .file_name()
                        .and_then(|s| s.to_str())
                        .unwrap_or("Video Wallpaper");
                    i18n::fmt_wp_applied(lang, name)
                };
                self.set_toast(msg);
            }
            Err(e) => self.set_error_toast(e),
        }
    }

    fn desired_wallpaper_batch_len(&self) -> usize {
        if self.cfg.wallpaper_monitor_mode == MonitorWallpaperMode::PerMonitor {
            desktop_monitor_count()
        } else {
            1
        }
    }

    fn step_wallpaper_next(&mut self) {
        let need = self.desired_wallpaper_batch_len();
        let batch = self
            .playlist
            .take_next_batch(need, self.cfg.slideshow_shuffle);
        if !batch.is_empty() {
            self.apply_wallpapers_batch(batch);
            self.reset_slideshow_timer();
        } else {
            self.set_toast(tr(self.cfg.ui_lang).toast_wp_empty.to_string());
        }
    }

    fn step_wallpaper_prev(&mut self) {
        let need = self.desired_wallpaper_batch_len();
        let batch = self
            .playlist
            .take_prev_batch(need, self.cfg.slideshow_shuffle);
        if !batch.is_empty() {
            self.apply_wallpapers_batch(batch);
            self.reset_slideshow_timer();
        } else {
            self.set_toast(tr(self.cfg.ui_lang).toast_wp_empty.to_string());
        }
    }

    fn step_wallpaper_random(&mut self) {
        let need = self.desired_wallpaper_batch_len();
        let batch = self
            .playlist
            .take_random_batch(need, self.cfg.slideshow_shuffle);
        if !batch.is_empty() {
            self.apply_wallpapers_batch(batch);
            self.reset_slideshow_timer();
        }
    }

    fn mark_config_dirty(&mut self) {
        self.config_dirty_since.get_or_insert_with(Instant::now);
    }

    fn flush_dirty_config_if_due(&mut self, force: bool) {
        let Some(since) = self.config_dirty_since else {
            return;
        };
        if force || since.elapsed() >= Duration::from_millis(400) {
            self.config_dirty_since = None;
            self.save_config();
        }
    }

    fn save_config(&mut self) {
        self.config_dirty_since = None;
        if let Err(e) = self.cfg.save() {
            let msg = i18n::fmt_save_failed(self.cfg.ui_lang, &e);
            self.set_error_toast(msg);
        }
    }

    fn set_toast(&mut self, msg: String) {
        if let Some(p) = &mut self.panel {
            p.status_toast = Some((msg, false));
            if self.panel_visible {
                p.window.request_redraw();
            }
        }
    }

    fn set_error_toast(&mut self, msg: String) {
        crate::state::append_diag_log(&msg);
        if let Some(p) = &mut self.panel {
            p.status_toast = Some((msg, true));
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
        let width_ratio = self.character.as_ref().map_or(1.0, |g| g.width_ratio);
        if let Some(win) = &self.dancer_window {
            let w = (BASE_DANCER_W * width_ratio * self.cfg.dancer_scale).round() as u32;
            let h = (BASE_DANCER_H * self.cfg.dancer_scale).round() as u32;
            let _ = win.request_inner_size(LogicalSize::new(w, h));
        }
    }

    fn move_dancer_to_monitor(&mut self, centered: bool) {
        self.monitors = enumerate_monitors();
        self.cfg.dancer_visible = true;
        if let Some(win) = &self.dancer_window {
            let sz = win.outer_size();
            let (cx, cy) = compute_dancer_pos_on_monitor(
                self.cfg.dancer_monitor_idx,
                sz.width as i32,
                sz.height as i32,
                centered,
            );
            win.set_outer_position(PhysicalPosition::new(cx, cy));
            self.cfg.dancer_pos = Some((cx, cy));
            win.request_redraw();
            self.save_config();
        }
        self.sync_dancer_window_style();
    }

    fn toggle_panel(&mut self) {
        self.panel_visible = !self.panel_visible;
        if let Some(p) = &self.panel {
            if self.panel_visible {
                self.monitors = enumerate_monitors();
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

    fn pick_and_import_wallpaper_files(&mut self) {
        let t = tr(self.cfg.ui_lang);
        let title = t.dlg_wp_files_title;
        let filter = t.dlg_wp_files_filter;
        self.spawn_file_dialog(move |proxy| {
            let ev = match rfd::FileDialog::new()
                .set_title(title)
                .add_filter(
                    filter,
                    &[
                        "jpg", "jpeg", "png", "bmp", "webp", "gif", "tif", "tiff", "heic", "heif",
                        "avif", "mp4", "m4v", "mov", "wmv", "mkv", "webm",
                    ],
                )
                .pick_files()
            {
                Some(paths) if !paths.is_empty() => UserEvent::DialogPickedWallpaperFiles(paths),
                _ => UserEvent::DialogCancelled,
            };
            let _ = proxy.send_event(ev);
        });
    }

    fn pick_and_import_wallpaper_folder(&mut self) {
        let title = tr(self.cfg.ui_lang).dlg_wp_folder_title;
        self.spawn_file_dialog(move |proxy| {
            let ev = match rfd::FileDialog::new().set_title(title).pick_folder() {
                Some(folder) => UserEvent::DialogPickedWallpaperFolder(folder),
                None => UserEvent::DialogCancelled,
            };
            let _ = proxy.send_event(ev);
        });
    }

    fn pick_and_import_character(&mut self) {
        let t = tr(self.cfg.ui_lang);
        let title = t.dlg_char_title;
        let filter = t.dlg_char_filter;
        let start_dir = self
            .catalog
            .preferred_root(&self.cfg.asset_folders)
            .map(|r| {
                let sub = r.join("Characters");
                if sub.is_dir() { sub } else { r }
            });
        self.spawn_file_dialog(move |proxy| {
            let mut dlg = rfd::FileDialog::new()
                .set_title(title)
                .add_filter(filter, &["dcz", "dco", "cfg"]);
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

    fn pick_and_import_motion(&mut self) {
        let t = tr(self.cfg.ui_lang);
        let title = t.dlg_mot_title;
        let filter = t.dlg_mot_filter;
        let start_dir = self
            .catalog
            .preferred_root(&self.cfg.asset_folders)
            .map(|r| {
                let sub = r.join("Motions");
                if sub.is_dir() { sub } else { r }
            });
        self.spawn_file_dialog(move |proxy| {
            let mut dlg = rfd::FileDialog::new()
                .set_title(title)
                .add_filter(filter, &["dmp"]);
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

    fn pick_and_import_sequence(&mut self) {
        let t = tr(self.cfg.ui_lang);
        let title = t.dlg_seq_title;
        let filter = t.dlg_seq_filter;
        let start_dir = self
            .catalog
            .preferred_root(&self.cfg.asset_folders)
            .map(|r| {
                let sub = r.join("Sequences");
                if sub.is_dir() { sub } else { r }
            });
        self.spawn_file_dialog(move |proxy| {
            let mut dlg = rfd::FileDialog::new()
                .set_title(title)
                .add_filter(filter, &["dsq"]);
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

    fn pick_and_import_custom_music(&mut self) {
        let t = tr(self.cfg.ui_lang);
        let title = t.dlg_music_title;
        let filter = t.dlg_music_filter;
        let start_dir = self
            .catalog
            .preferred_root(&self.cfg.asset_folders)
            .map(|r| {
                let sub = r.join("Sounds");
                if sub.is_dir() { sub } else { r }
            });
        self.spawn_file_dialog(move |proxy| {
            let mut dlg = rfd::FileDialog::new()
                .set_title(title)
                .add_filter(filter, &["mp3", "wav", "flac", "ogg", "m4a", "emp"]);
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

    fn pick_and_import_asset_folder(&mut self) {
        let title = tr(self.cfg.ui_lang).dlg_asset_dir_title;
        let start_dir = self.catalog.preferred_root(&self.cfg.asset_folders);
        self.spawn_file_dialog(move |proxy| {
            let mut dlg = rfd::FileDialog::new().set_title(title);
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

    fn reload_asset_catalog(&mut self, new_folder: Option<PathBuf>) {
        let lang = self.cfg.ui_lang;
        if let Some(folder) = new_folder
            && let Err(e) = self.cfg.add_asset_folder(folder)
        {
            self.set_error_toast(i18n::fmt_save_failed(lang, &e));
        }
        self.catalog = AssetCatalog::scan(&self.cfg.asset_folders);
        let msg = i18n::fmt_catalog_indexed(
            lang,
            self.catalog.characters.len(),
            self.catalog.sequences.len(),
            self.catalog.motions.len(),
            self.catalog.sounds.len(),
        );

        let need_char = self
            .character
            .as_ref()
            .is_none_or(|c| c.total_vertices() < 100);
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

        let init_char = self
            .cfg
            .selected_character
            .as_ref()
            .and_then(|p| CharacterGroup::load(p).ok());
        let width_ratio = init_char.as_ref().map_or(1.0, |g| g.width_ratio);

        let init_w = (BASE_DANCER_W * width_ratio * self.cfg.dancer_scale).round() as u32;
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
        // 校验已保存坐标是否落在任一当前已连接显示器的工作区内（防止副屏拔除后人偶永久处于屏幕外）
        let valid_saved_pos = self.cfg.dancer_pos.filter(|&(px, py)| {
            self.monitors.iter().any(|m| {
                px + (dancer_sz.width as i32) > m.work.left
                    && px < m.work.right
                    && py + (dancer_sz.height as i32) > m.work.top
                    && py < m.work.bottom
            })
        });
        let (dx, dy) = valid_saved_pos.unwrap_or_else(|| {
            compute_dancer_pos_on_monitor(
                self.cfg.dancer_monitor_idx,
                dancer_sz.width as i32,
                dancer_sz.height as i32,
                false,
            )
        });
        dancer_win.set_outer_position(PhysicalPosition::new(dx, dy));

        let dancer_hwnd = Self::hwnd_of(&dancer_win).expect("获取人偶窗口 HWND 失败");
        apply_dancer_window_style(dancer_hwnd, self.cfg.click_through, self.cfg.always_on_top);

        let mut dancer_renderer =
            DancerRenderer::new(&gpu, dancer_hwnd, dancer_sz.width, dancer_sz.height)
                .expect("创建桌面人偶渲染器失败");

        if let Some(group) = init_char {
            dancer_renderer.upload_group(&gpu, &group);
            self.character = Some(group);
        }
        if let Some(mpath) = self.cfg.selected_motion.clone()
            && let Ok(pool) = MotionPoolHandle::load_file(&mpath)
        {
            if self.cfg.selected_clip_idx >= pool.clip_count {
                self.cfg.selected_clip_idx = 0;
            }
            self.motion = Some(pool);
        }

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
            style_tray_panel(phwnd, self.cfg.ui_theme == UiTheme::Dark);
        }
        let psz = panel_win.outer_size();
        let (px, py) = compute_tray_panel_pos(psz.width as i32, psz.height as i32);
        panel_win.set_outer_position(PhysicalPosition::new(px, py));

        let preloaded_fonts = self
            .font_preload
            .take()
            .and_then(|h| h.join().ok())
            .unwrap_or_default();
        let panel = TrayPanel::new(&gpu, panel_win, self.cfg.ui_theme, preloaded_fonts)
            .expect("初始化托盘控制面板失败");

        let tray = match TrayController::new(
            self.proxy.clone(),
            self.cfg.ui_lang,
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

        if let Some(custom_mp3) = self.cfg.custom_music_path.clone()
            && custom_mp3.exists()
        {
            self.load_custom_music_path(custom_mp3, false);
        } else if let Some(seq_path) = self.cfg.selected_sequence.clone()
            && seq_path.exists()
        {
            self.load_sequence_path(seq_path, true);
        }

        // 若上次保存的壁纸为动态视频（.mp4 等），启动后自动恢复播放
        if let Some(wp) = self.cfg.current_wallpaper.clone()
            && is_video_wallpaper(&wp)
            && wp.exists()
        {
            self.apply_wallpapers_batch(vec![wp]);
        }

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
                self.save_config();
                self.reset_slideshow_timer();
            }
            UserEvent::WallpaperLibraryScanned(scan_id, entries) => {
                if scan_id != self.wallpaper_scan_gen {
                    return;
                }
                self.scanning_wallpapers = false;
                let total = entries.len();
                let had_current = self.cfg.current_wallpaper.is_some();
                self.playlist.set_entries(
                    entries,
                    self.cfg.current_wallpaper.as_deref(),
                    self.cfg.slideshow_shuffle,
                );
                if total > 0 && !had_current {
                    self.step_wallpaper_next();
                } else {
                    self.reset_slideshow_timer();
                }
                self.set_toast(i18n::fmt_wp_ready(self.cfg.ui_lang, total));
            }
            UserEvent::ImportCharacter => self.pick_and_import_character(),
            UserEvent::ImportMotion => self.pick_and_import_motion(),
            UserEvent::ImportSequence => self.pick_and_import_sequence(),
            UserEvent::ImportCustomMusic => self.pick_and_import_custom_music(),
            UserEvent::SequenceNext => self.step_music_or_sequence(false, true),
            UserEvent::ToggleMute => {
                self.cfg.music_muted = !self.cfg.music_muted;
                self.save_config();
                self.sync_audio_state();
            }
            UserEvent::ImportAssetFolder => self.pick_and_import_asset_folder(),
            UserEvent::ToggleVisible => {
                self.cfg.dancer_visible = !self.cfg.dancer_visible;
                self.save_config();
                self.sync_dancer_window_style();
            }
            UserEvent::TogglePause => {
                self.cfg.dancer_paused = !self.cfg.dancer_paused;
                self.save_config();
                self.sync_dancer_window_style();
            }
            UserEvent::ToggleClickThrough => {
                self.cfg.click_through = !self.cfg.click_through;
                self.save_config();
                self.sync_dancer_window_style();
            }
            UserEvent::ToggleTopMost => {
                self.cfg.always_on_top = !self.cfg.always_on_top;
                self.save_config();
                self.sync_dancer_window_style();
            }
            UserEvent::DialogPickedWallpaperFiles(paths) => {
                self.finish_file_dialog();
                if let Some(first) = paths.first().cloned() {
                    let count = paths.len();
                    if let Err(e) = self.cfg.add_wallpaper_files(paths) {
                        self.set_error_toast(i18n::fmt_save_failed(self.cfg.ui_lang, &e));
                    }
                    if count > 1 && !self.cfg.slideshow_enabled {
                        self.cfg.slideshow_enabled = true;
                        self.save_config();
                    }
                    self.apply_wallpapers_batch(vec![first]);
                    self.trigger_wallpaper_scan();
                }
            }
            UserEvent::DialogPickedWallpaperFolder(folder) => {
                self.finish_file_dialog();
                if let Err(e) = self.cfg.add_wallpaper_folder(folder) {
                    self.set_error_toast(i18n::fmt_save_failed(self.cfg.ui_lang, &e));
                }
                if !self.cfg.slideshow_enabled {
                    self.cfg.slideshow_enabled = true;
                    self.save_config();
                }
                self.set_toast(tr(self.cfg.ui_lang).toast_wp_scanning.to_string());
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
                self.audio_stopped_by_user = false;
                self.load_sequence_path(path, true);
            }
            UserEvent::DialogPickedCustomMusic(path) => {
                self.finish_file_dialog();
                self.load_custom_music_path(path, true);
            }
            UserEvent::DialogPickedAssetFolder(folder) => {
                self.finish_file_dialog();
                self.reload_asset_catalog(Some(folder));
            }
            UserEvent::DialogCancelled => {
                self.finish_file_dialog();
            }
            UserEvent::Quit => {
                self.video_wallpaper.stop_all();
                self.audio.stop();
                let _ = self.cfg.save();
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
                    self.save_config();
                    self.sync_dancer_window_style();
                }
                WindowEvent::Resized(PhysicalSize { width, height }) => {
                    if let (Some(gpu), Some(ren)) = (&self.gpu, &mut self.dancer_renderer) {
                        ren.resize(gpu, width, height);
                    }
                }
                WindowEvent::Moved(pos) => {
                    // 过滤 Windows 最小化哨兵坐标（如 -32000, -32000），避免污染持久化窗口位置
                    if pos.x > -30000 && pos.y > -30000 {
                        self.cfg.dancer_pos = Some((pos.x, pos.y));
                        self.mark_config_dirty();
                    }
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
                    self.mark_config_dirty();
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
                    let monitor_labels: Vec<String> = self
                        .monitors
                        .iter()
                        .map(|m| {
                            if m.is_primary {
                                format!("#{}* ({}x{})", m.index + 1, m.width(), m.height())
                            } else {
                                format!("#{} ({}x{})", m.index + 1, m.width(), m.height())
                            }
                        })
                        .collect();

                    let tel = PanelTelemetry {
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
                        monitor_labels,
                    };

                    let actions = if let (Some(gpu), Some(panel)) = (&self.gpu, &mut self.panel) {
                        panel.render(gpu, &mut self.cfg, &self.catalog, &tel)
                    } else {
                        return;
                    };

                    if actions.close_panel {
                        self.hide_panel();
                    }
                    if actions.import_wallpaper_folder {
                        self.pick_and_import_wallpaper_folder();
                    }
                    if let Some(idx) = actions.remove_wallpaper_folder
                        && idx < self.cfg.wallpaper_folders.len()
                    {
                        self.cfg.wallpaper_folders.remove(idx);
                        self.save_config();
                        self.trigger_wallpaper_scan();
                    }
                    if actions.refresh_wallpaper_library {
                        self.set_toast(tr(self.cfg.ui_lang).toast_wp_rescanning.to_string());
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
                    if actions.wallpaper_fit_changed {
                        let need = self.desired_wallpaper_batch_len();
                        let pure_video_same_mode = self.video_wallpaper.is_active()
                            && self.video_wallpaper.active_mode()
                                == Some(self.cfg.wallpaper_monitor_mode)
                            && !self.current_monitor_wallpapers.is_empty()
                            && self
                                .current_monitor_wallpapers
                                .iter()
                                .all(|p| is_video_wallpaper(p));
                        if pure_video_same_mode {
                            // 仅切换「填充/适应/拉伸/居中/跨区」时，直接实时刷新视频裁剪矩形，零黑屏重启
                            self.video_wallpaper.set_fit(self.cfg.wallpaper_fit);
                        } else if need > 1 && self.current_monitor_wallpapers.len() < need {
                            // 刚切到「每屏独立」时立即按活跃屏幕数抓取不同壁纸，避免多屏显示同一张图
                            if !self.playlist.is_empty() {
                                let batch = self
                                    .playlist
                                    .take_next_batch(need, self.cfg.slideshow_shuffle);
                                self.apply_wallpapers_batch(batch);
                            } else if let Some(wp) = self.cfg.current_wallpaper.clone() {
                                self.apply_wallpapers_batch(vec![wp]);
                            }
                        } else if !self.current_monitor_wallpapers.is_empty() {
                            let batch = self.current_monitor_wallpapers.clone();
                            self.apply_wallpapers_batch(batch);
                        } else if let Some(wp) = self.cfg.current_wallpaper.clone() {
                            self.apply_wallpapers_batch(vec![wp]);
                        }
                    }
                    if actions.slideshow_changed {
                        self.reset_slideshow_timer();
                    }
                    if actions.import_sequence {
                        self.pick_and_import_sequence();
                    }
                    if let Some(sp) = actions.select_sequence {
                        self.audio_stopped_by_user = false;
                        self.load_sequence_path(sp, true);
                    }
                    if actions.seq_prev {
                        self.step_music_or_sequence(true, true);
                    }
                    if actions.seq_next {
                        self.step_music_or_sequence(false, true);
                    }
                    if actions.import_custom_music {
                        self.pick_and_import_custom_music();
                    }
                    if actions.stop_music {
                        self.audio.stop();
                        self.audio_stopped_by_user = true;
                        self.cfg.custom_music_path = None;
                        self.custom_music_playlist.clear();
                        self.save_config();
                        self.set_toast(tr(self.cfg.ui_lang).toast_music_stopped.to_string());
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
                        self.save_config();
                        self.reload_asset_catalog(None);
                    }
                    if actions.refresh_asset_catalog {
                        self.reload_asset_catalog(None);
                    }
                    if actions.dancer_monitor_changed {
                        self.move_dancer_to_monitor(false);
                    }
                    if actions.lang_changed
                        && let Some(tray) = &self.tray
                    {
                        tray.set_language(self.cfg.ui_lang);
                    }
                    if actions.theme_changed
                        && let Some(p) = &self.panel
                        && let Some(hwnd) = Self::hwnd_of(&p.window)
                    {
                        set_panel_dark_mode(hwnd, self.cfg.ui_theme == UiTheme::Dark);
                    }
                    if actions.style_changed {
                        self.sync_dancer_window_style();
                    }
                    if actions.scale_changed {
                        self.apply_dancer_scale();
                    }
                    if actions.center_dancer {
                        self.move_dancer_to_monitor(true);
                    }
                    if actions.config_dirty {
                        self.mark_config_dirty();
                    }
                    if actions.quit_app {
                        self.video_wallpaper.stop_all();
                        self.audio.stop();
                        self.flush_dirty_config_if_due(true);
                        let _ = self.cfg.save();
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

        // 防抖落盘：拖动人偶/滑块结束后 400 ms 统一写一次 config.json，杜绝 UI 线程写盘风暴
        self.flush_dirty_config_if_due(false);

        // 若动态视频壁纸刚刚完成元数据解码，立刻应用当前缩放适配模式（填充/适应/拉伸/居中/跨区）
        if self.video_wallpaper.is_active() {
            self.video_wallpaper.sync_layout_if_needed();
        }

        // 1 Hz 低频巡检：内存统计、全屏节能检测、视频壁纸健康恢复、壁纸定时轮播、音乐连续播放切歌
        if now.duration_since(self.last_telemetry_at) >= Duration::from_secs(1) {
            self.last_telemetry_at = now;
            self.cached_mem_mb = current_process_memory_mb();
            let prev_fs = self.fullscreen_auto_paused;
            self.fullscreen_auto_paused =
                self.cfg.auto_pause_fullscreen && is_fullscreen_app_active();
            if prev_fs != self.fullscreen_auto_paused {
                self.sync_audio_state();
                if self.video_wallpaper.is_active() {
                    self.video_wallpaper.set_paused(self.fullscreen_auto_paused);
                }
            }

            if self.video_wallpaper.is_active() {
                match self.video_wallpaper.check_health() {
                    Ok(true) => {
                        // explorer.exe 重启导致 WorkerW/HWND 失效：自动重新挂载当前动态壁纸
                        if !self.current_monitor_wallpapers.is_empty() {
                            let batch = self.current_monitor_wallpapers.clone();
                            self.apply_wallpapers_batch(batch);
                        }
                    }
                    Ok(false) => {}
                    Err(e) => self.set_error_toast(e),
                }
            }

            if self.cfg.slideshow_enabled && !self.playlist.is_empty() {
                if let Some(due) = self.next_slide_at {
                    if now >= due {
                        self.step_wallpaper_next();
                    }
                } else {
                    self.reset_slideshow_timer();
                }
            }

            // 修复连续播放：音频播完时自动无缝连播下一首；若重播/切歌失败则停止音轨防止 1 Hz 无限重试风暴
            if self.audio.is_finished() && !self.cfg.dancer_paused && !self.fullscreen_auto_paused {
                let can_next_custom =
                    self.cfg.custom_music_path.is_some() && self.custom_music_playlist.len() > 1;
                let can_next_seq = self.sequence.is_some() && self.catalog.sequences.len() > 1;
                if self.cfg.music_auto_next && (can_next_custom || can_next_seq) {
                    self.step_music_or_sequence(false, false);
                    if self.audio.is_finished() {
                        self.audio.stop();
                    }
                } else if self.audio.restart_current() {
                    self.seq_clock_secs = 0.0;
                } else {
                    self.audio.stop();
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

        // 人偶暂停/隐藏且仅面板展开时：不再以 60 FPS 空转重绘人偶与面板，仅 2 Hz 刷新遥测（鼠标/键盘输入仍即时重绘）
        if !dancer_active {
            self.effective_fps = 0.0;
            let idle_interval = Duration::from_millis(500);
            if now.duration_since(self.last_idle_panel_redraw_at) >= idle_interval {
                self.last_idle_panel_redraw_at = now;
                if let Some(p) = &self.panel {
                    p.window.request_redraw();
                }
            }
            event_loop.set_control_flow(ControlFlow::WaitUntil(
                self.last_idle_panel_redraw_at + idle_interval,
            ));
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
                            if self.cfg.music_auto_next && self.catalog.sequences.len() > 1 {
                                self.step_music_or_sequence(false, false);
                            }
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
    // 单实例保护：防止用户多次双击图标启动多个冲突进程
    let _single_instance = match SingleInstanceGuard::acquire() {
        Some(guard) => guard,
        None => return,
    };

    let show_panel = std::env::args().any(|a| a == "--show-panel");

    let event_loop = EventLoop::<UserEvent>::with_user_event()
        .build()
        .expect("创建 Windows 事件循环失败");
    let proxy = event_loop.create_proxy();

    let mut app = App::new(proxy, show_panel);
    event_loop.run_app(&mut app).expect("事件循环运行异常");
}
