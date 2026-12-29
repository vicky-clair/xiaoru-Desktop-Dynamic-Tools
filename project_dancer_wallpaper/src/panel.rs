//! 精简三标签页系统托盘控制面板（`egui` + `wgpu`）。
//! - 原生支持 **简体中文 / English / 日本語** 实时切换（自动加载微软雅黑 + 日文 Yu Gothic 回退字体）；
//! - 原生支持 **深色 (黑) / 浅色 (白)** 主题实时切换；
//! - 已移除壁纸大图预览解码以大幅降低内存占用，界面按「人偶与音乐」「壁纸」「设置」三页精简排布。

use crate::i18n::{Tr, UiLang, UiTheme, tr};
use crate::renderer::GpuContext;
use crate::state::{AppConfig, AssetCatalog};
use crate::wallpaper::{MonitorWallpaperMode, WallpaperFit};
use std::path::PathBuf;
use std::sync::Arc;
use winit::event::WindowEvent;
use winit::window::Window;

/// 面板顶部三大精简标签页。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum PanelTab {
    #[default]
    Dancer,
    Wallpaper,
    Settings,
}

/// 单帧 UI 渲染期间收集的用户交互动作，交由主应用层统一执行。
#[derive(Debug, Default)]
pub struct PanelActions {
    pub close_panel: bool,
    pub import_wallpaper_folder: bool,
    pub remove_wallpaper_folder: Option<usize>,
    pub refresh_wallpaper_library: bool,
    pub wp_prev: bool,
    pub wp_next: bool,
    pub wp_random: bool,
    pub wallpaper_fit_changed: bool,
    pub slideshow_changed: bool,
    pub import_character: bool,
    pub select_character: Option<PathBuf>,
    pub import_motion: bool,
    pub select_motion: Option<PathBuf>,
    pub import_sequence: bool,
    pub select_sequence: Option<PathBuf>,
    pub seq_prev: bool,
    pub seq_next: bool,
    pub import_custom_music: bool,
    pub stop_music: bool,
    pub audio_changed: bool,
    pub import_asset_folder: bool,
    pub remove_asset_folder: Option<usize>,
    pub refresh_asset_catalog: bool,
    pub dancer_monitor_changed: bool,
    pub lang_changed: bool,
    pub theme_changed: bool,
    pub style_changed: bool,
    pub scale_changed: bool,
    pub center_dancer: bool,
    pub config_dirty: bool,
    pub quit_app: bool,
}

/// 控制面板展示所需的只读运行状态遥测快照。
pub struct PanelTelemetry {
    pub mem_mb: f32,
    pub effective_fps: f32,
    pub auto_paused: bool,
    pub playlist_pos: usize,
    pub playlist_total: usize,
    pub scanning_wallpapers: bool,
    pub next_slide_secs: Option<u64>,
    pub active_track_name: Option<String>,
    pub audio_pos_secs: f32,
    pub audio_dur_secs: Option<f32>,
    pub in_sequence_mode: bool,
    pub monitor_labels: Vec<String>,
}

/// 系统托盘弹出控制面板实例。
pub struct TrayPanel {
    pub window: Arc<Window>,
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    egui_ctx: egui::Context,
    egui_state: egui_winit::State,
    egui_renderer: egui_wgpu::Renderer,
    active_tab: PanelTab,
    applied_theme: Option<UiTheme>,
    char_filter: String,
    motion_filter: String,
    seq_filter: String,
    /// `(提示文本, 是否为错误样式)`
    pub status_toast: Option<(String, bool)>,
}

/// 后台线程预读的中日文系统字体字节，消除首次构建控制面板时的同步 IO 卡顿与首帧方块闪烁。
#[derive(Default)]
pub struct PreloadedFonts {
    pub zh: Option<Vec<u8>>,
    pub ja: Option<Vec<u8>>,
}

/// 启动后台线程并行预读微软雅黑与 Yu Gothic 字体文件（约 33 MB），与 GPU/资产初始化重叠执行。
pub fn preload_cjk_fonts_async() -> std::thread::JoinHandle<PreloadedFonts> {
    std::thread::spawn(|| {
        let zh_candidates = [
            r"C:\Windows\Fonts\msyh.ttc",
            r"C:\Windows\Fonts\msyh.ttf",
            r"C:\Windows\Fonts\simhei.ttf",
        ];
        let ja_candidates = [
            r"C:\Windows\Fonts\YuGothM.ttc",
            r"C:\Windows\Fonts\meiryo.ttc",
            r"C:\Windows\Fonts\msgothic.ttc",
        ];
        let zh = zh_candidates.iter().find_map(|p| std::fs::read(p).ok());
        let ja = ja_candidates.iter().find_map(|p| std::fs::read(p).ok());
        PreloadedFonts { zh, ja }
    })
}

const INTERVAL_PRESETS: &[(u64, &str)] = &[
    (30, "30s"),
    (60, "1m"),
    (300, "5m"),
    (900, "15m"),
    (1800, "30m"),
    (3600, "1h"),
];

impl TrayPanel {
    pub fn new(
        gpu: &GpuContext,
        window: Arc<Window>,
        theme: UiTheme,
        preloaded_fonts: PreloadedFonts,
    ) -> Result<Self, String> {
        let size = window.inner_size();
        let surface = gpu
            .instance
            .create_surface(window.clone())
            .map_err(|e| format!("创建控制面板 Surface 失败: {e}"))?;

        let caps = surface.get_capabilities(&gpu.adapter);
        let format = caps
            .formats
            .iter()
            .copied()
            .find(|f| !f.is_srgb())
            .or_else(|| caps.formats.first().copied())
            .ok_or_else(|| "显卡表面未返回任何可用像素格式".to_string())?;
        let alpha_mode = caps
            .alpha_modes
            .first()
            .copied()
            .ok_or_else(|| "显卡表面未返回任何可用 Alpha 模式".to_string())?;

        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format,
            width: size.width.max(1),
            height: size.height.max(1),
            present_mode: wgpu::PresentMode::Fifo,
            alpha_mode,
            view_formats: vec![],
            desired_maximum_frame_latency: 2,
        };
        surface.configure(&gpu.device, &config);

        let egui_ctx = egui::Context::default();
        configure_cjk_fonts(&egui_ctx, preloaded_fonts);
        apply_egui_theme(&egui_ctx, theme);

        let egui_state = egui_winit::State::new(
            egui_ctx.clone(),
            egui::ViewportId::ROOT,
            &window,
            Some(window.scale_factor() as f32),
            None,
            None,
        );
        let egui_renderer = egui_wgpu::Renderer::new(&gpu.device, format, None, 1, false);

        Ok(Self {
            window,
            surface,
            config,
            egui_ctx,
            egui_state,
            egui_renderer,
            active_tab: PanelTab::Dancer,
            applied_theme: Some(theme),
            char_filter: String::new(),
            motion_filter: String::new(),
            seq_filter: String::new(),
            status_toast: None,
        })
    }

    pub fn resize(&mut self, gpu: &GpuContext, width: u32, height: u32) {
        let w = width.max(1);
        let h = height.max(1);
        if self.config.width == w && self.config.height == h {
            return;
        }
        self.config.width = w;
        self.config.height = h;
        self.surface.configure(&gpu.device, &self.config);
    }

    pub fn on_window_event(&mut self, event: &WindowEvent) -> bool {
        self.egui_state
            .on_window_event(&self.window, event)
            .consumed
    }

    pub fn render(
        &mut self,
        gpu: &GpuContext,
        cfg: &mut AppConfig,
        catalog: &AssetCatalog,
        tel: &PanelTelemetry,
    ) -> PanelActions {
        if self.applied_theme != Some(cfg.ui_theme) {
            apply_egui_theme(&self.egui_ctx, cfg.ui_theme);
            self.applied_theme = Some(cfg.ui_theme);
        }

        let mut actions = PanelActions::default();
        let raw_input = self.egui_state.take_egui_input(&self.window);
        let toast = self.status_toast.clone();
        let lang = cfg.ui_lang;
        let t = tr(lang);
        let pal = Palette::for_theme(cfg.ui_theme);

        let full_output = self.egui_ctx.run(raw_input, |ctx| {
            egui::CentralPanel::default()
                .frame(
                    egui::Frame::new()
                        .fill(pal.bg)
                        .inner_margin(egui::Margin::same(12)),
                )
                .show(ctx, |ui| {
                    // ================= 顶部标题栏 =================
                    ui.horizontal(|ui| {
                        ui.label(
                            egui::RichText::new("Xiaoru Dynamic Tools")
                                .size(15.0)
                                .strong()
                                .color(pal.title),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.small_button(t.hide_to_tray).clicked() {
                                actions.close_panel = true;
                            }
                        });
                    });
                    ui.label(
                        egui::RichText::new(format!(
                            "{:.0} MB · {:.0} FPS{}",
                            tel.mem_mb,
                            tel.effective_fps,
                            if tel.auto_paused {
                                t.auto_paused_tag
                            } else {
                                ""
                            }
                        ))
                        .size(10.5)
                        .color(pal.muted),
                    );

                    // 顶部常驻状态提示条（不随滚动隐藏，支持正常/错误双语义配色）
                    if let Some((msg, is_err)) = &toast {
                        ui.add_space(4.0);
                        let (bg, border, fg) = if *is_err {
                            (pal.err_toast_bg, pal.err_toast_border, pal.err_toast_fg)
                        } else {
                            (pal.toast_bg, pal.toast_border, pal.toast_fg)
                        };
                        egui::Frame::new()
                            .fill(bg)
                            .stroke(egui::Stroke::new(1.0, border))
                            .corner_radius(6.0)
                            .inner_margin(egui::Margin::symmetric(8, 4))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.label(egui::RichText::new(msg).size(11.0).color(fg));
                            });
                    }

                    ui.add_space(6.0);

                    // ================= 三大精简标签页导航 =================
                    ui.horizontal(|ui| {
                        for (tab, label) in [
                            (PanelTab::Dancer, t.tab_dancer),
                            (PanelTab::Wallpaper, t.tab_wallpaper),
                            (PanelTab::Settings, t.tab_settings),
                        ] {
                            let sel = self.active_tab == tab;
                            if ui.selectable_label(sel, label).clicked() {
                                self.active_tab = tab;
                            }
                        }
                    });
                    ui.separator();
                    ui.add_space(4.0);

                    egui::ScrollArea::vertical()
                        .auto_shrink([false, false])
                        .show(ui, |ui| match self.active_tab {
                            PanelTab::Wallpaper => {
                                render_wallpaper_tab(ui, cfg, tel, t, &pal, &mut actions);
                            }
                            PanelTab::Dancer => {
                                render_dancer_tab(
                                    ui,
                                    cfg,
                                    catalog,
                                    tel,
                                    t,
                                    &pal,
                                    &mut self.seq_filter,
                                    &mut self.char_filter,
                                    &mut self.motion_filter,
                                    &mut actions,
                                );
                            }
                            PanelTab::Settings => {
                                render_settings_tab(ui, cfg, catalog, t, &pal, &mut actions);
                            }
                        });
                });
        });

        self.egui_state
            .handle_platform_output(&self.window, full_output.platform_output);

        let tris = self
            .egui_ctx
            .tessellate(full_output.shapes, full_output.pixels_per_point);

        for (id, delta) in &full_output.textures_delta.set {
            self.egui_renderer
                .update_texture(&gpu.device, &gpu.queue, *id, delta);
        }

        let screen_desc = egui_wgpu::ScreenDescriptor {
            size_in_pixels: [self.config.width, self.config.height],
            pixels_per_point: full_output.pixels_per_point,
        };

        let output = match self.surface.get_current_texture() {
            Ok(f) => f,
            Err(wgpu::SurfaceError::Lost | wgpu::SurfaceError::Outdated) => {
                self.surface.configure(&gpu.device, &self.config);
                return actions;
            }
            Err(_) => return actions,
        };
        let view = output
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());

        let mut encoder = gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("panel-encoder"),
            });

        self.egui_renderer.update_buffers(
            &gpu.device,
            &gpu.queue,
            &mut encoder,
            &tris,
            &screen_desc,
        );

        let clear = if cfg.ui_theme == UiTheme::Light {
            wgpu::Color {
                r: 0.96,
                g: 0.97,
                b: 0.98,
                a: 1.0,
            }
        } else {
            wgpu::Color {
                r: 0.094,
                g: 0.102,
                b: 0.125,
                a: 1.0,
            }
        };

        {
            let rp = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("panel-pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(clear),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            let mut rp_static = rp.forget_lifetime();
            self.egui_renderer
                .render(&mut rp_static, &tris, &screen_desc);
        }

        gpu.queue.submit(std::iter::once(encoder.finish()));
        output.present();

        for id in &full_output.textures_delta.free {
            self.egui_renderer.free_texture(id);
        }

        actions
    }
}

/// 壁纸与多显示器轮播页（无预览图，轻量极速）。
fn render_wallpaper_tab(
    ui: &mut egui::Ui,
    cfg: &mut AppConfig,
    tel: &PanelTelemetry,
    t: &Tr,
    pal: &Palette,
    actions: &mut PanelActions,
) {
    card_frame(pal).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label(
                egui::RichText::new(t.wp_title)
                    .size(13.5)
                    .strong()
                    .color(pal.accent_blue),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .add(
                        egui::Button::new(
                            egui::RichText::new(t.wp_add_folder)
                                .color(pal.primary_btn_fg)
                                .size(11.5),
                        )
                        .fill(pal.primary_btn_bg)
                        .corner_radius(6.0),
                    )
                    .clicked()
                {
                    actions.import_wallpaper_folder = true;
                }
            });
        });

        ui.add_space(6.0);

        // 上一张 / 下一张 / 随机 + 计数
        ui.horizontal(|ui| {
            let has_list = tel.playlist_total > 0;
            if ui
                .add_enabled(has_list, egui::Button::new(t.wp_prev).small())
                .clicked()
            {
                actions.wp_prev = true;
            }
            if ui
                .add_enabled(has_list, egui::Button::new(t.wp_next).small())
                .clicked()
            {
                actions.wp_next = true;
            }
            if ui
                .add_enabled(has_list, egui::Button::new(t.wp_random).small())
                .clicked()
            {
                actions.wp_random = true;
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let badge = if tel.scanning_wallpapers {
                    t.wp_scanning.to_string()
                } else if tel.playlist_total > 0 {
                    format!(
                        "{} / {} ({}{}{})",
                        tel.playlist_pos,
                        tel.playlist_total,
                        t.wp_count_fmt_prefix,
                        tel.playlist_total,
                        t.wp_count_fmt_suffix
                    )
                } else {
                    format!("{}0{}", t.wp_count_fmt_prefix, t.wp_count_fmt_suffix)
                };
                ui.label(egui::RichText::new(badge).size(11.0).color(pal.muted));
            });
        });

        ui.add_space(6.0);
        ui.horizontal(|ui| {
            if ui
                .checkbox(&mut cfg.slideshow_enabled, t.wp_auto_slide)
                .changed()
            {
                actions.slideshow_changed = true;
                actions.config_dirty = true;
            }
            if ui
                .checkbox(&mut cfg.slideshow_shuffle, t.wp_shuffle)
                .changed()
            {
                actions.slideshow_changed = true;
                actions.config_dirty = true;
            }
            if let Some(secs) = tel.next_slide_secs {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(
                        egui::RichText::new(format!(
                            "{} {:02}:{:02}",
                            t.wp_next_in,
                            secs / 60,
                            secs % 60
                        ))
                        .size(10.5)
                        .color(pal.accent_green),
                    );
                });
            }
        });

        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            ui.label(
                egui::RichText::new(t.wp_interval)
                    .size(11.5)
                    .color(pal.muted),
            );
            for &(secs, lbl) in INTERVAL_PRESETS {
                let sel = cfg.slideshow_interval_secs == secs;
                if ui.selectable_label(sel, lbl).clicked() && !sel {
                    cfg.slideshow_interval_secs = secs;
                    actions.slideshow_changed = true;
                    actions.config_dirty = true;
                }
            }
        });

        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            ui.label(egui::RichText::new(t.wp_fit).size(11.5).color(pal.muted));
            for fit in WallpaperFit::ALL {
                let sel = cfg.wallpaper_fit == fit;
                if ui.selectable_label(sel, fit.label(cfg.ui_lang)).clicked() && !sel {
                    cfg.wallpaper_fit = fit;
                    actions.wallpaper_fit_changed = true;
                    actions.config_dirty = true;
                }
            }
        });

        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            ui.label(
                egui::RichText::new(t.wp_monitor_mode)
                    .size(11.5)
                    .color(pal.muted),
            );
            for mode in MonitorWallpaperMode::ALL {
                let sel = cfg.wallpaper_monitor_mode == mode;
                if ui.selectable_label(sel, mode.label(cfg.ui_lang)).clicked() && !sel {
                    cfg.wallpaper_monitor_mode = mode;
                    actions.wallpaper_fit_changed = true;
                    actions.config_dirty = true;
                }
            }
        });

        ui.add_space(6.0);
        if cfg.wallpaper_folders.is_empty() {
            ui.label(
                egui::RichText::new(t.wp_empty_hint)
                    .size(11.0)
                    .color(pal.muted),
            );
        } else {
            ui.horizontal(|ui| {
                ui.label(
                    egui::RichText::new(format!(
                        "{} ({})",
                        t.wp_folders_label,
                        cfg.wallpaper_folders.len()
                    ))
                    .size(11.0)
                    .color(pal.muted),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.small_button(t.wp_refresh).clicked() {
                        actions.refresh_wallpaper_library = true;
                    }
                });
            });
            for (i, dir) in cfg.wallpaper_folders.iter().enumerate() {
                let short = dir.file_name().and_then(|s| s.to_str()).unwrap_or("Folder");
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new(short).size(11.0).color(pal.text))
                        .on_hover_text(dir.to_string_lossy());
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.small_button("×").clicked() {
                            actions.remove_wallpaper_folder = Some(i);
                        }
                    });
                });
            }
        }
    });
}

/// 人偶与音乐控制页（精简紧凑，涵盖 `.cfg` 组合、`.dsq` 连续播放、多屏选择与核心外观）。
#[allow(clippy::too_many_arguments)]
fn render_dancer_tab(
    ui: &mut egui::Ui,
    cfg: &mut AppConfig,
    catalog: &AssetCatalog,
    tel: &PanelTelemetry,
    t: &Tr,
    pal: &Palette,
    seq_filter: &mut String,
    char_filter: &mut String,
    motion_filter: &mut String,
    actions: &mut PanelActions,
) {
    // 卡片 1：舞曲与连续音乐播放
    card_frame(pal).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label(
                egui::RichText::new(t.music_title)
                    .size(13.0)
                    .strong()
                    .color(pal.accent_warm),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.small_button(t.import_music).clicked() {
                    actions.import_custom_music = true;
                }
                if tel.active_track_name.is_some() && ui.small_button(t.stop_music).clicked() {
                    actions.stop_music = true;
                }
            });
        });

        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.label(t.song_label);
            let cur_seq = if tel.in_sequence_mode {
                cfg.selected_sequence
                    .as_ref()
                    .and_then(|p| p.file_stem())
                    .and_then(|s| s.to_str())
                    .unwrap_or("-")
            } else {
                t.standalone_mode
            };
            egui::ComboBox::from_id_salt("seq_combo")
                .selected_text(cur_seq)
                .width(165.0)
                .show_ui(ui, |ui| {
                    ui.add(egui::TextEdit::singleline(seq_filter).hint_text(t.search_song_hint));
                    let flt = seq_filter.to_ascii_lowercase();
                    for entry in &catalog.sequences {
                        if !flt.is_empty() && !entry.name.to_ascii_lowercase().contains(&flt) {
                            continue;
                        }
                        let sel = tel.in_sequence_mode
                            && cfg.selected_sequence.as_ref() == Some(&entry.path);
                        if ui.selectable_label(sel, &entry.name).clicked() {
                            actions.select_sequence = Some(entry.path.clone());
                        }
                    }
                });
            if ui.small_button(t.import_dsq).clicked() {
                actions.import_sequence = true;
            }
        });

        ui.add_space(4.0);
        ui.horizontal(|ui| {
            let can_step = !catalog.sequences.is_empty() || cfg.custom_music_path.is_some();
            if ui
                .add_enabled(can_step, egui::Button::new(t.prev_song).small())
                .clicked()
            {
                actions.seq_prev = true;
            }
            if ui
                .add_enabled(can_step, egui::Button::new(t.next_song).small())
                .clicked()
            {
                actions.seq_next = true;
            }
            if ui.checkbox(&mut cfg.music_auto_next, t.auto_next).changed() {
                actions.config_dirty = true;
            }
            if ui.checkbox(&mut cfg.music_muted, t.mute).changed() {
                actions.audio_changed = true;
                actions.config_dirty = true;
            }
        });

        if ui
            .add(
                egui::Slider::new(&mut cfg.music_volume, 0.0..=1.0)
                    .text(t.volume)
                    .custom_formatter(|v, _| format!("{}%", (v * 100.0).round() as i32)),
            )
            .changed()
        {
            actions.audio_changed = true;
            actions.config_dirty = true;
        }

        if let Some(track) = &tel.active_track_name {
            let pos = tel.audio_pos_secs as u32;
            let dur_text = if let Some(d) = tel.audio_dur_secs {
                let ds = d as u32;
                format!(
                    "{:02}:{:02} / {:02}:{:02}",
                    pos / 60,
                    pos % 60,
                    ds / 60,
                    ds % 60
                )
            } else {
                format!("{:02}:{:02}", pos / 60, pos % 60)
            };
            ui.horizontal(|ui| {
                ui.label(
                    egui::RichText::new(format!("{}: {track}", t.now_playing))
                        .size(10.5)
                        .color(pal.accent_warm),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(egui::RichText::new(dur_text).size(10.5).color(pal.muted));
                });
            });
            if let Some(d) = tel.audio_dur_secs
                && d > 0.5
            {
                let frac = (tel.audio_pos_secs / d).clamp(0.0, 1.0);
                ui.add(egui::ProgressBar::new(frac).desired_height(4.0));
            }
        }
    });

    ui.add_space(6.0);

    // 卡片 2：3D 桌面人偶
    card_frame(pal).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label(
                egui::RichText::new(t.dancer_title)
                    .size(13.0)
                    .strong()
                    .color(pal.accent_green),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.small_button(t.link_assets).clicked() {
                    actions.import_asset_folder = true;
                }
                if ui.small_button(t.center_dancer).clicked() {
                    actions.center_dancer = true;
                }
            });
        });

        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            if ui
                .checkbox(&mut cfg.dancer_visible, t.show_dancer)
                .changed()
            {
                actions.style_changed = true;
                actions.config_dirty = true;
            }
            if ui.checkbox(&mut cfg.dancer_paused, t.pause_all).changed() {
                actions.audio_changed = true;
                actions.config_dirty = true;
            }
            if ui
                .checkbox(&mut cfg.click_through, t.click_through)
                .changed()
            {
                actions.style_changed = true;
                actions.config_dirty = true;
            }
            if ui
                .checkbox(&mut cfg.always_on_top, t.always_on_top)
                .changed()
            {
                actions.style_changed = true;
                actions.config_dirty = true;
            }
        });

        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.label(t.character_label);
            let cur_char = cfg
                .selected_character
                .as_ref()
                .and_then(|p| p.file_stem())
                .and_then(|s| s.to_str())
                .unwrap_or("-");
            egui::ComboBox::from_id_salt("char_combo")
                .selected_text(cur_char)
                .width(155.0)
                .show_ui(ui, |ui| {
                    ui.add(egui::TextEdit::singleline(char_filter).hint_text(t.search_char_hint));
                    let flt = char_filter.to_ascii_lowercase();
                    for entry in &catalog.characters {
                        if !flt.is_empty() && !entry.name.to_ascii_lowercase().contains(&flt) {
                            continue;
                        }
                        let sel = cfg.selected_character.as_ref() == Some(&entry.path);
                        if ui.selectable_label(sel, &entry.name).clicked() {
                            actions.select_character = Some(entry.path.clone());
                        }
                    }
                });
            if ui.small_button(t.import_char).clicked() {
                actions.import_character = true;
            }
        });

        ui.horizontal(|ui| {
            ui.label(t.motion_label);
            let cur_mot = if tel.in_sequence_mode {
                t.follow_dsq
            } else {
                cfg.selected_motion
                    .as_ref()
                    .and_then(|p| p.file_stem())
                    .and_then(|s| s.to_str())
                    .unwrap_or("-")
            };
            egui::ComboBox::from_id_salt("motion_combo")
                .selected_text(cur_mot)
                .width(155.0)
                .show_ui(ui, |ui| {
                    ui.add(
                        egui::TextEdit::singleline(motion_filter).hint_text(t.search_motion_hint),
                    );
                    let flt = motion_filter.to_ascii_lowercase();
                    for entry in &catalog.motions {
                        if !flt.is_empty() && !entry.name.to_ascii_lowercase().contains(&flt) {
                            continue;
                        }
                        let sel = !tel.in_sequence_mode
                            && cfg.selected_motion.as_ref() == Some(&entry.path);
                        if ui.selectable_label(sel, &entry.name).clicked() {
                            actions.select_motion = Some(entry.path.clone());
                        }
                    }
                });
            if ui.small_button(t.import_motion).clicked() {
                actions.import_motion = true;
            }
        });

        // 多显示器时显示人偶所在屏幕快捷切换
        if tel.monitor_labels.len() > 1 {
            ui.add_space(3.0);
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    egui::RichText::new(t.dancer_monitor)
                        .size(11.0)
                        .color(pal.muted),
                );
                for (i, lbl) in tel.monitor_labels.iter().enumerate() {
                    let sel = cfg.dancer_monitor_idx == i;
                    if ui.selectable_label(sel, lbl).clicked() && !sel {
                        cfg.dancer_monitor_idx = i;
                        actions.dancer_monitor_changed = true;
                        actions.config_dirty = true;
                    }
                }
            });
        }

        ui.add_space(4.0);
        if ui
            .add(egui::Slider::new(&mut cfg.dancer_scale, 0.5..=2.0).text(t.scale))
            .changed()
        {
            actions.scale_changed = true;
            actions.config_dirty = true;
        }
        if ui
            .add(egui::Slider::new(&mut cfg.dancer_opacity, 0.25..=1.0).text(t.opacity))
            .changed()
        {
            actions.config_dirty = true;
        }
        if ui
            .add(egui::Slider::new(&mut cfg.dancer_yaw_deg, -180.0..=180.0).text(t.rotation))
            .changed()
        {
            actions.config_dirty = true;
        }
    });
}

/// 外观与系统设置页（语言、黑白主题、帧率、全屏节能与资产目录管理）。
fn render_settings_tab(
    ui: &mut egui::Ui,
    cfg: &mut AppConfig,
    catalog: &AssetCatalog,
    t: &Tr,
    pal: &Palette,
    actions: &mut PanelActions,
) {
    card_frame(pal).show(ui, |ui| {
        ui.label(
            egui::RichText::new(t.settings_title)
                .size(13.5)
                .strong()
                .color(pal.accent_blue),
        );
        ui.add_space(6.0);

        // 语言切换：中文 / English / 日本語
        ui.horizontal(|ui| {
            ui.label(
                egui::RichText::new(t.language_label)
                    .size(11.5)
                    .color(pal.muted),
            );
            for lang in UiLang::ALL {
                let sel = cfg.ui_lang == lang;
                if ui.selectable_label(sel, lang.label()).clicked() && !sel {
                    cfg.ui_lang = lang;
                    actions.lang_changed = true;
                    actions.config_dirty = true;
                }
            }
        });

        ui.add_space(4.0);
        // 黑白背景主题切换
        ui.horizontal(|ui| {
            ui.label(
                egui::RichText::new(t.theme_label)
                    .size(11.5)
                    .color(pal.muted),
            );
            for theme in UiTheme::ALL {
                let lbl = match theme {
                    UiTheme::Dark => t.theme_dark,
                    UiTheme::Light => t.theme_light,
                };
                let sel = cfg.ui_theme == theme;
                if ui.selectable_label(sel, lbl).clicked() && !sel {
                    cfg.ui_theme = theme;
                    actions.theme_changed = true;
                    actions.config_dirty = true;
                }
            }
        });

        ui.add_space(4.0);
        // 节能帧率
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new(t.fps_label).size(11.5).color(pal.muted));
            for fps in [15u32, 30, 60] {
                if ui
                    .selectable_label(cfg.target_fps == fps, format!("{fps} FPS"))
                    .clicked()
                {
                    cfg.target_fps = fps;
                    actions.config_dirty = true;
                }
            }
        });

        ui.add_space(4.0);
        if ui
            .checkbox(&mut cfg.auto_pause_fullscreen, t.auto_pause_fs)
            .changed()
        {
            actions.config_dirty = true;
        }

        ui.add_space(8.0);
        ui.separator();
        ui.add_space(4.0);

        ui.horizontal(|ui| {
            ui.label(
                egui::RichText::new(format!(
                    "{} ({} / {} / {})",
                    t.assets_status,
                    catalog.characters.len(),
                    catalog.sequences.len(),
                    catalog.sounds.len()
                ))
                .size(11.0)
                .color(pal.muted),
            );
            if !cfg.asset_folders.is_empty() {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.small_button(t.wp_refresh).clicked() {
                        actions.refresh_asset_catalog = true;
                    }
                });
            }
        });
        if cfg.asset_folders.is_empty() {
            ui.label(
                egui::RichText::new(t.assets_empty_hint)
                    .size(10.5)
                    .color(pal.muted),
            );
        } else {
            for (i, dir) in cfg.asset_folders.iter().enumerate() {
                let short = dir.file_name().and_then(|s| s.to_str()).unwrap_or("Assets");
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new(short).size(11.0).color(pal.text))
                        .on_hover_text(dir.to_string_lossy());
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.small_button("×").clicked() {
                            actions.remove_asset_folder = Some(i);
                        }
                    });
                });
            }
        }
    });

    ui.add_space(8.0);
    ui.horizontal(|ui| {
        ui.label(
            egui::RichText::new(t.footer_hint)
                .size(10.5)
                .color(pal.muted),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.small_button(t.quit).clicked() {
                actions.quit_app = true;
            }
        });
    });
}

struct Palette {
    bg: egui::Color32,
    card_bg: egui::Color32,
    card_stroke: egui::Color32,
    title: egui::Color32,
    text: egui::Color32,
    muted: egui::Color32,
    accent_blue: egui::Color32,
    accent_green: egui::Color32,
    accent_warm: egui::Color32,
    primary_btn_bg: egui::Color32,
    primary_btn_fg: egui::Color32,
    toast_bg: egui::Color32,
    toast_border: egui::Color32,
    toast_fg: egui::Color32,
    err_toast_bg: egui::Color32,
    err_toast_border: egui::Color32,
    err_toast_fg: egui::Color32,
}

impl Palette {
    fn for_theme(theme: UiTheme) -> Self {
        match theme {
            UiTheme::Dark => Self {
                bg: egui::Color32::from_rgb(24, 26, 32),
                card_bg: egui::Color32::from_rgb(33, 36, 44),
                card_stroke: egui::Color32::from_rgb(52, 57, 70),
                title: egui::Color32::from_rgb(240, 245, 255),
                text: egui::Color32::from_rgb(215, 224, 236),
                muted: egui::Color32::from_rgb(138, 154, 178),
                accent_blue: egui::Color32::from_rgb(112, 206, 255),
                accent_green: egui::Color32::from_rgb(130, 224, 190),
                accent_warm: egui::Color32::from_rgb(255, 192, 125),
                primary_btn_bg: egui::Color32::from_rgb(0, 120, 212),
                primary_btn_fg: egui::Color32::WHITE,
                toast_bg: egui::Color32::from_rgb(26, 46, 40),
                toast_border: egui::Color32::from_rgb(56, 118, 92),
                toast_fg: egui::Color32::from_rgb(150, 236, 188),
                err_toast_bg: egui::Color32::from_rgb(58, 28, 32),
                err_toast_border: egui::Color32::from_rgb(165, 68, 76),
                err_toast_fg: egui::Color32::from_rgb(255, 176, 180),
            },
            UiTheme::Light => Self {
                bg: egui::Color32::from_rgb(245, 247, 250),
                card_bg: egui::Color32::from_rgb(255, 255, 255),
                card_stroke: egui::Color32::from_rgb(218, 224, 234),
                title: egui::Color32::from_rgb(24, 30, 42),
                text: egui::Color32::from_rgb(42, 48, 60),
                muted: egui::Color32::from_rgb(100, 112, 130),
                accent_blue: egui::Color32::from_rgb(0, 108, 195),
                accent_green: egui::Color32::from_rgb(18, 135, 92),
                accent_warm: egui::Color32::from_rgb(192, 102, 18),
                primary_btn_bg: egui::Color32::from_rgb(0, 120, 212),
                primary_btn_fg: egui::Color32::WHITE,
                toast_bg: egui::Color32::from_rgb(232, 246, 239),
                toast_border: egui::Color32::from_rgb(122, 194, 158),
                toast_fg: egui::Color32::from_rgb(22, 102, 66),
                err_toast_bg: egui::Color32::from_rgb(253, 236, 238),
                err_toast_border: egui::Color32::from_rgb(218, 124, 132),
                err_toast_fg: egui::Color32::from_rgb(164, 32, 44),
            },
        }
    }
}

fn card_frame(pal: &Palette) -> egui::Frame {
    egui::Frame::new()
        .fill(pal.card_bg)
        .stroke(egui::Stroke::new(1.0, pal.card_stroke))
        .corner_radius(10.0)
        .inner_margin(egui::Margin::same(10))
}

/// 应用深色/浅色主题至 egui 控件视觉系统。
fn apply_egui_theme(ctx: &egui::Context, theme: UiTheme) {
    let pal = Palette::for_theme(theme);
    let mut visuals = match theme {
        UiTheme::Dark => egui::Visuals::dark(),
        UiTheme::Light => egui::Visuals::light(),
    };
    visuals.window_corner_radius = egui::CornerRadius::same(10);
    visuals.widgets.inactive.corner_radius = egui::CornerRadius::same(6);
    visuals.widgets.hovered.corner_radius = egui::CornerRadius::same(6);
    visuals.widgets.active.corner_radius = egui::CornerRadius::same(6);
    visuals.selection.bg_fill = pal.primary_btn_bg;
    ctx.set_visuals(visuals);
}

/// 将后台预读的 Windows 中日文字体注入 egui 字体表，确保中英日三语零乱码且首帧无方块闪烁。
fn configure_cjk_fonts(ctx: &egui::Context, preloaded: PreloadedFonts) {
    let mut fonts = egui::FontDefinitions::default();
    if let Some(bytes) = preloaded.zh {
        fonts.font_data.insert(
            "cjk_zh".to_owned(),
            Arc::new(egui::FontData::from_owned(bytes)),
        );
        fonts
            .families
            .entry(egui::FontFamily::Proportional)
            .or_default()
            .insert(0, "cjk_zh".to_owned());
        fonts
            .families
            .entry(egui::FontFamily::Monospace)
            .or_default()
            .push("cjk_zh".to_owned());
    }

    if let Some(bytes) = preloaded.ja {
        fonts.font_data.insert(
            "cjk_ja".to_owned(),
            Arc::new(egui::FontData::from_owned(bytes)),
        );
        let fam = fonts
            .families
            .entry(egui::FontFamily::Proportional)
            .or_default();
        let idx = 1.min(fam.len());
        fam.insert(idx, "cjk_ja".to_owned());
    }

    ctx.set_fonts(fonts);
}
