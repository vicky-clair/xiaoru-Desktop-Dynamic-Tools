# Xiaoru Desktop Dynamic Tools

> 面向 **Windows 10 / 11** 的轻量级 **海量壁纸轮播 + 透明桌面 3D 音乐跳舞人偶** 桌面动态工具。  
> 采用 **Rust + Zig** 双语言原生架构、**DirectX 12** 离屏渲染、**Win32 Layered Alpha** 无边框逐像素透明合成与 **WASAPI** 低占用音频引擎。

---

## ✨ 核心特性

- **🖼️ 海量图片壁纸轮播（Bing Wallpaper 风格迷你托盘面板）**
  - 后台异步递归扫描整个图片目录，仅在内存中索引路径字符串（10,000 张壁纸仅占约 1 MB 内存，零像素预解码）。
  - 支持 `JPG / JPEG / PNG / BMP / WebP`；WebP 自动转码复用单文件缓存，不膨胀磁盘空间。
  - 采用 Fisher-Yates 无重复随机轮播队列（跑完一整轮再重新洗牌），支持顺序/随机切换、15 秒 ~ 1 小时定时间隔、`填充 / 适应 / 拉伸 / 居中 / 跨区` 5 种适配模式即时生效。
  - 解码 8K/12K 高清缩略图或收起面板后自动触发工作集内存回收（`EmptyWorkingSet`）。

- **💃 透明桌面 3D 跳舞人偶（Zig SIMD 蒙皮内核）**
  - 纯 Zig 实现 19 根骨骼前向运动学（FK）与 `@Vector(4, f32)` SIMD 逐顶点 SLERP 蒙皮，单帧蒙皮计算仅约 **0.03 ms**。
  - DirectX 12 离屏预乘 Alpha 渲染 + Win32 `UpdateLayeredWindow(ULW_ALPHA)` 原子提交，兼容全系 Windows 10/11 显卡驱动，透明背景天然鼠标穿透、零白边、零闪烁。
  - 完整解析 `.dcz / .dco` 角色模型（含大小写无关贴图路径解析与 `.txt` 表情贴图脚本）及 `.dmp` 骨骼动作库。
  - 支持左键拖动移位、滚轮实时缩放（50%–200%）、透明度调节、水平旋转角度、置顶显示与全区域鼠标穿透。

- **🎵 舞曲音乐与 `.dsq` 整曲节拍编舞同步**
  - 内置原生 WASAPI 低占用音频播放器（`rodio` + `symphonia`），支持 `.mp3 / .wav / .flac / .ogg / .m4a` 及封装舞曲 `.emp` 内存实时解密播放。
  - 内置高精度 MPEG 帧头时长扫描器，即使 MP3 缺少 Xing/VBRI 头部也能获取精确总时长，保证进度条与 `.dsq` 节拍 100% 同步。
  - 自动按 `PoolID` 按需装载当前曲目所需 `.dmp` 动作池，支持搜索切歌、导入外部 `.dsq` / 本地自定义音乐、自动连播、单曲循环、音量调节与一键静音。

- **🔋 极致低占用与全屏节能**
  - 常驻右下角系统托盘，收起面板时零多余 UI 开销。
  - 支持 `15 / 30 / 60 FPS` 三档渲染帧率调节；默认开启 **全屏游戏/视频自动暂停**，检测到全屏独占应用时自动暂停 3D 渲染与音乐输出，资源占用降至接近 `0%`。

---

## 💻 系统要求

| 项目 | 最低要求 | 推荐配置 |
| --- | --- | --- |
| 操作系统 | Windows 10 (1903+) 64 位 | Windows 10 / 11 64 位 |
| 图形接口 | 支持 DirectX 12 的集成或独立显卡 | 任意现代 Intel / AMD / NVIDIA 核显或独显 |
| 内存占用 | 运行工作集约 80 ~ 140 MB | — |
| 外部运行库 | **无需安装 .NET / VC++ / Java**（单文件原生静态链接） | — |

---

## 🚀 快速开始

### 方式一：使用安装程序（推荐）
1. 从本仓库 **Releases** 页面下载 `XiaoruDesktopDynamicTools_Setup_v0.3.0.exe`。
2. 双击运行中文安装向导（安装至当前用户目录 `%LOCALAPPDATA%\Programs\XiaoruDesktopDynamicTools`，无需管理员权限）。
3. 可按需勾选「创建桌面快捷方式」与「Windows 开机自动启动（静默缩入系统托盘）」。
4. 安装完成后自动运行并展开迷你控制面板。

### 方式二：绿色便携版
1. 下载 `XiaoruDesktopDynamicTools_Portable_v0.3.0.zip` 并解压到任意目录。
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
├── .gitignore                                 # Git 忽略规则（自动排除编译缓存与大素材）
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
    │   ├── panel.rs                           # Bing 风格迷你托盘控制面板 (egui + wgpu)
    │   ├── tray.rs                            # 系统托盘图标与右键菜单控制器
    │   ├── renderer.rs                        # DirectX 12 离屏 3D 人偶渲染器
    │   ├── shader.wgsl                        # 三点棚拍光照与预乘 Alpha 着色器
    │   ├── dcomp.rs                           # Win32 LayeredPresenter 透明合成与系统工具
    │   ├── ffi.rs                             # Rust <-> Zig 安全 FFI 句柄与贴图解析
    │   ├── audio.rs                           # WASAPI 音频播放器与 MPEG 帧时长扫描器
    │   ├── choreo.rs                          # .dsq 整曲节拍编舞同步引擎
    │   ├── state.rs                           # JSON 持久化配置与资产目录扫描索引
    │   └── wallpaper.rs                       # 系统壁纸应用与海量图库无重复轮播队列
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
