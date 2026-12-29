# Changelog

All notable changes to **Xiaoru Desktop Dynamic Tools** are documented in this file.

## [0.6.0] - 2026-12-29

### Fixed & Hardened (EGM Mode B `M0` + `M1` + `M2`)
- **Zig 内核与图像安全**：拒绝 `.dcz` 中自引用/前向父骨骼索引杜绝栈未初始化读 UB；`skinning::evaluatePose` 校验 `isFinite` 并限幅帧索引消除负值/`NaN`/`Inf` 越界；`dcz.zig` `uv2_count` 扩宽为 `usize` 与 `wallpaper.rs` WIC 缓冲 `checked_mul` + 尺寸上限防止 `u32` 溢出。
- **动态视频壁纸极端稳定性**：新增 `HwndGuard` 并在 `SetSource` 前构造 `VideoSlot`，坏视频错误路径自动 `Shutdown + DestroyWindow` 杜绝黑屏孤儿窗口；优先检测 Win11 24H2 `Progman` 子窗口布局；`can_reuse` 校验 `IsWindow` 并支持 `explorer.exe` 重启自动恢复挂载；`OnceLock` 保留初始化错误；监听 `MF_MEDIA_ENGINE_EVENT_ERROR` 与重试上限消除 60 Hz 空转轮询。
- **主循环性能与防抖**：拖动人偶/滚轮/滑块写 `config.json` 改为 400 ms 防抖落盘并过滤 Windows 最小化哨兵坐标（`≤ -30000`）；异步壁纸扫描引入单调递增 `wallpaper_scan_gen` 防止过期结果回写；人偶暂停且仅面板展开时彻底消除 60 FPS 空转重绘（降至 2 Hz 遥测刷新）。
- **音频与多屏 COM 健壮性**：WASAPI 设备在拔插耳机/系统休眠唤醒失效时自动重建一次，`.wav/.flac/.ogg/.m4a` 改为 `BufReader<File>` 流式解码，`stop()` 释放音频流，消除播放失败 1 Hz 无限重试；`wallpaper.rs` 新增 RAII `ComGuard` 严格配平 `CoInitializeEx/CoUninitialize`；`PrimaryOnly` 按 `(0, 0)` 原点精确定位主屏，混合静/动态多屏按精确矩形分发；纯图片目录不再误过滤合法 `preview.jpg`。
- **配置与渲染容错**：`AppConfig::sanitize()` 限幅全部数值字段并校验启动坐标处于活跃显示器内；`LayeredPresenter::resize` 改为原子 DIB 替换；`panel.rs` 消除未校验表面数组下标。
- **构建、诊断与 CI 加固**：`build.rs` 将 Zig 产物与缓存迁入 Cargo `OUT_DIR`、校验 Zig `0.15.x`、Release 模式下资源清单嵌入失败直接中断；新增零依赖受限诊断日志 `last_run.log`（上限 256 KB）；补齐 Zig 与 Rust 纯内存合成 CI 单元测试及 `cargo fmt --check`；补齐 EGM 治理文档体系与 `AGENTS.md`。

## [0.5.3] - 2026-11-30

### Fixed
- **彻底修复静音/停止音乐后偶发恢复发声的 3 处音频缺陷**：
  1. 点击「停止」关闭音乐后，后台 `.dsq` 编舞倒计时结束自动切下一支舞时不再擅自重新播放音频（新增 `audio_stopped_by_user` 状态，保持静音编舞直至用户主动切歌/选曲）；
  2. 本地音乐自动连播下一曲时不再强制把 `music_muted` 重置为 `false`；
  3. 动态视频壁纸（`.mp4` 等）在 `SetSource` 前后及元数据拓扑就绪后三重强制 `SetMuted(true) + SetVolume(0.0)`，彻底杜绝带音轨的视频壁纸漏音。

## [0.5.2] - 2026-11-29

### Fixed
- **彻底修复动态视频壁纸长时轮播内存/句柄/线程泄漏导致无法自动换壁纸的严重问题**：切换视频壁纸时不再反复销毁并重建 `IMFMediaEngine` 与 `HWND`，改为就地复用现有播放槽调用 `SetSource()` 切换视频源；销毁槽位时先清空源、Shutdown 并释放 COM 接口再销毁窗口，确保长时间每分钟轮播时内存、句柄数与线程数保持平稳恒定。
- **优化缩略图过滤**：当静态壁纸子目录中同时存在原图与 `thumb_img.webp` 缩略图时，同步过滤低清缩略图。

## [0.5.1] - 2026-11-29

### Fixed
- 修复动态视频壁纸（`.mp4` 等）下「填充 / 适应 / 拉伸 / 居中 / 跨区」缩放适配模式不生效的问题：通过 `IMFMediaEngineEx::UpdateVideoStream` 计算并应用精确的源画面裁剪矩形与目标像素矩形，支持切换缩放模式即时生效且无黑屏重启。

## [0.5.0] - 2026-11-29

### Added
- **原生硬件解码动态视频壁纸引擎（`video_wallpaper.rs`）**：基于 Windows Media Foundation `IMFMediaEngine` 与标准 `WorkerW` 桌面底层挂载（兼容 Windows 10 与 Windows 11 24H2），支持直接导入并循环播放 `.mp4 / .m4v / .mov / .wmv / .mkv / .webm` 动态壁纸，零外部解码库依赖。
- **智能动态壁纸目录导入**：扫描包含视频壁纸的子目录（如第三方动态壁纸库）时自动过滤附带的 `thumb_img.webp` / `preview.*` 低清缩略图；支持静态图与 `.mp4` 混合轮播及多显示器「全部同步 / 每屏独立 / 跨屏拼接 / 仅主屏」策略。
- **零侵入回退与全屏节能**：切换回任意静态图片或退出程序时立即销毁视频子窗口并刷新桌面，完全不影响原有静态壁纸功能；全屏游戏/视频时同步自动暂停硬件视频解码。

## [0.4.2] - 2026-11-29

### Fixed
- 修复控制面板「动作」筛选框复用舞曲搜索提示词（`search_song_hint`）导致的英文/日文文案错位问题。
- 修复 `AppConfig::save()` 静默吞错与非原子写盘隐患：改为临时文件 `.tmp` + 原子重命名写盘，并在磁盘只读/权限异常时通过顶部红色错误提示条反馈给用户。

### Added / Improved
- **完整三语国际化闭环**：系统托盘右键菜单 18 条菜单项、托盘悬浮提示、运行时状态提示条以及全部原生文件/目录选择对话框均已接通 `中文 / English / 日本語`，切换语言实时生效。
- **后台并行字体预读**：应用启动时在后台线程与资产扫描/GPU 初始化并行预读 `msyh.ttc` 与 `YuGothM.ttc`，消除首次打开面板卡顿且避免首帧缺字方块闪烁。
- **UI 视觉令牌统一**：收敛 `panel.rs` 残留硬编码色值进 `Palette`，新增错误提示条红/浅红双主题语义配色。
- **工程化与文档同步**：补齐 `LICENSE`（MIT）、`CHANGELOG.md`、GitHub Actions Windows CI 工作流，并统一 `Cargo.toml`、`README.md` 与 `docs/` 版本号与架构描述。

## [0.4.1] - 2026-11-29

### Fixed
- 修复多显示器「每屏独立」模式下未过滤休眠/未连接虚拟显示器路径、以及刚切换至「每屏独立」时多屏显示同一张壁纸的问题。

## [0.4.0] - 2026-11-29

### Added
- 新增 `.cfg` 角色组合与多人编队解析器（`formation.rs`），支持自动过滤平面海报道具与最多 8 人同屏伴舞。
- 新增 `中文 / English / 日本語` 三语实时切换（`i18n.rs`）与深色/浅色双主题，重构为精简三标签页界面并移除高内存壁纸大图预览。
- 全面迁移至微软官方 `IDesktopWallpaper` COM 接口 + Windows 原生 WIC 解码（支持 `.heic / .heif / .avif`），零注册表写入、零进程注入、内置单实例互斥锁与标准 `asInvoker` PE 清单。
- 修复 `.dsq` 舞曲与本地音乐连续播放断档问题（自动跳过无配乐短片段、同目录本地音轨无缝连播）。

## [0.3.1] - 2026-11-28

### Fixed
- 文件/目录选择对话框迁移至后台线程异步弹出并临时取消面板置顶，彻底解决对话框卡死或被遮挡问题。
- 资产目录扫描自动过滤 `< 4 KB` 海报道具面片，舞曲下拉列表优先排序完整长曲。

## [0.3.0] - 2026-11-28

### Added
- 首个公开版本：Zig SIMD 19 骨骼蒙皮引擎 + DX12 离屏预乘 Alpha 渲染 + WASAPI 音频与 `.dsq` 整曲编舞同步 + 海量壁纸轮播。
