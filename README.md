# Xiaoru Desktop Dynamic Tools

> 面向 **Windows 10 / 11** 的轻量级 **海量壁纸轮播 + 透明桌面 3D 音乐跳舞人偶** 桌面动态工具。  
> 采用 **Rust + Zig** 双语言原生架构、**DirectX 12** 离屏渲染、**Win32 Layered Alpha** 无边框逐像素透明合成与 **WASAPI** 低占用音频引擎。

---

## ✨ 核心特性（v0.6.0）

- **🖼️ 多显示器海量静态 + 动态视频壁纸轮播（官方 `IDesktopWallpaper` + Windows Media Foundation）**
  - 支持多显示器 4 种模式：**全部同步 / 每屏独立不同壁纸 / 跨屏拼接 / 仅主屏**，并支持 5 种缩放适配模式（`填充 / 适应 / 拉伸 / 居中 / 跨区`）。
  - 完整支持静态图 `JPG / JPEG / PNG / BMP / WebP / GIF / TIFF / HEIC / HEIF / AVIF`（Windows 原生 WIC 解码）与 **动态视频壁纸 `MP4 / M4V / MOV / WMV / MKV / WebM`**（Windows Media Foundation DXVA 硬件解码 + `WorkerW` 桌面底层挂载，支持 Win10 / Win11 24H2，全屏自动暂停省电，切回静态图零残留）。
  - 后台异步递归扫描目录，自动跳过动态壁纸目录附带的 `thumb_img.webp` 缩略图，采用 Fisher-Yates 无重复洗牌队列；移除设置页壁纸大图预览解码，内存占用更低。

- **💃 透明桌面 3D 人偶与 `.cfg` 多人同屏编队（Zig SIMD 蒙皮内核）**
  - 完整支持 `.dcz / .dco` 单人模型与 **`.cfg` 角色组合配置**（自动过滤海报方块道具、支持多层叠加服饰与最多 8 人同屏编队伴舞，自动扩宽透明视口与摄像机距离）。
  - 支持多显示器场景下自由指定人偶所在屏幕；左键拖动移位、滚轮缩放（50%–200%）、透明度与旋转角调节、置顶与全区域鼠标穿透。
  - 纯 Zig `@Vector(4, f32)` SIMD 19 骨骼 FK 与 SLERP 蒙皮（约 `0.03 ms/帧`）+ DirectX 12 离屏预乘 Alpha 透明合成。

- **🎵 舞曲与本地音乐连续播放（`.dsq` + `.mp3 / .emp / .wav / .flac / .ogg`）**
  - 内置 WASAPI 低占用音频引擎，支持 `.dsq` 整曲节拍同步与 `.emp` 内存实时解密，精确 MPEG 帧时长扫描。
  - 开启「连续播放」时，`.dsq` 模式自动跳过无配乐短片段无缝连播；导入本地音乐时自动扫描同目录全部音轨连续播放。

- **🌐 精简三标签页界面、三语与黑白主题**
  - 重构为「人偶与音乐」「壁纸」「设置」三大精简标签页，去除冗余按钮，操作清爽直观。
  - 内置 **简体中文 / English / 日本語** 实时切换（自动加载中/日系统字体）与 **深色 (黑) / 浅色 (白)** 主题切换（同步更新 Win11 窗口外观）。

- **🛡️ 系统零冲突与杀毒软件友好设计**
  - **静态壁纸与音画模块**全程调用微软官方公开 API（`IDesktopWallpaper`、WIC、DWM、WASAPI），**不修改系统注册表、不做 DLL/代码注入、不挂全局键盘鼠标钩子**；
  - **动态视频壁纸**采用官方 Media Foundation 硬件解码，并通过 Windows 桌面 `WorkerW` 底层窗口挂载呈现（属常见桌面壁纸实现方式；若未来系统更新导致 `WorkerW` 不可用，程序会提示并自动回退为静态壁纸，零崩溃）；
  - 内置单实例互斥锁防止重复启动冲突，嵌入标准 `asInvoker` 清单与 PE 版本元信息，默认开启全屏游戏/视频自动节能暂停。

---

## 💻 系统要求

| 项目 | 最低要求 | 推荐配置 |
| --- | --- | --- |
| 操作系统 | Windows 10 (1903+) 64 位 | Windows 10 / 11 64 位 |
| 图形接口 | 支持 DirectX 12 的集成或独立显卡 | 任意现代 Intel / AMD / NVIDIA 核显或独显 |
| 内存占用 | 运行工作集约 80 ~ 140 MB | — |
| 外部运行库 | **无需安装 .NET / Java / FFmpeg**（仅需 Windows 常规 Visual C++ 2015–2022 运行库 `VCRUNTIME140.dll`，绝大多数系统已内置） | — |

---

## 🚀 快速开始

### 方式一：使用安装程序（推荐）
1. 从本仓库 **Releases** 页面下载 `XiaoruDesktopDynamicTools_Setup_v0.6.0.exe`。
2. 双击运行中文安装向导（安装至当前用户目录 `%LOCALAPPDATA%\Programs\XiaoruDesktopDynamicTools`，无需管理员权限）。
3. 可按需勾选「创建桌面快捷方式」与「Windows 开机自动启动（静默缩入系统托盘）」。
4. 安装完成后自动运行并展开迷你控制面板。

### 方式二：绿色便携版
1. 下载 `XiaoruDesktopDynamicTools_Portable_v0.6.0.zip` 并解压到任意目录。
2. 双击 `xiaoru-desktop-dynamic-tools.exe` 即可运行（如需首次启动直接展开面板，可加参数 `--show-panel`）。

---

## 📖 使用方法详解

### 1. 系统托盘与桌面手势
| 操作方式 | 功能说明 |
| --- | --- |
| **单击 / 双击** 托盘图标 | 展开 / 收起 Bing 风格迷你控制面板 |
| **右键** 托盘图标 | 快捷菜单：切上下一张壁纸、开关轮播、下一首舞曲、一键静音、导入素材、切换穿透/置顶、退出 |
| **左键按住拖动** 3D 人偶 | 移动桌面人偶位置（自动保存坐标） |
| **鼠标滚轮** 悬浮于人偶上 | 实时缩放人偶窗口大小（`0.5x ~ 2.0x`） |
| **右键点击** 3D 人偶 | 快速展开 / 收起控制面板 |
| 控制面板按 **`Esc`** 键 | 立即收起面板到系统托盘并回收内存 |

### 2. 导入海量壁纸与轮播设置
1. 打开控制面板，在 **「壁纸与海量图库轮播」** 卡片中：
   - 点击 **「添加文件夹」**：递归扫描整个目录及子目录内的全部受支持图片；
   - 或点击 **「导入多图」**：一次选择多张图片加入队列。
2. 勾选 **「开启自动轮播」** 与 **「随机顺序」**，点击间隔标签（`15秒 / 30秒 / 1分 / 5分 / 15分 / 30分 / 1小时`）即可自动定时切换。
3. 在 **「适配」** 栏选择 `填充 / 适应 / 拉伸 / 居中 / 跨区`，将立即写入系统设置并刷新当前壁纸。

### 3. 导入 3D 人偶、动作库与整曲舞曲
本程序代码仓库不包含大容量素材包，用户需自行准备资产文件。推荐将本地素材按如下结构放入同一目录（例如 `importable_assets` 或 `assets`）：

```text
importable_assets/
├── Characters/          # 3D 角色模型 (.dcz / .dco) 及各自对应的贴图文件与 .txt 贴图脚本
│   └── SampleChar/
│       ├── SampleChar.dcz
│       └── ... (.jpg / .bmp / .tga / .png / .txt)
├── Motions/             # 骨骼动作库 (.dmp)
├── Sequences/           # 整曲编舞序列 (.dsq)
└── Sounds/              # 配乐音频 (.mp3 / .emp / .wav / .flac / .ogg)
```

有 **3 种方式** 让程序识别你的资产目录：
1. **面板一键关联（最简单）**：点击面板中的 **「关联资产目录」**，选择包含上述子目录的根目录，程序会自动建立全量索引并持久化记录。
2. **目录自动发现**：将 `importable_assets`（或 `assets`）放在 `xiaoru-desktop-dynamic-tools.exe` 同级目录或上级目录，启动时自动加载。
3. **环境变量指定**：设置系统环境变量 `XDDT_ASSETS_DIR=<你的资产根目录路径>`。
4. **单文件临时导入**：直接点击面板或托盘中的 `导入 .dcz`、`导入 .dmp`、`导入 .dsq`、`导入本地音乐` 加载单个文件。

---

## ⚠️ 注意事项与常见问题（FAQ）

1. **开启「鼠标穿透」后无法拖动人偶怎么办？**
   - 开启全区域鼠标穿透后，人偶窗口不再拦截任何鼠标点击。如需重新调整位置或关闭穿透，请**单击/双击或右键右下角系统托盘图标**，取消勾选「鼠标穿透人偶」即可。
2. **启动后没看到桌面人偶或人偶被拖出屏幕外？**
   - 请先确认已通过「关联资产目录」或「导入 .dcz」加载至少一个 3D 人偶模型，且「显示人偶」处于勾选状态；
   - 若曾切换多显示器导致坐标偏移，点击面板右上角的 **「居中人偶」** 即可一键复位至主屏幕中央。
3. **导入 `.dsq` 整曲时提示「未找到配乐」或角色不跳舞？**
   - `.dsq` 文件内部通过 `PoolID` 引用 `Motions/` 下的 `.dmp` 动作库，并通过文件名引用 `Sounds/` 下的音频文件；
   - 请务必先点击 **「关联资产目录」** 选中包含 `Motions` 与 `Sounds` 的根目录，这样程序才能自动构建 `PoolID -> .dmp` 映射表与音轨索引。
4. **开启全屏游戏或看全屏视频时人偶和音乐停了？**
   - 这是默认开启的 **全屏节能机制**，退出全屏后会自动恢复播放与渲染。如果希望全屏时仍保持运行，可在面板底部取消勾选「全屏游戏/视频时自动暂停人偶与音乐」。
5. **配置文件与缓存存放在哪里？**
   - 位于 `%APPDATA%\Xiaoru\XiaoruDesktopDynamicTools\config\config.json`（WebP 壁纸临时转换缓存位于同级 `wallpapers\` 目录，仅保留 1 个复用文件）。如需彻底重置设置，退出程序后删除 `config.json` 即可。
6. **关于升级安装**
   - 覆盖安装新版本前，建议先右键系统托盘选择 **「退出」** 关闭正在运行的旧进程，避免文件被占用。

---

## 🛠️ 从源码构建

### 构建环境要求
- **Rust**：`1.91+`（`x86_64-pc-windows-msvc` 工具链，需安装 Visual Studio Build Tools C++ 组件）
- **Zig**：`0.15.2`（需加入系统 `PATH`，由 `build.rs` 自动调用编译 `doll_core.lib`）
- **Inno Setup 6**（可选，仅打包 `.exe` 安装程序时需要 `iscc`）

### 编译、测试与打包命令

```powershell
# 1. 运行 Zig 蒙皮内核单元测试
cd project_dancer_wallpaper\zig
zig build test

# 2. 运行 Rust 代码检查与全部单元测试
cd ..
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test

# 3. 编译 Release 发行版（输出 target\release\xiaoru-desktop-dynamic-tools.exe）
cargo build --release

# 4. （可选）编译中文 Windows 安装程序（输出至 release_installer\）
iscc installer\XiaoruDesktopDynamicTools.iss
```

---

## 📂 项目目录结构

```text
.
├── README.md                                  # 项目总览与快速使用指南
├── CHANGELOG.md                               # 版本变更日志
├── LICENSE                                    # MIT 开源许可证
├── .gitignore                                 # Git 忽略规则（自动排除编译缓存与大素材）
├── .github/workflows/ci.yml                   # Windows CI（Zig + Clippy + Rust 测试）
├── docs/                                      # 项目详细技术与使用文档
│   ├── ARCHITECTURE.md                        # 系统架构、渲染管线与低占用设计详解
│   ├── ASSET_FORMAT_SPEC.md                   # .dcz / .dco / .dmp / .dsq / .emp 格式规范
│   ├── ANIMATION_PRODUCTION_GUIDE.md          # 舞蹈动画制作、Blender 导出与适配完全教程
│   └── USER_GUIDE.md                          # 详细操作手册与故障排查指南
├── tools/                                     # 创作者辅助工具脚本
│   └── pack_animation.py                      # 零依赖 Python .dmp / .dsq 打包与校验工具
└── project_dancer_wallpaper/                  # Rust + Zig 主工程目录
    ├── Cargo.toml                             # Rust 包与依赖配置
    ├── build.rs                               # 自动编译并静态链接 Zig doll_core
    ├── src/
    │   ├── main.rs                            # 主程序入口、事件循环与状态协调
    │   ├── panel.rs                           # 精简三标签页托盘控制面板 (egui + wgpu)
    │   ├── tray.rs                            # 系统托盘图标与三语右键菜单控制器
    │   ├── i18n.rs                            # 中/英/日三语文案与深浅主题定义
    │   ├── formation.rs                       # .cfg 角色组合与多人编队解析器
    │   ├── renderer.rs                        # DirectX 12 离屏多角色 3D 渲染器
    │   ├── shader.wgsl                        # 三点棚拍光照与预乘 Alpha 着色器
    │   ├── dcomp.rs                           # Win32 LayeredPresenter 透明合成与单实例保护
    │   ├── ffi.rs                             # Rust <-> Zig 安全 FFI 句柄与贴图解析
    │   ├── audio.rs                           # WASAPI 音频播放器与 MPEG 帧时长扫描器
    │   ├── choreo.rs                          # .dsq 整曲节拍编舞同步引擎
    │   ├── state.rs                           # 原子 JSON 持久化配置与资产目录扫描索引
    │   ├── video_wallpaper.rs                 # Media Foundation 硬件解码动态视频壁纸引擎
    │   └── wallpaper.rs                       # IDesktopWallpaper 多屏壁纸与 WIC 解码轮播队列
    ├── zig/
    │   ├── build.zig                          # Zig 静态库构建配置
    │   └── src/
    │       ├── lib.zig                        # C ABI 导出入口与内核单元测试
    │       ├── container.zig                  # 尾块剥离、反混淆、zlib 解压、.emp 解码
    │       ├── dcz.zig                        # .dcz/.dco 网格、骨骼与平滑法线解析
    │       ├── motion.zig                     # .dmp 动作库与 .dsq 序列解析
    │       └── skinning.zig                   # @Vector(4, f32) SIMD FK 与 SLERP 蒙皮
    └── installer/
        ├── XiaoruDesktopDynamicTools.iss      # Inno Setup 6 中文安装脚本
        ├── README_使用说明.txt                 # 随安装包附带的使用说明
        └── app.ico                            # 应用程序图标
```

---

## 📚 详细文档导航

- **系统架构与技术原理**：[docs/ARCHITECTURE.md](docs/ARCHITECTURE.md)
- **3D 角色 / 动作 / 舞曲 / 音频格式规范**：[docs/ASSET_FORMAT_SPEC.md](docs/ASSET_FORMAT_SPEC.md)
- **动画制作与适配完全教程**：[docs/ANIMATION_PRODUCTION_GUIDE.md](docs/ANIMATION_PRODUCTION_GUIDE.md)（含 Blender 导出脚本与 [`tools/pack_animation.py`](tools/pack_animation.py)）
- **完整用户手册与故障排查**：[docs/USER_GUIDE.md](docs/USER_GUIDE.md)
