//! Bing Wallpaper 风格紧凑系统托盘控制面板（`egui` + `wgpu`）。
//! 分为三大功能卡片：
//! 1. 壁纸与海量图库轮播（缩略图预览、上下张/随机、轮播间隔、5 种适配模式、图源管理）；
//! 2. 舞曲音乐与整曲编舞（`.dsq` 搜索切歌、外部导入、本地音乐覆盖、自动连播、音量/静音与进度条）；
//! 3. 桌面 3D 人偶与单段动作（显示/暂停/穿透/置顶、人偶与单段动作筛选、缩放/透明度/旋转/帧率节能）。

use crate::dcomp::trim_working_set;
use crate::renderer::GpuContext;
use crate::state::{AppConfig, AssetCatalog};
use crate::wallpaper::WallpaperFit;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use winit::event::WindowEvent;
use winit::window::Window;

/// 单帧 UI 渲染期间收集的用户交互动作，交由主应用层统一执行。
#[derive(Debug, Default)]
pub struct PanelActions {
    pub close_panel: bool,
    pub import_wallpaper_files: bool,
    pub import_wallpaper_folder: bool,
    pub clear_wallpaper_sources: bool,
    pub remove_wallpaper_folder: Option<usize>,
    pub refresh_wallpaper_library: bool,
    pub wp_prev: bool,
    pub wp_next: bool,
    pub wp_random: bool,
    pub apply_wallpaper_path: Option<PathBuf>,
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
    pub clip_changed: bool,
    pub style_changed: bool,
    pub scale_changed: bool,
    pub center_dancer: bool,
    pub config_dirty: bool,
    pub quit_app: bool,
}

/// 控制面板顶部与卡片展示所需的只读运行状态遥测快照。
pub struct PanelTelemetry {
    pub clip_count: u32,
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
}

/// 系统托盘弹出控制面板实例（持有独立的 `wgpu::Surface` 与 `egui` 上下文）。
pub struct TrayPanel {
    pub window: Arc<Window>,
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    egui_ctx: egui::Context,
    egui_state: egui_winit::State,
    egui_renderer: egui_wgpu::Renderer,
    wp_preview_path: Option<PathBuf>,
    wp_preview_tex: Option<egui::TextureHandle>,
    char_filter: String,
    motion_filter: String,
    seq_filter: String,
    pub status_toast: Option<String>,
}

const INTERVAL_PRESETS: &[(u64, &str)] = &[
    (15, "15秒"),
    (30, "30秒"),
    (60, "1分"),
    (300, "5分"),
    (900, "15分"),
    (1800, "30分"),
    (3600, "1小时"),
];

impl TrayPanel {
    pub fn new(gpu: &GpuContext, window: Arc<Window>) -> Result<Self, String> {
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
            .unwrap_or(caps.formats[0]);

        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format,
            width: size.width.max(1),
            height: size.height.max(1),
            present_mode: wgpu::PresentMode::Fifo,
            alpha_mode: caps.alpha_modes[0],
            view_formats: vec![],
            desired_maximum_frame_latency: 2,
        };
        surface.configure(&gpu.device, &config);

        let egui_ctx = egui::Context::default();
        configure_chinese_fonts(&egui_ctx);
        configure_bing_dark_theme(&egui_ctx);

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
            wp_preview_path: None,
            wp_preview_tex: None,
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

    /// 按需生成当前壁纸的 420×236 缩略图纹理；解码完毕立即释放原图并回收工作集内存，
    /// 防止浏览 8K/12K 高分辨率壁纸时进程内存虚高。
    fn ensure_wallpaper_preview(&mut self, path: Option<&Path>) {
        let Some(p) = path else {
            self.wp_preview_path = None;
            self.wp_preview_tex = None;
            return;
        };
        if self.wp_preview_path.as_deref() == Some(p) {
            return;
        }
        self.wp_preview_path = Some(p.to_path_buf());
        self.wp_preview_tex = None;

        if let Ok(img) = image::open(p) {
            let thumb = img.thumbnail(420, 236).to_rgba8();
            drop(img);
            let (w, h) = thumb.dimensions();
            let color_img =
                egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], thumb.as_raw());
            let handle =
                self.egui_ctx
                    .load_texture("wp_preview", color_img, egui::TextureOptions::LINEAR);
            self.wp_preview_tex = Some(handle);
            trim_working_set();
        }
    }

    pub fn render(
        &mut self,
        gpu: &GpuContext,
        cfg: &mut AppConfig,
        catalog: &AssetCatalog,
        tel: &PanelTelemetry,
    ) -> PanelActions {
        self.ensure_wallpaper_preview(cfg.current_wallpaper.as_deref());

        let mut actions = PanelActions::default();
        let raw_input = self.egui_state.take_egui_input(&self.window);
        let wp_tex = self.wp_preview_tex.clone();
        let toast = self.status_toast.clone();

        let full_output = self.egui_ctx.run(raw_input, |ctx| {
            egui::CentralPanel::default()
                .frame(
                    egui::Frame::new()
                        .fill(egui::Color32::from_rgb(24, 26, 32))
                        .inner_margin(egui::Margin::same(12)),
                )
                .show(ctx, |ui| {
                    // ================= 顶部标题栏与运行状态 =================
                    ui.horizontal(|ui| {
                        ui.label(
                            egui::RichText::new("Xiaoru Dynamic Tools")
                                .size(15.0)
                                .strong()
                                .color(egui::Color32::from_rgb(240, 245, 255)),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui
                                .small_button("缩回托盘")
                                .on_hover_text("隐藏面板到托盘 (单击/双击托盘随时打开)")
                                .clicked()
                            {
                                actions.close_panel = true;
                            }
                        });
                    });
                    ui.label(
                        egui::RichText::new(format!(
                            "Xiaoru Desktop Dynamic Tools · {:.0} MB · {:.0} FPS{}",
                            tel.mem_mb,
                            tel.effective_fps,
                            if tel.auto_paused { " (全屏节能暂停)" } else { "" }
                        ))
                        .size(10.5)
                        .color(egui::Color32::from_rgb(138, 154, 178)),
                    );

                    // 顶部常驻状态提示条（不随滚动条隐藏，确保导入/切换结果第一时间可见）
                    if let Some(msg) = &toast {
                        ui.add_space(4.0);
                        egui::Frame::new()
                            .fill(egui::Color32::from_rgb(26, 46, 40))
                            .stroke(egui::Stroke::new(1.0, egui::Color32::from_rgb(56, 118, 92)))
                            .corner_radius(6.0)
                            .inner_margin(egui::Margin::symmetric(8, 4))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.label(
                                    egui::RichText::new(msg)
                                        .size(11.0)
                                        .color(egui::Color32::from_rgb(150, 236, 188)),
                                );
                            });
                    }

                    ui.add_space(6.0);

                    egui::ScrollArea::vertical()
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            // ================= CARD 1: WALLPAPER & SLIDESHOW =================
                            card_frame().show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.label(
                                        egui::RichText::new("壁纸与海量图库轮播")
                                            .size(13.5)
                                            .strong()
                                            .color(egui::Color32::from_rgb(112, 206, 255)),
                                    );
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            if ui
                                                .add(
                                                    egui::Button::new(
                                                        egui::RichText::new("添加文件夹")
                                                            .color(egui::Color32::WHITE)
                                                            .size(11.5),
                                                    )
                                                    .fill(egui::Color32::from_rgb(0, 120, 212))
                                                    .corner_radius(6.0),
                                                )
                                                .on_hover_text("递归扫描整个文件夹内所有图片(支持数万张)")
                                                .clicked()
                                            {
                                                actions.import_wallpaper_folder = true;
                                            }
                                            if ui
                                                .small_button("导入多图")
                                                .on_hover_text("选择一张或多张壁纸图片")
                                                .clicked()
                                            {
                                                actions.import_wallpaper_files = true;
                                            }
                                        },
                                    );
                                });

                                ui.add_space(6.0);

                                let avail_w = ui.available_width();
                                let preview_h = (avail_w * 9.0 / 16.0).min(126.0);
                                let (rect, _resp) = ui.allocate_exact_size(
                                    egui::vec2(avail_w, preview_h),
                                    egui::Sense::hover(),
                                );
                                ui.painter().rect_filled(
                                    rect,
                                    8.0,
                                    egui::Color32::from_rgb(16, 18, 22),
                                );
                                if let Some(tex) = &wp_tex {
                                    ui.painter().image(
                                        tex.id(),
                                        rect,
                                        egui::Rect::from_min_max(
                                            egui::pos2(0.0, 0.0),
                                            egui::pos2(1.0, 1.0),
                                        ),
                                        egui::Color32::WHITE,
                                    );
                                } else {
                                    ui.painter().text(
                                        rect.center(),
                                        egui::Align2::CENTER_CENTER,
                                        "点击右上角「添加文件夹」或「导入多图」",
                                        egui::FontId::proportional(12.0),
                                        egui::Color32::from_rgb(130, 140, 155),
                                    );
                                }

                                ui.add_space(5.0);

                                ui.horizontal(|ui| {
                                    let has_list = tel.playlist_total > 0;
                                    if ui
                                        .add_enabled(has_list, egui::Button::new("◀ 上一张").small())
                                        .clicked()
                                    {
                                        actions.wp_prev = true;
                                    }
                                    if ui
                                        .add_enabled(has_list, egui::Button::new("下一张 ▶").small())
                                        .clicked()
                                    {
                                        actions.wp_next = true;
                                    }
                                    if ui
                                        .add_enabled(has_list, egui::Button::new("随机").small())
                                        .clicked()
                                    {
                                        actions.wp_random = true;
                                    }
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            let badge = if tel.scanning_wallpapers {
                                                "扫描图库中...".to_string()
                                            } else if tel.playlist_total > 0 {
                                                format!(
                                                    "{} / {} 张",
                                                    tel.playlist_pos, tel.playlist_total
                                                )
                                            } else {
                                                "图库 0 张".to_string()
                                            };
                                            ui.label(
                                                egui::RichText::new(badge)
                                                    .size(11.0)
                                                    .color(egui::Color32::from_rgb(160, 195, 230)),
                                            );
                                        },
                                    );
                                });

                                ui.add_space(4.0);
                                ui.horizontal(|ui| {
                                    if ui
                                        .checkbox(&mut cfg.slideshow_enabled, "开启自动轮播")
                                        .changed()
                                    {
                                        actions.slideshow_changed = true;
                                        actions.config_dirty = true;
                                    }
                                    if ui
                                        .checkbox(&mut cfg.slideshow_shuffle, "随机顺序")
                                        .changed()
                                    {
                                        actions.slideshow_changed = true;
                                        actions.config_dirty = true;
                                    }
                                    if let Some(secs) = tel.next_slide_secs {
                                        ui.with_layout(
                                            egui::Layout::right_to_left(egui::Align::Center),
                                            |ui| {
                                                ui.label(
                                                    egui::RichText::new(format!(
                                                        "下次 {:02}:{:02}",
                                                        secs / 60,
                                                        secs % 60
                                                    ))
                                                    .size(10.5)
                                                    .color(egui::Color32::from_rgb(135, 190, 165)),
                                                );
                                            },
                                        );
                                    }
                                });

                                ui.horizontal_wrapped(|ui| {
                                    ui.label(
                                        egui::RichText::new("间隔:")
                                            .size(11.5)
                                            .color(egui::Color32::from_rgb(165, 175, 190)),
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

                                ui.horizontal_wrapped(|ui| {
                                    ui.label(
                                        egui::RichText::new("适配:")
                                            .size(11.5)
                                            .color(egui::Color32::from_rgb(165, 175, 190)),
                                    );
                                    for fit in WallpaperFit::ALL {
                                        let sel = cfg.wallpaper_fit == fit;
                                        if ui.selectable_label(sel, fit.label()).clicked() && !sel {
                                            cfg.wallpaper_fit = fit;
                                            actions.wallpaper_fit_changed = true;
                                            actions.config_dirty = true;
                                        }
                                    }
                                });

                                if !cfg.wallpaper_folders.is_empty()
                                    || !cfg.wallpaper_files.is_empty()
                                {
                                    ui.add_space(3.0);
                                    ui.horizontal(|ui| {
                                        ui.label(
                                            egui::RichText::new(format!(
                                                "图源：{} 目录 / {} 单图",
                                                cfg.wallpaper_folders.len(),
                                                cfg.wallpaper_files.len()
                                            ))
                                            .size(11.0)
                                            .color(egui::Color32::from_rgb(150, 160, 175)),
                                        );
                                        ui.with_layout(
                                            egui::Layout::right_to_left(egui::Align::Center),
                                            |ui| {
                                                if ui.small_button("清空").clicked() {
                                                    actions.clear_wallpaper_sources = true;
                                                }
                                                if ui.small_button("刷新").clicked() {
                                                    actions.refresh_wallpaper_library = true;
                                                }
                                            },
                                        );
                                    });
                                    for (i, dir) in cfg.wallpaper_folders.iter().enumerate() {
                                        let short = dir
                                            .file_name()
                                            .and_then(|s| s.to_str())
                                            .unwrap_or("文件夹");
                                        ui.horizontal(|ui| {
                                            ui.label(
                                                egui::RichText::new(format!("目录: {short}"))
                                                    .size(10.5)
                                                    .color(egui::Color32::from_rgb(145, 170, 195)),
                                            )
                                            .on_hover_text(dir.to_string_lossy());
                                            ui.with_layout(
                                                egui::Layout::right_to_left(egui::Align::Center),
                                                |ui| {
                                                    if ui.small_button("×").clicked() {
                                                        actions.remove_wallpaper_folder = Some(i);
                                                    }
                                                },
                                            );
                                        });
                                    }
                                }

                                if cfg.wallpaper_history.len() > 1 {
                                    ui.add_space(3.0);
                                    ui.horizontal_wrapped(|ui| {
                                        ui.label(
                                            egui::RichText::new("最近:")
                                                .size(10.5)
                                                .color(egui::Color32::from_rgb(140, 150, 165)),
                                        );
                                        for p in cfg.wallpaper_history.iter().take(4) {
                                            let short = p
                                                .file_stem()
                                                .and_then(|s| s.to_str())
                                                .unwrap_or("壁纸");
                                            let label: String = short.chars().take(10).collect();
                                            if ui
                                                .small_button(label)
                                                .on_hover_text(p.to_string_lossy())
                                                .clicked()
                                            {
                                                actions.apply_wallpaper_path = Some(p.clone());
                                            }
                                        }
                                    });
                                }
                            });

                            ui.add_space(8.0);

                            // ================= CARD 2: MUSIC & DSQ CHOREOGRAPHY =================
                            card_frame().show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.label(
                                        egui::RichText::new("舞曲音乐与整曲编舞 (.dsq)")
                                            .size(13.5)
                                            .strong()
                                            .color(egui::Color32::from_rgb(255, 188, 120)),
                                    );
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            if ui
                                                .small_button("导入本地音乐")
                                                .on_hover_text("选择本地 MP3/WAV/FLAC/OGG/EMP 歌曲")
                                                .clicked()
                                            {
                                                actions.import_custom_music = true;
                                            }
                                            if tel.active_track_name.is_some()
                                                && ui.small_button("停止").clicked()
                                            {
                                                actions.stop_music = true;
                                            }
                                        },
                                    );
                                });

                                ui.add_space(5.0);

                                // .dsq Dance Sequence selector (syncs music + choreography!)
                                ui.horizontal(|ui| {
                                    ui.label("舞曲:");
                                    let cur_seq = if tel.in_sequence_mode {
                                        cfg.selected_sequence
                                            .as_ref()
                                            .and_then(|p| p.file_stem())
                                            .and_then(|s| s.to_str())
                                            .unwrap_or("未选择")
                                    } else {
                                        "单段自由动作模式"
                                    };
                                    egui::ComboBox::from_id_salt("seq_combo")
                                        .selected_text(cur_seq)
                                        .width(160.0)
                                        .show_ui(ui, |ui| {
                                            ui.add(
                                                egui::TextEdit::singleline(&mut self.seq_filter)
                                                    .hint_text("搜索舞曲名称..."),
                                            );
                                            let flt = self.seq_filter.to_ascii_lowercase();
                                            for entry in &catalog.sequences {
                                                if !flt.is_empty()
                                                    && !entry
                                                        .name
                                                        .to_ascii_lowercase()
                                                        .contains(&flt)
                                                {
                                                    continue;
                                                }
                                                let sel = tel.in_sequence_mode
                                                    && cfg.selected_sequence.as_ref()
                                                        == Some(&entry.path);
                                                if ui.selectable_label(sel, &entry.name).clicked() {
                                                    actions.select_sequence =
                                                        Some(entry.path.clone());
                                                }
                                            }
                                        });
                                    if ui.button("导入 .dsq").clicked() {
                                        actions.import_sequence = true;
                                    }
                                });

                                ui.add_space(4.0);
                                ui.horizontal(|ui| {
                                    let has_seqs = !catalog.sequences.is_empty();
                                    if ui
                                        .add_enabled(has_seqs, egui::Button::new("◀ 上一曲").small())
                                        .clicked()
                                    {
                                        actions.seq_prev = true;
                                    }
                                    if ui
                                        .add_enabled(has_seqs, egui::Button::new("下一曲 ▶").small())
                                        .clicked()
                                    {
                                        actions.seq_next = true;
                                    }
                                    if ui
                                        .checkbox(&mut cfg.music_auto_next, "自动连播")
                                        .changed()
                                    {
                                        actions.config_dirty = true;
                                    }
                                    if ui.checkbox(&mut cfg.music_muted, "静音").changed() {
                                        actions.audio_changed = true;
                                        actions.config_dirty = true;
                                    }
                                });

                                ui.add_space(3.0);
                                if ui
                                    .add(
                                        egui::Slider::new(&mut cfg.music_volume, 0.0..=1.0)
                                            .text("音量")
                                            .custom_formatter(|v, _| {
                                                format!("{}%", (v * 100.0).round() as i32)
                                            }),
                                    )
                                    .changed()
                                {
                                    actions.audio_changed = true;
                                    actions.config_dirty = true;
                                }

                                // Live track & playback progress bar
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
                                    ui.add_space(3.0);
                                    ui.horizontal(|ui| {
                                        ui.label(
                                            egui::RichText::new(format!("正在播放: {track}"))
                                                .size(11.0)
                                                .color(egui::Color32::from_rgb(240, 210, 165)),
                                        );
                                        ui.with_layout(
                                            egui::Layout::right_to_left(egui::Align::Center),
                                            |ui| {
                                                ui.label(
                                                    egui::RichText::new(dur_text)
                                                        .size(10.5)
                                                        .color(egui::Color32::from_rgb(
                                                            160, 175, 195,
                                                        )),
                                                );
                                            },
                                        );
                                    });
                                    if let Some(d) = tel.audio_dur_secs
                                        && d > 0.5
                                    {
                                        let frac = (tel.audio_pos_secs / d).clamp(0.0, 1.0);
                                        ui.add(
                                            egui::ProgressBar::new(frac).desired_height(4.0),
                                        );
                                    }
                                }
                            });

                            ui.add_space(8.0);

                            // ================= CARD 3: DESKTOP DANCER =================
                            card_frame().show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.label(
                                        egui::RichText::new("桌面 3D 人偶与单段动作")
                                            .size(13.5)
                                            .strong()
                                            .color(egui::Color32::from_rgb(130, 224, 190)),
                                    );
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            if ui
                                                .small_button("关联资产目录")
                                                .on_hover_text("选择 importable_assets 目录一键索引全部人偶、舞曲和动作")
                                                .clicked()
                                            {
                                                actions.import_asset_folder = true;
                                            }
                                            if ui
                                                .small_button("居中人偶")
                                                .on_hover_text("把桌面人偶移到主屏幕正中央")
                                                .clicked()
                                            {
                                                actions.center_dancer = true;
                                            }
                                        },
                                    );
                                });

                                ui.add_space(5.0);

                                ui.horizontal_wrapped(|ui| {
                                    if ui.checkbox(&mut cfg.dancer_visible, "显示人偶").changed() {
                                        actions.style_changed = true;
                                        actions.config_dirty = true;
                                    }
                                    if ui.checkbox(&mut cfg.dancer_paused, "暂停").changed() {
                                        actions.audio_changed = true;
                                        actions.config_dirty = true;
                                    }
                                    if ui.checkbox(&mut cfg.click_through, "鼠标穿透").changed() {
                                        actions.style_changed = true;
                                        actions.config_dirty = true;
                                    }
                                    if ui.checkbox(&mut cfg.always_on_top, "置顶").changed() {
                                        actions.style_changed = true;
                                        actions.config_dirty = true;
                                    }
                                });

                                ui.add_space(5.0);

                                ui.horizontal(|ui| {
                                    ui.label("人偶:");
                                    let cur_char = cfg
                                        .selected_character
                                        .as_ref()
                                        .and_then(|p| p.file_stem())
                                        .and_then(|s| s.to_str())
                                        .unwrap_or("点击右侧导入人偶");
                                    egui::ComboBox::from_id_salt("char_combo")
                                        .selected_text(cur_char)
                                        .width(155.0)
                                        .show_ui(ui, |ui| {
                                            ui.add(
                                                egui::TextEdit::singleline(&mut self.char_filter)
                                                    .hint_text("筛选人偶名..."),
                                            );
                                            let flt = self.char_filter.to_ascii_lowercase();
                                            for entry in &catalog.characters {
                                                if !flt.is_empty()
                                                    && !entry
                                                        .name
                                                        .to_ascii_lowercase()
                                                        .contains(&flt)
                                                {
                                                    continue;
                                                }
                                                let sel = cfg.selected_character.as_ref()
                                                    == Some(&entry.path);
                                                if ui.selectable_label(sel, &entry.name).clicked() {
                                                    actions.select_character =
                                                        Some(entry.path.clone());
                                                }
                                            }
                                        });
                                    if ui.button("导入 .dcz").clicked() {
                                        actions.import_character = true;
                                    }
                                });

                                ui.add_space(4.0);

                                ui.horizontal(|ui| {
                                    ui.label("单动:");
                                    let cur_mot = if tel.in_sequence_mode {
                                        "跟随 .dsq 舞曲编排"
                                    } else {
                                        cfg.selected_motion
                                            .as_ref()
                                            .and_then(|p| p.file_stem())
                                            .and_then(|s| s.to_str())
                                            .unwrap_or("静止姿态")
                                    };
                                    egui::ComboBox::from_id_salt("motion_combo")
                                        .selected_text(cur_mot)
                                        .width(155.0)
                                        .show_ui(ui, |ui| {
                                            ui.add(
                                                egui::TextEdit::singleline(&mut self.motion_filter)
                                                    .hint_text("筛选动作库..."),
                                            );
                                            let flt = self.motion_filter.to_ascii_lowercase();
                                            for entry in &catalog.motions {
                                                if !flt.is_empty()
                                                    && !entry
                                                        .name
                                                        .to_ascii_lowercase()
                                                        .contains(&flt)
                                                {
                                                    continue;
                                                }
                                                let sel = !tel.in_sequence_mode
                                                    && cfg.selected_motion.as_ref()
                                                        == Some(&entry.path);
                                                if ui.selectable_label(sel, &entry.name).clicked() {
                                                    actions.select_motion =
                                                        Some(entry.path.clone());
                                                }
                                            }
                                        });
                                    if ui.button("导入 .dmp").clicked() {
                                        actions.import_motion = true;
                                    }
                                });

                                if !tel.in_sequence_mode && tel.clip_count > 1 {
                                    ui.horizontal(|ui| {
                                        ui.label(format!("动作段 (共 {} 段):", tel.clip_count));
                                        if ui
                                            .add(egui::Slider::new(
                                                &mut cfg.selected_clip_idx,
                                                0..=(tel.clip_count - 1),
                                            ))
                                            .changed()
                                        {
                                            actions.clip_changed = true;
                                            actions.config_dirty = true;
                                        }
                                    });
                                }

                                ui.add_space(5.0);
                                if ui
                                    .add(
                                        egui::Slider::new(&mut cfg.dancer_scale, 0.5..=2.0)
                                            .text("缩放"),
                                    )
                                    .changed()
                                {
                                    actions.scale_changed = true;
                                    actions.config_dirty = true;
                                }
                                if ui
                                    .add(
                                        egui::Slider::new(&mut cfg.dancer_opacity, 0.25..=1.0)
                                            .text("透明度"),
                                    )
                                    .changed()
                                {
                                    actions.config_dirty = true;
                                }
                                if ui
                                    .add(
                                        egui::Slider::new(&mut cfg.dancer_yaw_deg, -180.0..=180.0)
                                            .text("旋转角度"),
                                    )
                                    .changed()
                                {
                                    actions.config_dirty = true;
                                }
                                if !tel.in_sequence_mode
                                    && ui
                                        .add(
                                            egui::Slider::new(&mut cfg.speed_multiplier, 0.25..=2.0)
                                                .text("舞速倍率"),
                                        )
                                        .changed()
                                {
                                    actions.config_dirty = true;
                                }

                                ui.add_space(4.0);
                                ui.horizontal(|ui| {
                                    ui.label("节能帧率:");
                                    for fps in [15u32, 30, 60] {
                                        if ui
                                            .selectable_label(
                                                cfg.target_fps == fps,
                                                format!("{fps} FPS"),
                                            )
                                            .clicked()
                                        {
                                            cfg.target_fps = fps;
                                            actions.config_dirty = true;
                                        }
                                    }
                                });
                                if ui
                                    .checkbox(
                                        &mut cfg.auto_pause_fullscreen,
                                        "全屏游戏/视频时自动暂停人偶与音乐",
                                    )
                                    .changed()
                                {
                                    actions.config_dirty = true;
                                }

                                // 资产目录索引状态与目录列表（清晰展示当前已关联目录与索引数量）
                                ui.add_space(4.0);
                                ui.horizontal(|ui| {
                                    let idx_text = if catalog.characters.is_empty()
                                        && catalog.sequences.is_empty()
                                        && catalog.motions.is_empty()
                                    {
                                        "未索引资产：请点击上方「关联资产目录」".to_string()
                                    } else {
                                        format!(
                                            "资产库：{} 人偶 / {} 舞曲 / {} 动作 / {} 音频",
                                            catalog.characters.len(),
                                            catalog.sequences.len(),
                                            catalog.motions.len(),
                                            catalog.sounds.len()
                                        )
                                    };
                                    let color = if catalog.characters.is_empty() {
                                        egui::Color32::from_rgb(240, 185, 110)
                                    } else {
                                        egui::Color32::from_rgb(145, 180, 205)
                                    };
                                    ui.label(egui::RichText::new(idx_text).size(10.5).color(color));
                                    if !cfg.asset_folders.is_empty() {
                                        ui.with_layout(
                                            egui::Layout::right_to_left(egui::Align::Center),
                                            |ui| {
                                                if ui.small_button("刷新").clicked() {
                                                    actions.refresh_asset_catalog = true;
                                                }
                                            },
                                        );
                                    }
                                });
                                for (i, dir) in cfg.asset_folders.iter().enumerate() {
                                    let short = dir
                                        .file_name()
                                        .and_then(|s| s.to_str())
                                        .unwrap_or("资产目录");
                                    ui.horizontal(|ui| {
                                        ui.label(
                                            egui::RichText::new(format!("资产目录: {short}"))
                                                .size(10.5)
                                                .color(egui::Color32::from_rgb(140, 175, 195)),
                                        )
                                        .on_hover_text(dir.to_string_lossy());
                                        ui.with_layout(
                                            egui::Layout::right_to_left(egui::Align::Center),
                                            |ui| {
                                                if ui.small_button("×").clicked() {
                                                    actions.remove_asset_folder = Some(i);
                                                }
                                            },
                                        );
                                    });
                                }
                            });

                            ui.add_space(6.0);
                            ui.horizontal(|ui| {
                                ui.label(
                                    egui::RichText::new("左键拖动人偶 · 滚轮缩放 · 双击托盘设置")
                                        .size(10.5)
                                        .color(egui::Color32::from_rgb(120, 130, 145)),
                                );
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if ui.small_button("退出").clicked() {
                                            actions.quit_app = true;
                                        }
                                    },
                                );
                            });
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

        {
            let rp = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("panel-pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color {
                            r: 0.094,
                            g: 0.102,
                            b: 0.125,
                            a: 1.0,
                        }),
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

/// 统一深色圆角卡片容器样式。
fn card_frame() -> egui::Frame {
    egui::Frame::new()
        .fill(egui::Color32::from_rgb(33, 36, 44))
        .stroke(egui::Stroke::new(1.0, egui::Color32::from_rgb(52, 57, 70)))
        .corner_radius(10.0)
        .inner_margin(egui::Margin::same(10))
}

/// 配置类 Windows 11 深色主题与微软蓝高亮配色。
fn configure_bing_dark_theme(ctx: &egui::Context) {
    let mut visuals = egui::Visuals::dark();
    visuals.window_corner_radius = egui::CornerRadius::same(10);
    visuals.widgets.inactive.corner_radius = egui::CornerRadius::same(6);
    visuals.widgets.hovered.corner_radius = egui::CornerRadius::same(6);
    visuals.widgets.active.corner_radius = egui::CornerRadius::same(6);
    visuals.selection.bg_fill = egui::Color32::from_rgb(0, 120, 212);
    ctx.set_visuals(visuals);
}

/// 加载 Windows 系统内置中文字体（优先微软雅黑），避免中文界面出现方块乱码。
fn configure_chinese_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    let candidates = [
        r"C:\Windows\Fonts\msyh.ttc",
        r"C:\Windows\Fonts\msyh.ttf",
        r"C:\Windows\Fonts\simhei.ttf",
        r"C:\Windows\Fonts\simsun.ttc",
    ];
    for path in candidates {
        if let Ok(bytes) = std::fs::read(path) {
            fonts.font_data.insert(
                "msyh".to_owned(),
                Arc::new(egui::FontData::from_owned(bytes)),
            );
            fonts
                .families
                .entry(egui::FontFamily::Proportional)
                .or_default()
                .insert(0, "msyh".to_owned());
            fonts
                .families
                .entry(egui::FontFamily::Monospace)
                .or_default()
                .push("msyh".to_owned());
            break;
        }
    }
    ctx.set_fonts(fonts);
}
