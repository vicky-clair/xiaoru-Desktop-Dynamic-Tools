//! 国际化（简体中文 / English / 日本語）与界面明暗主题配置模块。

use serde::{Deserialize, Serialize};

/// 界面显示语言。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum UiLang {
    #[default]
    Zh,
    En,
    Ja,
}

impl UiLang {
    pub const ALL: [Self; 3] = [Self::Zh, Self::En, Self::Ja];

    pub fn label(self) -> &'static str {
        match self {
            Self::Zh => "中文",
            Self::En => "English",
            Self::Ja => "日本語",
        }
    }
}

/// 界面配色主题（深色 / 浅色）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum UiTheme {
    #[default]
    Dark,
    Light,
}

impl UiTheme {
    pub const ALL: [Self; 2] = [Self::Dark, Self::Light];
}

/// 三语静态文案表（零堆分配，实时切换即时生效）。
pub struct Tr {
    pub hide_to_tray: &'static str,
    pub tab_wallpaper: &'static str,
    pub tab_dancer: &'static str,
    pub tab_settings: &'static str,
    pub auto_paused_tag: &'static str,

    // 壁纸页
    pub wp_title: &'static str,
    pub wp_add_folder: &'static str,
    pub wp_refresh: &'static str,
    pub wp_prev: &'static str,
    pub wp_next: &'static str,
    pub wp_random: &'static str,
    pub wp_scanning: &'static str,
    pub wp_count_fmt_prefix: &'static str,
    pub wp_count_fmt_suffix: &'static str,
    pub wp_auto_slide: &'static str,
    pub wp_shuffle: &'static str,
    pub wp_next_in: &'static str,
    pub wp_interval: &'static str,
    pub wp_fit: &'static str,
    pub wp_monitor_mode: &'static str,
    pub wp_folders_label: &'static str,
    pub wp_empty_hint: &'static str,
    pub wp_fit_fill: &'static str,
    pub wp_fit_fit: &'static str,
    pub wp_fit_stretch: &'static str,
    pub wp_fit_center: &'static str,
    pub wp_fit_span: &'static str,
    pub mon_same_all: &'static str,
    pub mon_per_monitor: &'static str,
    pub mon_span: &'static str,
    pub mon_primary_only: &'static str,

    // 人偶与音乐页
    pub music_title: &'static str,
    pub song_label: &'static str,
    pub search_song_hint: &'static str,
    pub import_dsq: &'static str,
    pub import_music: &'static str,
    pub stop_music: &'static str,
    pub prev_song: &'static str,
    pub next_song: &'static str,
    pub auto_next: &'static str,
    pub mute: &'static str,
    pub volume: &'static str,
    pub now_playing: &'static str,
    pub standalone_mode: &'static str,

    pub dancer_title: &'static str,
    pub link_assets: &'static str,
    pub center_dancer: &'static str,
    pub show_dancer: &'static str,
    pub pause_all: &'static str,
    pub click_through: &'static str,
    pub always_on_top: &'static str,
    pub character_label: &'static str,
    pub search_char_hint: &'static str,
    pub import_char: &'static str,
    pub motion_label: &'static str,
    pub search_motion_hint: &'static str,
    pub follow_dsq: &'static str,
    pub import_motion: &'static str,
    pub dancer_monitor: &'static str,
    pub scale: &'static str,
    pub opacity: &'static str,
    pub rotation: &'static str,

    // 设置页
    pub settings_title: &'static str,
    pub language_label: &'static str,
    pub theme_label: &'static str,
    pub theme_dark: &'static str,
    pub theme_light: &'static str,
    pub fps_label: &'static str,
    pub auto_pause_fs: &'static str,
    pub assets_status: &'static str,
    pub assets_empty_hint: &'static str,
    pub footer_hint: &'static str,
    pub quit: &'static str,

    // 系统托盘与右键菜单
    pub tray_tooltip: &'static str,
    pub tray_open_panel: &'static str,
    pub tray_wp_next: &'static str,
    pub tray_wp_prev: &'static str,
    pub tray_slideshow: &'static str,
    pub tray_wp_files: &'static str,
    pub tray_wp_folder: &'static str,
    pub tray_seq_next: &'static str,
    pub tray_muted: &'static str,
    pub tray_import_seq: &'static str,
    pub tray_import_music: &'static str,
    pub tray_import_char: &'static str,
    pub tray_import_mot: &'static str,
    pub tray_asset_dir: &'static str,
    pub tray_visible: &'static str,
    pub tray_paused: &'static str,
    pub tray_click_through: &'static str,
    pub tray_topmost: &'static str,
    pub tray_quit: &'static str,

    // 原生文件对话框
    pub dlg_wp_files_title: &'static str,
    pub dlg_wp_files_filter: &'static str,
    pub dlg_wp_folder_title: &'static str,
    pub dlg_char_title: &'static str,
    pub dlg_char_filter: &'static str,
    pub dlg_mot_title: &'static str,
    pub dlg_mot_filter: &'static str,
    pub dlg_seq_title: &'static str,
    pub dlg_seq_filter: &'static str,
    pub dlg_music_title: &'static str,
    pub dlg_music_filter: &'static str,
    pub dlg_asset_dir_title: &'static str,

    // 静态提示条文案
    pub toast_wp_empty: &'static str,
    pub toast_wp_scanning: &'static str,
    pub toast_wp_rescanning: &'static str,
    pub toast_no_dsq: &'static str,
    pub toast_music_stopped: &'static str,
    pub toast_no_audio_tag: &'static str,
}

pub fn tr(lang: UiLang) -> &'static Tr {
    match lang {
        UiLang::Zh => &TR_ZH,
        UiLang::En => &TR_EN,
        UiLang::Ja => &TR_JA,
    }
}

// ==================== 参数化 Toast 格式化辅助函数 ====================

pub fn fmt_save_failed(lang: UiLang, err: &str) -> String {
    match lang {
        UiLang::Zh => format!("配置保存失败：{err}"),
        UiLang::En => format!("Failed to save config: {err}"),
        UiLang::Ja => format!("設定の保存に失敗しました: {err}"),
    }
}

pub fn fmt_loaded_group(lang: UiLang, name: &str, actors: usize) -> String {
    match lang {
        UiLang::Zh => format!("已加载组合：{name}（{actors} 人同屏）"),
        UiLang::En => format!("Loaded group: {name} ({actors} dancers)"),
        UiLang::Ja => format!("グループ読込完了: {name} ({actors}人)"),
    }
}

pub fn fmt_loaded_group_filtered(lang: UiLang, name: &str, skipped: usize) -> String {
    match lang {
        UiLang::Zh => format!("已加载组合：{name}（主角模型，已过滤 {skipped} 个背景道具）"),
        UiLang::En => format!("Loaded group: {name} (filtered {skipped} props)"),
        UiLang::Ja => format!("グループ読込完了: {name} (背景小物 {skipped} 件を除外)"),
    }
}

pub fn fmt_loaded_prop(lang: UiLang, name: &str, verts: usize) -> String {
    match lang {
        UiLang::Zh => format!("已加载模型：{name}（仅 {verts} 顶点，可能为道具）"),
        UiLang::En => format!("Loaded model: {name} ({verts} verts, possibly a prop)"),
        UiLang::Ja => format!("モデル読込完了: {name} ({verts}頂点・小物の可能性)"),
    }
}

pub fn fmt_loaded_char(lang: UiLang, name: &str) -> String {
    match lang {
        UiLang::Zh => format!("已加载人偶：{name}"),
        UiLang::En => format!("Loaded model: {name}"),
        UiLang::Ja => format!("モデル読込完了: {name}"),
    }
}

pub fn fmt_loaded_motion(lang: UiLang, name: &str, clips: u32) -> String {
    match lang {
        UiLang::Zh => format!("已切换单段动作：{name} ({clips} 段)"),
        UiLang::En => format!("Switched motion: {name} ({clips} clips)"),
        UiLang::Ja => format!("モーション切替: {name} ({clips}件)"),
    }
}

pub fn fmt_audio_err_tag(lang: UiLang, err: &str) -> String {
    match lang {
        UiLang::Zh => format!("（配乐失败: {err}）"),
        UiLang::En => format!(" (Audio error: {err})"),
        UiLang::Ja => format!(" (音声エラー: {err})"),
    }
}

pub fn fmt_now_playing(lang: UiLang, name: &str, suffix: &str) -> String {
    match lang {
        UiLang::Zh => format!("正在播放：{name} {suffix}"),
        UiLang::En => format!("Now playing: {name} {suffix}"),
        UiLang::Ja => format!("再生中: {name} {suffix}"),
    }
}

pub fn fmt_local_music(lang: UiLang, name: &str, total: usize) -> String {
    match lang {
        UiLang::Zh => format!("本地音乐：{name}（同目录共 {total} 首连播）"),
        UiLang::En => format!("Local audio: {name} ({total} tracks in folder)"),
        UiLang::Ja => format!("ローカル音楽: {name} (フォルダ内 {total} 曲連続再生)"),
    }
}

pub fn fmt_wp_multi_applied(lang: UiLang, count: usize) -> String {
    match lang {
        UiLang::Zh => format!("已为 {count} 块屏幕分别应用不同壁纸"),
        UiLang::En => format!("Applied distinct wallpapers to {count} displays"),
        UiLang::Ja => format!("{count} 台の画面に個別の壁紙を適用しました"),
    }
}

pub fn fmt_wp_applied(lang: UiLang, name: &str) -> String {
    match lang {
        UiLang::Zh => format!("已应用壁纸：{name}"),
        UiLang::En => format!("Wallpaper applied: {name}"),
        UiLang::Ja => format!("壁紙を適用: {name}"),
    }
}

pub fn fmt_wp_ready(lang: UiLang, total: usize) -> String {
    match lang {
        UiLang::Zh => format!("壁纸图库已就绪：共 {total} 张"),
        UiLang::En => format!("Wallpaper library ready: {total} images"),
        UiLang::Ja => format!("壁紙ライブラリ準備完了: 計 {total} 枚"),
    }
}

pub fn fmt_catalog_indexed(
    lang: UiLang,
    chars: usize,
    seqs: usize,
    motions: usize,
    sounds: usize,
) -> String {
    match lang {
        UiLang::Zh => {
            format!("已索引：{chars} 人偶/组合 · {seqs} 舞曲 · {motions} 动作 · {sounds} 音频")
        }
        UiLang::En => {
            format!("Indexed: {chars} models · {seqs} songs · {motions} motions · {sounds} audio")
        }
        UiLang::Ja => {
            format!("読込済: {chars} モデル · {seqs} 楽曲 · {motions} 動作 · {sounds} 音声")
        }
    }
}

static TR_ZH: Tr = Tr {
    hide_to_tray: "缩回托盘",
    tab_wallpaper: "壁纸",
    tab_dancer: "人偶与音乐",
    tab_settings: "设置",
    auto_paused_tag: " (全屏节能)",

    wp_title: "壁纸与多屏轮播",
    wp_add_folder: "添加壁纸目录",
    wp_refresh: "刷新",
    wp_prev: "◀ 上一张",
    wp_next: "下一张 ▶",
    wp_random: "随机",
    wp_scanning: "扫描中...",
    wp_count_fmt_prefix: "共 ",
    wp_count_fmt_suffix: " 张",
    wp_auto_slide: "自动轮播",
    wp_shuffle: "随机顺序",
    wp_next_in: "下次",
    wp_interval: "切换间隔",
    wp_fit: "缩放模式",
    wp_monitor_mode: "多屏显示",
    wp_folders_label: "壁纸目录",
    wp_empty_hint: "点击右上角「添加壁纸目录」导入图片或动态壁纸（JPG/PNG/WebP/HEIC/MP4）",
    wp_fit_fill: "填充",
    wp_fit_fit: "适应",
    wp_fit_stretch: "拉伸",
    wp_fit_center: "居中",
    wp_fit_span: "跨区",
    mon_same_all: "全部同步",
    mon_per_monitor: "每屏独立",
    mon_span: "跨屏拼接",
    mon_primary_only: "仅主屏",

    music_title: "舞曲与连续播放",
    song_label: "舞曲",
    search_song_hint: "搜索舞曲...",
    import_dsq: "导入 .dsq",
    import_music: "本地音乐",
    stop_music: "停止",
    prev_song: "◀ 上一曲",
    next_song: "下一曲 ▶",
    auto_next: "连续播放",
    mute: "静音",
    volume: "音量",
    now_playing: "正在播放",
    standalone_mode: "单段动作模式",

    dancer_title: "桌面 3D 人偶（支持 .cfg 组合）",
    link_assets: "关联资产目录",
    center_dancer: "居中",
    show_dancer: "显示人偶",
    pause_all: "暂停",
    click_through: "鼠标穿透",
    always_on_top: "置顶",
    character_label: "人偶",
    search_char_hint: "筛选人偶或 [组合]...",
    import_char: "导入 .dcz/.cfg",
    motion_label: "单动",
    search_motion_hint: "搜索单段动作...",
    follow_dsq: "跟随舞曲编排",
    import_motion: "导入 .dmp",
    dancer_monitor: "所在屏幕",
    scale: "缩放",
    opacity: "透明度",
    rotation: "旋转",

    settings_title: "外观与系统设置",
    language_label: "界面语言",
    theme_label: "背景主题",
    theme_dark: "深色 (黑)",
    theme_light: "浅色 (白)",
    fps_label: "节能帧率",
    auto_pause_fs: "全屏游戏/视频时自动暂停人偶与音乐",
    assets_status: "已关联资产目录",
    assets_empty_hint: "尚未关联资产目录，请在「人偶与音乐」页点击「关联资产目录」",
    footer_hint: "左键拖动人偶 · 滚轮缩放 · 双击托盘打开",
    quit: "退出",

    tray_tooltip: "Xiaoru Desktop Dynamic Tools — 单击/双击打开面板，右键设置",
    tray_open_panel: "打开控制面板 (单击/双击托盘)",
    tray_wp_next: "下一张壁纸",
    tray_wp_prev: "上一张壁纸",
    tray_slideshow: "开启壁纸轮播",
    tray_wp_files: "导入壁纸图片 (支持多选)...",
    tray_wp_folder: "添加壁纸文件夹 (海量图库)...",
    tray_seq_next: "下一首舞曲 (.dsq)",
    tray_muted: "静音",
    tray_import_seq: "导入整曲舞蹈 (.dsq)...",
    tray_import_music: "导入本地音乐 (.mp3/.wav)...",
    tray_import_char: "导入人偶/组合 (.dcz/.cfg)...",
    tray_import_mot: "导入单段动作 (.dmp)...",
    tray_asset_dir: "关联人偶/舞曲资产目录...",
    tray_visible: "显示桌面人偶",
    tray_paused: "暂停舞蹈与音乐",
    tray_click_through: "鼠标穿透人偶",
    tray_topmost: "人偶置顶显示",
    tray_quit: "退出",

    dlg_wp_files_title: "导入壁纸图片或动态视频 (JPG/PNG/WebP/HEIC/MP4)",
    dlg_wp_files_filter: "壁纸图片与视频",
    dlg_wp_folder_title: "选择壁纸文件夹",
    dlg_char_title: "导入 3D 人偶或组合配置 (.dcz / .dco / .cfg)",
    dlg_char_filter: "3D 角色与组合",
    dlg_mot_title: "导入单段骨骼动作库 (.dmp)",
    dlg_mot_filter: "骨骼动作库",
    dlg_seq_title: "导入整曲舞蹈序列 (.dsq)",
    dlg_seq_filter: "整曲编舞序列",
    dlg_music_title: "导入本地音乐 (.mp3 / .wav / .flac / .ogg / .emp)",
    dlg_music_filter: "音频文件",
    dlg_asset_dir_title: "选择人偶与舞曲资产目录",

    toast_wp_empty: "壁纸图库为空，请先添加壁纸目录",
    toast_wp_scanning: "正在后台扫描壁纸目录...",
    toast_wp_rescanning: "正在重新扫描壁纸图库...",
    toast_no_dsq: "未找到 .dsq 舞曲，请先关联资产目录",
    toast_music_stopped: "已停止音乐播放",
    toast_no_audio_tag: "（无配乐）",
};

static TR_EN: Tr = Tr {
    hide_to_tray: "Hide",
    tab_wallpaper: "Wallpaper",
    tab_dancer: "Dancer & Music",
    tab_settings: "Settings",
    auto_paused_tag: " (Fullscreen Eco)",

    wp_title: "Wallpaper & Multi-Monitor",
    wp_add_folder: "Add Folder",
    wp_refresh: "Refresh",
    wp_prev: "◀ Prev",
    wp_next: "Next ▶",
    wp_random: "Shuffle",
    wp_scanning: "Scanning...",
    wp_count_fmt_prefix: "",
    wp_count_fmt_suffix: " images",
    wp_auto_slide: "Slideshow",
    wp_shuffle: "Random",
    wp_next_in: "Next",
    wp_interval: "Interval",
    wp_fit: "Fit Mode",
    wp_monitor_mode: "Displays",
    wp_folders_label: "Folders",
    wp_empty_hint: "Click 'Add Folder' to import static or live wallpapers (JPG/PNG/WebP/HEIC/MP4)",
    wp_fit_fill: "Fill",
    wp_fit_fit: "Fit",
    wp_fit_stretch: "Stretch",
    wp_fit_center: "Center",
    wp_fit_span: "Span",
    mon_same_all: "Same All",
    mon_per_monitor: "Per Display",
    mon_span: "Span All",
    mon_primary_only: "Primary Only",

    music_title: "Music & Choreography",
    song_label: "Song",
    search_song_hint: "Search songs...",
    import_dsq: "Import .dsq",
    import_music: "Local Audio",
    stop_music: "Stop",
    prev_song: "◀ Prev",
    next_song: "Next ▶",
    auto_next: "Continuous",
    mute: "Mute",
    volume: "Volume",
    now_playing: "Playing",
    standalone_mode: "Single Motion Mode",

    dancer_title: "3D Desktop Dancer (.dcz / .cfg)",
    link_assets: "Link Assets",
    center_dancer: "Center",
    show_dancer: "Show",
    pause_all: "Pause",
    click_through: "Click-Through",
    always_on_top: "Always on Top",
    character_label: "Model",
    search_char_hint: "Filter model or [组合]...",
    import_char: "Import .dcz/.cfg",
    motion_label: "Motion",
    search_motion_hint: "Search motions...",
    follow_dsq: "Follow .dsq song",
    import_motion: "Import .dmp",
    dancer_monitor: "Display",
    scale: "Scale",
    opacity: "Opacity",
    rotation: "Rotate",

    settings_title: "Appearance & System",
    language_label: "Language",
    theme_label: "Theme",
    theme_dark: "Dark",
    theme_light: "Light",
    fps_label: "Frame Rate",
    auto_pause_fs: "Auto-pause on fullscreen games/videos",
    assets_status: "Linked Asset Folders",
    assets_empty_hint: "No asset folder linked yet. Click 'Link Assets' in Dancer tab.",
    footer_hint: "Drag dancer · Scroll to resize · Click tray to toggle",
    quit: "Quit",

    tray_tooltip: "Xiaoru Desktop Dynamic Tools — Click to open panel, right-click for menu",
    tray_open_panel: "Open Control Panel (Click Tray)",
    tray_wp_next: "Next Wallpaper",
    tray_wp_prev: "Previous Wallpaper",
    tray_slideshow: "Enable Wallpaper Slideshow",
    tray_wp_files: "Import Wallpaper Images...",
    tray_wp_folder: "Add Wallpaper Folder...",
    tray_seq_next: "Next Song (.dsq)",
    tray_muted: "Mute Audio",
    tray_import_seq: "Import Dance Sequence (.dsq)...",
    tray_import_music: "Import Local Music (.mp3/.wav)...",
    tray_import_char: "Import Model / Group (.dcz/.cfg)...",
    tray_import_mot: "Import Motion Pool (.dmp)...",
    tray_asset_dir: "Link Assets Folder...",
    tray_visible: "Show Desktop Dancer",
    tray_paused: "Pause Dance & Music",
    tray_click_through: "Click-Through Dancer",
    tray_topmost: "Always on Top",
    tray_quit: "Quit",

    dlg_wp_files_title: "Import Wallpaper Images or Videos (JPG/PNG/WebP/HEIC/MP4)",
    dlg_wp_files_filter: "Images & Videos",
    dlg_wp_folder_title: "Select Wallpaper Folder",
    dlg_char_title: "Import 3D Model or Group (.dcz / .dco / .cfg)",
    dlg_char_filter: "3D Models & Groups",
    dlg_mot_title: "Import Motion Pool (.dmp)",
    dlg_mot_filter: "Motion Pool",
    dlg_seq_title: "Import Dance Sequence (.dsq)",
    dlg_seq_filter: "Dance Sequence",
    dlg_music_title: "Import Local Music (.mp3 / .wav / .flac / .ogg / .emp)",
    dlg_music_filter: "Audio Files",
    dlg_asset_dir_title: "Select Assets Folder",

    toast_wp_empty: "Wallpaper library is empty. Add a folder first.",
    toast_wp_scanning: "Scanning wallpaper folder in background...",
    toast_wp_rescanning: "Rescanning wallpaper library...",
    toast_no_dsq: "No .dsq songs found. Link an assets folder first.",
    toast_music_stopped: "Music playback stopped",
    toast_no_audio_tag: " (No audio)",
};

static TR_JA: Tr = Tr {
    hide_to_tray: "トレイへ",
    tab_wallpaper: "壁紙",
    tab_dancer: "ダンサーと音楽",
    tab_settings: "設定",
    auto_paused_tag: " (全画面省電力)",

    wp_title: "壁紙・マルチモニター",
    wp_add_folder: "フォルダ追加",
    wp_refresh: "更新",
    wp_prev: "◀ 前へ",
    wp_next: "次へ ▶",
    wp_random: "ランダム",
    wp_scanning: "スキャン中...",
    wp_count_fmt_prefix: "計 ",
    wp_count_fmt_suffix: " 枚",
    wp_auto_slide: "自動切替",
    wp_shuffle: "シャッフル",
    wp_next_in: "次回",
    wp_interval: "切替間隔",
    wp_fit: "表示方法",
    wp_monitor_mode: "マルチ画面",
    wp_folders_label: "壁紙フォルダ",
    wp_empty_hint: "「フォルダ追加」から静止画・動画壁紙を読み込みます (JPG/PNG/WebP/HEIC/MP4)",
    wp_fit_fill: "拡大",
    wp_fit_fit: "合わせる",
    wp_fit_stretch: "引き伸ばし",
    wp_fit_center: "中央",
    wp_fit_span: "スパン",
    mon_same_all: "全画面同期",
    mon_per_monitor: "画面ごと独立",
    mon_span: "画面結合",
    mon_primary_only: "メインのみ",

    music_title: "楽曲・連続再生",
    song_label: "楽曲",
    search_song_hint: "楽曲を検索...",
    import_dsq: ".dsq 読込",
    import_music: "ローカル音楽",
    stop_music: "停止",
    prev_song: "◀ 前の曲",
    next_song: "次の曲 ▶",
    auto_next: "連続再生",
    mute: "ミュート",
    volume: "音量",
    now_playing: "再生中",
    standalone_mode: "単体モーション",

    dancer_title: "3D デスクトップダンサー (.cfg 対応)",
    link_assets: "素材フォルダ",
    center_dancer: "中央へ",
    show_dancer: "表示",
    pause_all: "一時停止",
    click_through: "クリック透過",
    always_on_top: "最前面",
    character_label: "モデル",
    search_char_hint: "モデル・グループ検索...",
    import_char: ".dcz/.cfg 読込",
    motion_label: "動作",
    search_motion_hint: "モーションを検索...",
    follow_dsq: "楽曲に同期",
    import_motion: ".dmp 読込",
    dancer_monitor: "表示画面",
    scale: "サイズ",
    opacity: "不透明度",
    rotation: "回転",

    settings_title: "外観とシステム設定",
    language_label: "表示言語",
    theme_label: "テーマ",
    theme_dark: "ダーク (黒)",
    theme_light: "ライト (白)",
    fps_label: "省電力 FPS",
    auto_pause_fs: "全画面ゲーム・動画時に自動一時停止",
    assets_status: "登録済み素材フォルダ",
    assets_empty_hint: "素材フォルダ未登録です。「ダンサーと音楽」から指定してください。",
    footer_hint: "左ドラッグ移動 · ホイール拡縮 · トレイで開閉",
    quit: "終了",

    tray_tooltip: "Xiaoru Desktop Dynamic Tools — クリックでパネル開閉、右クリックでメニュー",
    tray_open_panel: "コントロールパネルを開く",
    tray_wp_next: "次の壁紙",
    tray_wp_prev: "前の壁紙",
    tray_slideshow: "壁紙スライドショー",
    tray_wp_files: "壁紙画像をインポート...",
    tray_wp_folder: "壁紙フォルダを追加...",
    tray_seq_next: "次の楽曲 (.dsq)",
    tray_muted: "ミュート",
    tray_import_seq: "楽曲シーケンス読込 (.dsq)...",
    tray_import_music: "ローカル音楽読込 (.mp3/.wav)...",
    tray_import_char: "モデル / グループ読込 (.dcz/.cfg)...",
    tray_import_mot: "モーション読込 (.dmp)...",
    tray_asset_dir: "素材フォルダを関連付け...",
    tray_visible: "デスクトップダンサーを表示",
    tray_paused: "ダンスと音楽を一時停止",
    tray_click_through: "クリック透過",
    tray_topmost: "最前面に表示",
    tray_quit: "終了",

    dlg_wp_files_title: "壁紙画像・動画をインポート (JPG/PNG/WebP/HEIC/MP4)",
    dlg_wp_files_filter: "画像・動画ファイル",
    dlg_wp_folder_title: "壁紙フォルダを選択",
    dlg_char_title: "3D モデル・グループ読込 (.dcz / .dco / .cfg)",
    dlg_char_filter: "3D モデル・グループ",
    dlg_mot_title: "モーションプール読込 (.dmp)",
    dlg_mot_filter: "モーションファイル",
    dlg_seq_title: "楽曲シーケンス読込 (.dsq)",
    dlg_seq_filter: "楽曲シーケンス",
    dlg_music_title: "ローカル音楽読込 (.mp3 / .wav / .flac / .ogg / .emp)",
    dlg_music_filter: "音声ファイル",
    dlg_asset_dir_title: "素材フォルダを選択",

    toast_wp_empty: "壁紙ライブラリが空です。フォルダを追加してください。",
    toast_wp_scanning: "壁紙フォルダをバックグラウンドでスキャン中...",
    toast_wp_rescanning: "壁紙ライブラリを再スキャン中...",
    toast_no_dsq: ".dsq 楽曲が見つかりません。素材フォルダを登録してください。",
    toast_music_stopped: "音楽の再生を停止しました",
    toast_no_audio_tag: " (音声なし)",
};
