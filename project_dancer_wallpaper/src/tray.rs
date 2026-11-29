//! Windows 系统托盘图标与右键快捷菜单控制器。
//! 负责创建常驻托盘图标（左键单击/双击开关控制面板，右键弹出快捷菜单），
//! 并将托盘事件异步转发至主事件循环。

use std::path::PathBuf;
use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuId, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};
use winit::event_loop::EventLoopProxy;

/// 发送给主事件循环的自定义应用事件。
#[derive(Debug, Clone)]
pub enum UserEvent {
    TogglePanel,
    ImportWallpaperFiles,
    ImportWallpaperFolder,
    WallpaperNext,
    WallpaperPrev,
    ToggleSlideshow,
    WallpaperLibraryScanned(Vec<PathBuf>),
    ImportCharacter,
    ImportMotion,
    ImportSequence,
    ImportCustomMusic,
    SequenceNext,
    ToggleMute,
    ImportAssetFolder,
    ToggleVisible,
    TogglePause,
    ToggleClickThrough,
    ToggleTopMost,
    /// 后台文件/文件夹对话框返回结果（避免在 winit RedrawRequested 中同步阻塞导致对话框卡死或被置顶遮挡）
    DialogPickedWallpaperFiles(Vec<PathBuf>),
    DialogPickedWallpaperFolder(PathBuf),
    DialogPickedCharacter(PathBuf),
    DialogPickedMotion(PathBuf),
    DialogPickedSequence(PathBuf),
    DialogPickedCustomMusic(PathBuf),
    DialogPickedAssetFolder(PathBuf),
    DialogCancelled,
    Quit,
}

/// 系统托盘生命周期与复选菜单状态同步器。
pub struct TrayController {
    _tray: TrayIcon,
    pub item_slideshow: CheckMenuItem,
    pub item_muted: CheckMenuItem,
    pub item_visible: CheckMenuItem,
    pub item_paused: CheckMenuItem,
    pub item_click_through: CheckMenuItem,
    pub item_topmost: CheckMenuItem,
}

impl TrayController {
    /// 初始化系统托盘图标、构建中文右键菜单并注册点击/菜单事件回调。
    pub fn new(
        proxy: EventLoopProxy<UserEvent>,
        slideshow: bool,
        muted: bool,
        visible: bool,
        paused: bool,
        click_through: bool,
        topmost: bool,
    ) -> Result<Self, String> {
        let menu = Menu::new();

        let id_open = MenuId::new("open_panel");
        let id_wp_next = MenuId::new("wp_next");
        let id_wp_prev = MenuId::new("wp_prev");
        let id_slideshow = MenuId::new("toggle_slideshow");
        let id_wp_files = MenuId::new("import_wp_files");
        let id_wp_folder = MenuId::new("import_wp_folder");
        let id_seq_next = MenuId::new("seq_next");
        let id_mute = MenuId::new("toggle_mute");
        let id_import_seq = MenuId::new("import_seq");
        let id_import_music = MenuId::new("import_music");
        let id_char = MenuId::new("import_char");
        let id_mot = MenuId::new("import_mot");
        let id_asset_dir = MenuId::new("import_asset_dir");
        let id_vis = MenuId::new("toggle_vis");
        let id_pause = MenuId::new("toggle_pause");
        let id_ct = MenuId::new("toggle_ct");
        let id_top = MenuId::new("toggle_top");
        let id_quit = MenuId::new("quit");

        let item_open =
            MenuItem::with_id(id_open.clone(), "打开控制面板 (单击/双击托盘)", true, None);
        let item_wp_next = MenuItem::with_id(id_wp_next.clone(), "下一张壁纸", true, None);
        let item_wp_prev = MenuItem::with_id(id_wp_prev.clone(), "上一张壁纸", true, None);
        let item_slideshow =
            CheckMenuItem::with_id(id_slideshow.clone(), "开启壁纸轮播", true, slideshow, None);
        let item_wp_files = MenuItem::with_id(
            id_wp_files.clone(),
            "导入壁纸图片 (支持多选)...",
            true,
            None,
        );
        let item_wp_folder = MenuItem::with_id(
            id_wp_folder.clone(),
            "添加壁纸文件夹 (海量图库)...",
            true,
            None,
        );

        let item_seq_next = MenuItem::with_id(id_seq_next.clone(), "下一首舞曲 (.dsq)", true, None);
        let item_muted = CheckMenuItem::with_id(id_mute.clone(), "静音", true, muted, None);
        let item_import_seq =
            MenuItem::with_id(id_import_seq.clone(), "导入整曲舞蹈 (.dsq)...", true, None);
        let item_import_music = MenuItem::with_id(
            id_import_music.clone(),
            "导入本地音乐 (.mp3/.wav)...",
            true,
            None,
        );

        let item_char =
            MenuItem::with_id(id_char.clone(), "导入人偶/组合 (.dcz/.cfg)...", true, None);
        let item_mot = MenuItem::with_id(id_mot.clone(), "导入单段动作 (.dmp)...", true, None);
        let item_asset_dir =
            MenuItem::with_id(id_asset_dir.clone(), "关联人偶/舞曲资产目录...", true, None);

        let item_visible =
            CheckMenuItem::with_id(id_vis.clone(), "显示桌面人偶", true, visible, None);
        let item_paused =
            CheckMenuItem::with_id(id_pause.clone(), "暂停舞蹈与音乐", true, paused, None);
        let item_click_through =
            CheckMenuItem::with_id(id_ct.clone(), "鼠标穿透人偶", true, click_through, None);
        let item_topmost =
            CheckMenuItem::with_id(id_top.clone(), "人偶置顶显示", true, topmost, None);
        let item_quit = MenuItem::with_id(id_quit.clone(), "退出", true, None);

        menu.append_items(&[
            &item_open,
            &PredefinedMenuItem::separator(),
            &item_wp_next,
            &item_wp_prev,
            &item_slideshow,
            &item_wp_files,
            &item_wp_folder,
            &PredefinedMenuItem::separator(),
            &item_seq_next,
            &item_muted,
            &item_import_seq,
            &item_import_music,
            &PredefinedMenuItem::separator(),
            &item_char,
            &item_mot,
            &item_asset_dir,
            &PredefinedMenuItem::separator(),
            &item_visible,
            &item_paused,
            &item_click_through,
            &item_topmost,
            &PredefinedMenuItem::separator(),
            &item_quit,
        ])
        .map_err(|e| format!("构建托盘菜单失败: {e}"))?;

        let icon = build_tray_icon()?;
        let tray = TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_tooltip("Xiaoru Desktop Dynamic Tools — 单击/双击打开面板，右键设置")
            .with_icon(icon)
            .with_menu_on_left_click(false)
            .build()
            .map_err(|e| format!("创建系统托盘图标失败: {e}"))?;

        let p_tray = proxy.clone();
        TrayIconEvent::set_event_handler(Some(move |ev: TrayIconEvent| match ev {
            TrayIconEvent::DoubleClick {
                button: MouseButton::Left,
                ..
            }
            | TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } => {
                let _ = p_tray.send_event(UserEvent::TogglePanel);
            }
            _ => {}
        }));

        MenuEvent::set_event_handler(Some(move |ev: MenuEvent| {
            let msg = if ev.id == id_open {
                Some(UserEvent::TogglePanel)
            } else if ev.id == id_wp_next {
                Some(UserEvent::WallpaperNext)
            } else if ev.id == id_wp_prev {
                Some(UserEvent::WallpaperPrev)
            } else if ev.id == id_slideshow {
                Some(UserEvent::ToggleSlideshow)
            } else if ev.id == id_wp_files {
                Some(UserEvent::ImportWallpaperFiles)
            } else if ev.id == id_wp_folder {
                Some(UserEvent::ImportWallpaperFolder)
            } else if ev.id == id_seq_next {
                Some(UserEvent::SequenceNext)
            } else if ev.id == id_mute {
                Some(UserEvent::ToggleMute)
            } else if ev.id == id_import_seq {
                Some(UserEvent::ImportSequence)
            } else if ev.id == id_import_music {
                Some(UserEvent::ImportCustomMusic)
            } else if ev.id == id_char {
                Some(UserEvent::ImportCharacter)
            } else if ev.id == id_mot {
                Some(UserEvent::ImportMotion)
            } else if ev.id == id_asset_dir {
                Some(UserEvent::ImportAssetFolder)
            } else if ev.id == id_vis {
                Some(UserEvent::ToggleVisible)
            } else if ev.id == id_pause {
                Some(UserEvent::TogglePause)
            } else if ev.id == id_ct {
                Some(UserEvent::ToggleClickThrough)
            } else if ev.id == id_top {
                Some(UserEvent::ToggleTopMost)
            } else if ev.id == id_quit {
                Some(UserEvent::Quit)
            } else {
                None
            };
            if let Some(m) = msg {
                let _ = proxy.send_event(m);
            }
        }));

        Ok(Self {
            _tray: tray,
            item_slideshow,
            item_muted,
            item_visible,
            item_paused,
            item_click_through,
            item_topmost,
        })
    }

    /// 将当前应用开关状态同步回右键菜单复选框。
    pub fn sync_checks(
        &self,
        slideshow: bool,
        muted: bool,
        visible: bool,
        paused: bool,
        click_through: bool,
        topmost: bool,
    ) {
        self.item_slideshow.set_checked(slideshow);
        self.item_muted.set_checked(muted);
        self.item_visible.set_checked(visible);
        self.item_paused.set_checked(paused);
        self.item_click_through.set_checked(click_through);
        self.item_topmost.set_checked(topmost);
    }
}

/// 程序化生成 32×32 抗锯齿圆角渐变蓝舞者托盘图标（无需外部图标资源依赖）。
fn build_tray_icon() -> Result<Icon, String> {
    let size = 32usize;
    let mut rgba = vec![0u8; size * size * 4];
    for y in 0..size {
        for x in 0..size {
            let fx = (x as f32 + 0.5) / size as f32;
            let fy = (y as f32 + 0.5) / size as f32;
            let dx = (fx - 0.5).abs();
            let dy = (fy - 0.5).abs();
            let corner = 0.22;
            let qx = (dx - (0.46 - corner)).max(0.0);
            let qy = (dy - (0.46 - corner)).max(0.0);
            let dist = (qx * qx + qy * qy).sqrt() - corner;

            let idx = (y * size + x) * 4;
            if dist <= 0.02 {
                let edge_alpha = ((0.02 - dist) / 0.04).clamp(0.0, 1.0);
                let r = (18.0 + 28.0 * fx) as u8;
                let g = (140.0 + 70.0 * (1.0 - fy)) as u8;
                let b = (210.0 + 35.0 * fy) as u8;

                // 绘制居中的白色舞者剪影
                let head = ((fx - 0.5).powi(2) + (fy - 0.28).powi(2)).sqrt() < 0.095;
                let torso = dx < 0.075 && fy > 0.38 && fy < 0.64;
                let arms = (fy - 0.45 + 0.25 * (fx - 0.5).abs()).abs() < 0.045 && dx < 0.28;
                let leg_l =
                    ((fx - (0.5 - (fy - 0.62) * 0.55)).abs() < 0.048) && (0.60..0.85).contains(&fy);
                let leg_r =
                    ((fx - (0.5 + (fy - 0.62) * 0.55)).abs() < 0.048) && (0.60..0.85).contains(&fy);

                if head || torso || arms || leg_l || leg_r {
                    rgba[idx] = 250;
                    rgba[idx + 1] = 252;
                    rgba[idx + 2] = 255;
                    rgba[idx + 3] = (255.0 * edge_alpha) as u8;
                } else {
                    rgba[idx] = r;
                    rgba[idx + 1] = g;
                    rgba[idx + 2] = b;
                    rgba[idx + 3] = (255.0 * edge_alpha) as u8;
                }
            }
        }
    }
    Icon::from_rgba(rgba, size as u32, size as u32).map_err(|e| format!("生成托盘图标失败: {e}"))
}
