# Xiaoru Desktop Dynamic Tools — 系统架构与技术设计文档

> 本文档准确描述 **Xiaoru Desktop Dynamic Tools（v0.5.3）** 的实际代码架构、跨语言 FFI 边界、Windows 10/11 透明桌面合成管线、音画节拍同步机制与低资源占用设计，便于开发者维护、二次开发及性能调优。

---

## 1. 总体分层架构

项目采用 **Rust（系统集成、UI、GPU、音频、状态管理）+ Zig（零开销二进制解析与 SIMD 骨骼蒙皮）** 的双语言静态链接架构，最终产物为**单个无外部运行时依赖的原生 Windows x64 可执行文件**（约 5 MB）。

```mermaid
flowchart TD
    subgraph UI["交互与窗口层 (Rust)"]
        TRAY["tray.rs<br/>系统托盘图标 & 右键菜单"]
        PANEL["panel.rs<br/>Bing 风格迷你控制面板 (egui + wgpu)"]
        MAIN["main.rs<br/>winit 事件循环 & 状态机调度"]
    end

    subgraph MEDIA["桌面与音画引擎层 (Rust)"]
        WP["wallpaper.rs<br/>海量壁纸索引 & Fisher-Yates 轮播"]
        AUDIO["audio.rs<br/>WASAPI 播放器 + MPEG 帧时长扫描"]
        CHOREO["choreo.rs<br/>.dsq 节拍同步 & PoolID 按需调度"]
        REN["renderer.rs + shader.wgsl<br/>DirectX 12 离屏预乘 Alpha 渲染"]
        DCOMP["dcomp.rs<br/>LayeredPresenter (ULW_ALPHA) & 节能工具"]
    end

    subgraph CORE["高性能计算与解析内核 (Zig 0.15 静态库 doll_core.lib)"]
        FFI["ffi.rs (安全 RAII 句柄封装)"]
        ZLIB["container.zig<br/>尾块剥离 / 反混淆 / zlib / .emp 解码"]
        DCZ["dcz.zig<br/>19 骨骼网格 & 平滑法线重算"]
        MOT["motion.zig<br/>.dmp 动作库 & .dsq 段落表解析"]
        SKIN["skinning.zig<br/>@Vector(4, f32) SIMD FK & SLERP 蒙皮"]
    end

    TRAY --> MAIN
    PANEL --> MAIN
    MAIN --> WP
    MAIN --> AUDIO
    MAIN --> CHOREO
    MAIN --> REN
    REN --> DCOMP
    CHOREO --> FFI
    REN --> FFI
    AUDIO --> FFI
    FFI --> ZLIB
    FFI --> DCZ
    FFI --> MOT
    FFI --> SKIN
```

---

## 2. 模块职责清单

### 2.1 Rust 主程序模块（`project_dancer_wallpaper/src/`）

| 模块 | 核心类型 / 函数 | 职责说明 |
| --- | --- | --- |
| `main.rs` | `App`, `ApplicationHandler` | 管理双窗口（透明人偶窗口 + 托盘控制面板）、1 Hz 低频巡检（内存遥测、全屏检测、壁纸定时切换、曲目播完连播）与按目标帧率节流的渲染节拍。 |
| `renderer.rs` | `GpuContext`, `DancerRenderer` | 共享低功耗 DX12 `wgpu::Device`，创建 `Bgra8UnormSrgb` 离屏纹理与 `Depth24Plus` 深度缓冲，上传角色顶点/索引/贴图并在每帧回读像素交给 `LayeredPresenter`。 |
| `shader.wgsl` | `vs_main`, `fs_main` | 32 字节紧凑顶点输入，三点棚拍漫反射+轮廓补光，输出预乘 Alpha（`rgb * alpha, alpha`）防止透明边缘产生白边光晕。 |
| `dcomp.rs` | `LayeredPresenter`, `apply_dancer_window_style`, `is_fullscreen_app_active`, `trim_working_set` | 封装 Win32 `WS_EX_LAYERED` + `UpdateLayeredWindow(ULW_ALPHA)` + 自顶向下 32 位 DIBSection 呈现；提供 Win11 圆角深色窗口修饰、主屏工作区计算、全屏独占检测与工作集裁剪。 |
| `ffi.rs` | `CharacterHandle`, `MotionPoolHandle`, `SequenceHandle`, `resolve_texture_path` | 封装 Zig C ABI 原始指针为 `Drop` 自动释放的安全句柄；提供跨大小写贴图解析与 `.txt` 表情贴图脚本 `<map>` 解析。 |
| `audio.rs` | `AudioPlayer`, `estimate_mp3_duration_secs` | 延迟打开 WASAPI 音频设备；支持 `.mp3/.wav/.flac/.ogg/.m4a/.emp`；内置 MPEG 帧头遍历器精确计算无 Xing 头 MP3 的总时长。 |
| `choreo.rs` | `LoadedSequence`, `resolve_sequence_sound` | 解析 `.dsq` 并按 `pool_id_map` 仅加载当前曲目引用到的 `.dmp` 池；根据 `(audio_pos / audio_dur) * total_slots` 映射到当前动作段落与浮点帧号。 |
| `wallpaper.rs` | `WallpaperPlaylist`, `WallpaperFit`, `MonitorWallpaperMode`, `apply_os_wallpapers` | 递归建立壁纸路径索引，Xorshift64 + Fisher-Yates 无重复洗牌轮播；通过微软官方 `IDesktopWallpaper` COM 接口实现多显示器同步/每屏独立/跨屏/仅主屏切换，并借助 Windows 原生 WIC 解码 HEIC/HEIF/AVIF（全程零注册表写入）。 |
| `state.rs` | `AppConfig`, `AssetCatalog` | 通过临时文件 + 原子重命名读写 `%APPDATA%\Xiaoru\XiaoruDesktopDynamicTools\config\config.json`；递归扫描资产目录，自动过滤 `< 4 KB` 海报道具面片，9 字节快速提取全部 `.dmp` 的 `pool_id` 构建速查表。 |
| `formation.rs` | `CharacterGroup`, `ActorSlot`, `cfg_has_valid_dancer` | 解析 `.cfg` 角色组合配置文件，自动剔除平面道具并支持最多 8 人同屏编队站位与视口宽幅自适应。 |
| `i18n.rs` | `UiLang`, `UiTheme`, `Tr`, `tr` | 零堆分配的简体中文 / English / 日本語三语文案表与深/浅主题定义，覆盖面板、托盘菜单、原生对话框与运行时提示条。 |
| `tray.rs` | `TrayController`, `UserEvent` | 程序化生成 32×32 抗锯齿托盘图标，支持三语右键菜单实时热更新与复选状态同步，将点击与菜单指令安全转发至 `EventLoopProxy`。 |
| `panel.rs` | `TrayPanel`, `PanelActions`, `PanelTelemetry`, `preload_cjk_fonts_async` | 渲染精简三标签页控制面板（深/浅双主题、中/英/日三语）；启动时后台并行预读 `msyh.ttc` 与 `YuGothM.ttc`，移除壁纸大图预览解码大幅降低内存占用。 |

### 2.2 Zig 高性能静态库模块（`project_dancer_wallpaper/zig/src/`）

| 模块 | 核心导出 / 能力 | 性能与设计要点 |
| --- | --- | --- |
| `container.zig` | `stripTrailer`, `deobfuscateAndInflate`, `Cursor`, `decodeEmpInPlace` | 纯 Zig 实现（无外部 C `zlib` 依赖），带边界检查的小端游标杜绝越界读；`.emp` 原地流解码零额外内存拷贝。 |
| `dcz.zig` | `parseDcz`, `CharacterMesh` | 解析 19 根拓扑有序骨骼、量化顶点坐标、SLERP 权重、多材质子网格，并在绑定姿态下按三角形面法线累加归一化平滑顶点法线。 |
| `motion.zig` | `parseDmp`, `parseDsq`, `MotionPool`, `DanceSequence` | 解码量化四元数关键帧，自动计算站立骨盆参考高度 `ref_root`；将 `.dsq` 逐槽位数组压缩为紧凑连续的 `SeqSegment` 段落表。 |
| `skinning.zig` | `evaluatePose`, `qMul`, `qRotateVec`, `qSlerp` | 使用 `@Vector(4, f32)` SIMD 向量加速四元数插值；自动将舞台空间位移按角色腿长比例重定向并限幅在桌面视口内；实测 1,149 顶点单帧耗时仅约 `0.03 ms`。 |
| `lib.zig` | `doll_*` C ABI 导出函数 | 统一通过 `std.heap.c_allocator` 管理句柄生命周期，与 Rust 端 `Drop` 一一配对。 |

---

## 3. 关键工程技术决策

### 3.1 为何采用「DX12 离屏渲染 + Win32 `UpdateLayeredWindow`」？
在 Windows 10/11 下，部分 `wgpu` DX12 SwapChain 实现对透明合成支持受限（可能退化为不透明黑底）。本工程采用：
1. `wgpu` DX12 渲染到离屏 `Bgra8UnormSrgb` 纹理（背景清除为 `Color::TRANSPARENT`，片段着色器输出预乘 Alpha）；
2. 拷贝到 256 字节对齐的 staging buffer 读回 CPU；
3. 写入自顶向下 32 位 `DIBSection`，通过 `UpdateLayeredWindow(..., AC_SRC_ALPHA, ULW_ALPHA)` 原子提交到 DWM。

优势：
- **100% 跨显卡/驱动一致透明**：Intel 核显、AMD 核显、NVIDIA 独显均无黑框与闪烁；
- **天然逐像素鼠标命中测试**：Windows 对 `UpdateLayeredWindow` 窗口中 `alpha == 0` 的透明像素自动透传鼠标点击，无需手写不规则窗口区域（Region）；
- **成本极低**：人偶默认窗口仅 `300×420` 像素（约 500 KB/帧），在 30 FPS 下内存带宽开销微乎其微。

### 3.2 舞台动作向桌面浮窗的骨架重定向
部分 `.dmp` 舞蹈动作录制于大舞台坐标系（站立骨盆高度约 `2450`，含大幅前后左右走位），直接套用在身高约 `1600`（腿长约 `850`）的角色网格上会导致人物飘出视口。
`skinning.zig` 在求值时自动执行：
1. 以动作第 0 帧 `Y` 为参考站立骨盆高度、全片段 `X/Z` 均值为参考中心 `ref_root`；
2. 计算比例因子 `root_scale = |min_bind_y| / ref_root.y`；
3. 将相对偏移按比例缩放并将水平摇摆柔和限幅在 `±16%` 身高内，既保留自然舞步律动，又确保人偶始终清晰留在透明视口中央。

### 3.3 大图壁纸与后台长驻低内存设计
- **路径轻索引**：壁纸库只缓存 `Vec<PathBuf>`，后台独立线程递归扫描，不阻塞 UI；
- **大图缩略图即时释放**：用户浏览 50 MB+ 8K/12K 壁纸时，解码完 `420×236` 预览图立即 `drop(img)` 并调用 `EmptyWorkingSet` 归还闲置物理页；
- **全屏节能自动休眠**：1 Hz 轮询 `SHQueryUserNotificationState()`，检测到 `QUNS_RUNNING_D3D_FULL_SCREEN` 或 `QUNS_BUSY` 时同步暂停 DX12 帧调度与 WASAPI 音频流，事件循环切入 `ControlFlow::WaitUntil(1s)` 深度休眠。
