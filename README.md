# 舞韵壁纸与桌面人偶 (xiaoru-Desktop-Dynamic-Tools / DancerWallpaper)

面向 **Windows 10 / 11** 的轻量级 **桌面壁纸轮播 + 3D 音乐跳舞人偶** 工具，采用 **Rust + Zig** 双语言内核，Bing Wallpaper 风格系统托盘迷你面板，低内存/低 CPU 占用，完整兼容经典 `.dcz / .dco / .dmp / .dsq / .emp` 资产格式。

## 当前版本：`v0.3.0`

### 核心功能
- **桌面透明 3D 跳舞人偶**
  - DirectX 12 离屏渲染（`wgpu`）+ Win32 `WS_EX_LAYERED` 逐像素 Alpha 透明合成，背景自动鼠标穿透，支持左键拖动、滚轮缩放、右键唤出面板。
  - **Zig SIMD 骨骼蒙皮内核**（`doll_core`）：纯 Zig 解析 `.dcz / .dco / .dmp / .dsq / .emp`，19 骨骼正向运动学与 SLERP 蒙皮约 `0.03 ms/帧`。
- **舞曲音乐与 `.dsq` 整曲节拍编舞（v0.3.0）**
  - 内置 WASAPI 低占用音频播放引擎（`rodio` + `symphonia`），支持 `.mp3 / .wav / .flac / .ogg / .m4a` 及老版加密舞曲 `.emp` 内存实时解密。
  - 解析 `.dsq` 整曲编舞时间轴并按 `PoolID` 加载动作库，依据音频播放进度与精确帧时长自动锁拍同步，支持搜索切歌、导入外部 `.dsq` / 本地音乐、自动连播、音量与静音控制。
- **海量图片壁纸轮播**
  - 后台异步递归扫描大目录，无重复随机/顺序轮播，支持填充/适应/拉伸/居中/跨区 5 种适配模式及大图解码后工作集内存回收。
- **低占用与全屏自动暂停**
  - 支持 `15 / 30 / 60 FPS` 节能档位，全屏游戏/视频时自动暂停渲染与音乐。

## 目录结构
- `project_dancer_wallpaper/` — Rust + Zig 主工程与 Inno Setup 安装脚本
  - `src/` — Rust 托盘、Bing 风格 `egui` 面板、DX12 渲染、WASAPI 音频、`.dsq` 编舞、壁纸轮播
  - `zig/` — Zig 0.15 `doll_core` 资产解析与 SIMD 蒙皮静态库
  - `installer/` — Inno Setup 6 安装脚本与使用说明
- `reference_legacy_app/` — 逆向分析与架构设计文档
  - `ARCHITECTURE_AND_FRAMEWORK_DOC.md` — 旧版应用架构分析
  - `DESKTOP_DANCER_DESIGN_RUST_HASKELL_ZIG.md` — 多语言重构设计方案
  - `LEGACY_ASSET_FORMATS_SPEC.md` — `.dcz/.dco/.dmp/.dsq/.emp` 二进制格式规范

## 本地构建
环境要求：Rust (`1.91+` MSVC)、Zig (`0.15.2`)、Inno Setup 6（可选，用于打安装包）。

```powershell
cd project_dancer_wallpaper
cargo test
cargo build --release
```
