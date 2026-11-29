# 「新·桌面跳舞玩偶」完整开发文档（Rust × Haskell × Zig 三语言协同架构）

> **设计依据**：[ARCHITECTURE_AND_FRAMEWORK_DOC.md](./ARCHITECTURE_AND_FRAMEWORK_DOC.md)（iDance D-Player / MySprite 逆向技术分析）  
> **目标平台**：Windows 10（1809+）/ Windows 11（x64，可扩展 ARM64）  
> **核心目标**：
> 1. 彻底根治原版软件在 Windows 10/11 上的全部失效根因（DWM 伪透明冲突、OpenGL 1.1 16 位像素格式、`HKLM KEY_ALL_ACCESS` 权限失败、DPI 错位、ASPack 误报、ANSI 路径乱码、旧音频与 VFW 失效）。
> 2. **完整支持导入原应用的人物、舞台、动作与皮肤资产**（`Characters/` `.dcz/.dco/.cfg/*.txt`、`Stages/` `.dsz`、`Sequences/` `.dsq/.dmp/.dcp`、`Sounds/` `.mp3/.emp`、`Skins/` `Skin.txt/.rgn/.sgn`、`Languages/`）。
> 3. **完整支持导入视频**：同时支持 **① MV/舞蹈视频同步播放与舞台大屏/透明视频玩偶（含实时绿幕抠像）**，以及 **② 视频转 3D 动作（Video-to-Motion 姿态提取与骨骼重定向）**，让原版 `.dcz` 人物或现代 VRM/glTF 人物直接跳出视频中的同款舞蹈。
> 4. **充分发挥 Rust、Haskell、Zig 三种语言的独有特性**，按各自最不可替代的能力分层协作，而非机械混用。

> [!IMPORTANT]
> **逆向边界与代码说明**：原版专有二进制格式（`.dcz/.dsz/.dsq/.dmp/.dcp/.emp`）已定位入口与部分魔数/结构（见原文档 §4、§7.2），其完整逐字段规范将在 M4 里程碑结合 REA/Ghidra 补齐，文中相关字段已标注"待逆向确认"。文档中的代码示例为工程蓝图级实现，第三方库（如 `wgpu`、Zig `std`、`windows-rs`）API 请以 §11 锁定的具体版本为准。

---

## 目录

1. [三语言职责划分与特性矩阵](#1-三语言职责划分与特性矩阵)
2. [旧版 Win10/11 缺陷 → 新架构根治对照表](#2-旧版-win1011-缺陷--新架构根治对照表)
3. [系统总体架构与数据流](#3-系统总体架构与数据流)
4. [统一中间表示（IR）：衔接遗留资产、现代资产与视频](#4-统一中间表示ir衔接遗留资产现代资产与视频)
5. [Zig 层开发规范：遗留二进制解码 + 视频像素/骨骼 SIMD 引擎](#5-zig-层开发规范遗留二进制解码--视频像素骨骼-simd-引擎)
6. [Rust 层开发规范：Win10/11 运行时、渲染、视频管线与 AI 姿态推理](#6-rust-层开发规范win1011-运行时渲染视频管线与-ai-姿态推理)
7. [Haskell 层开发规范：编舞 DSL、视频动作节拍编排与可执行规范](#7-haskell-层开发规范编舞-dsl视频动作节拍编排与可执行规范)
8. [导入能力详解：原应用人物/动作 + 视频导入双管线](#8-导入能力详解原应用人物动作--视频导入双管线)
9. [跨语言边界与通信协议（C ABI + JSONL/CBOR + Dhall）](#9-跨语言边界与通信协议c-abi--jsonlcbor--dhall)
10. [工程目录、统一构建与测试策略](#10-工程目录统一构建与测试策略)
11. [依赖版本锁定、安全加固与 Windows 打包发布](#11-依赖版本锁定安全加固与-windows-打包发布)
12. [分阶段开发路线图与风险控制](#12-分阶段开发路线图与风险控制)

---

## 1. 三语言职责划分与特性矩阵

本架构严格遵守一条实时系统红线：**GC 语言不进入 60 FPS 渲染主循环与音频实时回调**。每种语言只做自己最有绝对优势的事情：

| 语言 | 承担模块 | 充分发挥的独有/核心语言特性 | 为何不可替代 |
| :--- | :--- | :--- | :--- |
| **Rust** | **桌面主程序 `doll.exe`**<br>• Win10/11 DirectComposition 透明窗体、穿透、DPI、托盘<br>• `wgpu`（D3D12）3D 渲染与透明视频合成<br>• WASAPI 音频播放/系统环回采集 + 节拍检测<br>• ONNX Runtime（DirectML）视频姿态推理调度<br>• 实时动画混合器与主时钟调度<br>• Media Foundation 视频导入（硬解）/ 导出 | • **所有权与借用**：FFI 资产/视频帧 RAII 零拷贝、零悬垂<br>• **`Send`/`Sync` 无畏并发**：无锁 SPSC 音视频管线编译期验证<br>• **Typestate（类型状态）**：强制渲染器/解码器状态流转合法<br>• **`enum + match` 穷尽检查**：播放/降级/异常状态无遗漏<br>• **`windows-rs` 原生 COM/Win32 投影**与丰富生态 | 桌面常驻程序要求低功耗、零 GC 卡顿、与 Win32/COM/D3D12/DirectML 深度交互，同时保持内存安全 |
| **Zig** | **底层二进制与计算引擎 `doll_core.lib` + `legacy2gltf.exe`**<br>• 原应用二进制解码（`.dcz/.dco/.dsz/.dmp/.dcp/.dsq/.emp/.rgn/.sgn`）<br>• MMD `.vmd/.pmx` 扩展导入<br>• 视频解码桥接（`zig cc` 静态构建精简 FFmpeg 解复用/软件解码兜底）<br>• 视频像素处理（NV12→预乘 BGRA、绿幕色键抠像）<br>• 视频姿态→3D 骨骼求解（One-Euro 滤波、四元数 IK/重定向、脚部防滑） | • **`comptime` 编译期反射**：结构定义即小端解析器、编译期生成 2 字节 Chunk 分发表与字节对齐断言<br>• **显式分配器（Arena / FixedBuffer）**：每个资产/每帧视频一个 Arena，整块 O(1) 释放、零碎片<br>• **`@Vector` 可移植 SIMD**：像素抠像、四元数 `nlerp`/SLERP、姿态滤波无手写汇编<br>• **`ReleaseSafe` 模式**：保留边界与整数溢出检查，安全解析不可信 20 年前旧文件与外部视频<br>• **零成本 C ABI 导出 + `zig cc/c++`** 统一编 C/C++ 依赖（FFmpeg/basis_universal） | 同时满足“贴近字节与硬件 SIMD”、“极简构建 C/C++ 多媒体依赖”和“安全解析旧二进制”，比 C/C++ 安全、比 Rust 过程宏更轻快 |
| **Haskell** | **编舞与语义层 `choreographer.exe` + `dancec.exe` + `legacy-text.exe`**<br>• **类型安全编舞 DSL**（组合旧 `.dmp`、现代动作、视频提取动作）<br>• **视频动作后处理编排**（自动找无缝循环点、对齐音乐节拍、切分乐句）<br>• **实时编舞大脑**（按音乐能量/主歌副歌/用户摸头互动实时规划未来 2–4 小节舞步）<br>• **遗留文本脚本解析器**（`Skin.txt`、`RoFace.txt` 材质动画、`.cfg` 多人队形、`dancemp3.txt`、`Languages/*.txt`）<br>• **可执行格式规范 + QuickCheck** 交叉验证 Zig 解码器 | • **GADT + 类型族（Type Families）**：编译期禁止同一肢体（如 `ArmL`）被两个并行动作同时占用；镜像操作同步变换类型级肢体集合<br>• **指称语义与代数组合（`Semigroup`/`Monoid`）**：舞蹈 = 精确有理数时间（`Rational`）到姿态的组合函数，永无浮点拍漂移<br>• **Template Haskell**：编译期扫描资产清单生成类型安全的动作常量<br>• **惰性求值 + STM**：无限编舞流按需生成，线程间无锁协调<br>• **Megaparsec 解析组合子**：优雅解析原版类 XML 与 `<tag>` 脚本<br>• **QuickCheck 属性测试**：自动生成极端字节流校验 Zig 解码器 | 编舞规划、节拍代数、文本脚本解析与格式形式化验证本质上是高度声明式与类型化的领域问题；独立子进程运行完全避开实时渲染的 GC 影响 |

---

## 2. 旧版 Win10/11 缺陷 → 新架构根治对照表

| 原文档根因 | 旧版实现（2002–2004） | 新版根治方案 | 承担语言 |
| :--- | :--- | :--- | :--- |
| **§5.1 DWM 合成器冲突** | `WS_EX_TRANSPARENT \| WS_POPUP`（无 `WS_EX_LAYERED`）+ `GetDC(Desktop)` + `BitBlt` + `GetDIBits` 上传 OpenGL 纹理 | **DirectComposition + DXGI `DXGI_ALPHA_MODE_PREMULTIPLIED` 交换链**（`WS_EX_NOREDIRECTIONBITMAP`），由 DWM 原生硬件透明合成，**彻底消除桌面回读、残影与黑框** | Rust |
| **§5.2 OpenGL 1.1 退化** | 16-bit 色深/深度、固定管线、`GL_SELECT` 拾取、`GL_WIN_swap_hint`、Matrox 补丁 | `wgpu`（D3D12 优先，Vulkan 兜底）；32-bit `Bgra8Unorm` + `Depth32Float` + 4×MSAA；Compute/Vertex GPU 蒙皮；**射线-胶囊体拾取** + 1/4 分辨率异步 Alpha 掩码穿透 | Rust |
| **§5.3 UAC 与注册表失败** | `KEY_ALL_ACCESS (0xF003F)` 读 `HKLM\...\CurrentVersion`；向安装目录写 `.rgn`/`.txt` | 零 `HKLM` 访问；数据/缓存/导入资产统一放 `%APPDATA%\DesktopDancer` 与 `%LOCALAPPDATA%\DesktopDancer`；开机自启走 `HKCU\...\Run` 或 MSIX `StartupTask`；`asInvoker` 权限 | Rust |
| **§5.4 高 DPI 错位** | 无 Manifest，坐标假设 96 DPI | 清单声明 `PerMonitorV2` + `longPathAware`；响应 `WM_DPICHANGED` 动态重建交换链与缩放逻辑坐标 | Rust |
| **§5.5 ASPack 误报/崩溃** | ASPack 压缩壳、RWX `.text`、无 ASLR/DEP/CFG/签名 | 原生编译不加壳；MSVC x64 默认 ASLR/DEP + `-C control-flow-guard`；Authenticode/MSIX 签名 | Rust + Zig |
| **§5.6 编码乱码** | 全线 `...A` ANSI API，GBK/EUC-KR/Shift-JIS 混合 | 全线 Unicode（Win32 `...W` / UTF-8）；导入旧目录时由 `encoding_rs` + `chardetng` 识别并转码 GBK/CP949/Shift-JIS | Rust + Zig + Haskell |
| **§5.6 音频与录屏失效** | Miles 6.0h / Xaudio 3.0.8 走 `WINMM waveOut`；VFW `avifil32` 录屏 | `cpal`（WASAPI 共享/环回）+ `symphonia` + 音频样本主时钟；**Media Foundation** 硬件解码与 H.264/WebM(VP9 α) 导出 | Rust + Zig |
| **§3.2 GDI 句柄泄漏** | `BalloonControllerClass` `CombineRgn` 中间 `HRGN` 未释放 | 移除所有 GDI 区域窗体；气泡提示与复古皮肤控制条均由 GPU 透明层绘制 | Rust |
| **§3.4 失效 DRM 与网络** | MD5 + MAC + `www.idance.co.kr` + 明文 SMTP + IE ActiveX | 彻底剥离失效联网与 ActiveX；保留本地离线导入与现代视频/分享包导出 | 全部 |

---

## 3. 系统总体架构与数据流

```mermaid
flowchart TB
    subgraph Inputs["用户可导入的三大输入源"]
        IN_LEG["① 原应用资产目录 (iDance / MySprite)<br/>Characters(.dcz/.dco/.cfg/.txt)<br/>Stages(.dsz) / Sequences(.dsq/.dmp/.dcp)<br/>Sounds(.mp3/.emp) / Skins(Skin.txt/.rgn)"]
        IN_MOD["② 现代 3D 资产<br/>VRM 1.0 / glTF 2.0 (.glb) / MMD (.pmx/.vmd)"]
        IN_VID["③ 视频文件<br/>MP4 / MKV / WebM(含Alpha) / MOV / AVI"]
    end

    subgraph ZigLayer["Zig 引擎层 (doll_core.lib + legacy2gltf.exe)"]
        Z_DEC["遗留二进制解码器<br/>comptime 布局解析 / ReleaseSafe / Arena"]
        Z_VID["视频帧解码兜底 & SIMD 像素引擎<br/>zig cc(FFmpeg) / NV12→预乘BGRA / 绿幕抠像"]
        Z_RET["SIMD 骨骼求解与重定向<br/>One-Euro 滤波 / IK四元数 / 脚部锁定"]
    end

    subgraph HaskellLayer["Haskell 语义与编舞层 (choreographer / dancec / legacy-text)"]
        H_TXT["Megaparsec 遗留文本解析<br/>RoFace.txt / Skin.txt / .cfg / Languages"]
        H_VPOST["视频动作分析器<br/>周期与无缝循环点检测 / 节拍对齐"]
        H_DSL["GADT+类型族 编舞 DSL<br/>肢体冲突编译期校验 / Template Haskell"]
        H_BRAIN["实时编舞大脑 (STM + 惰性流)<br/>结合音乐段落与交互提前 2-4 小节规划"]
        H_SPEC["可执行格式规范 + QuickCheck<br/>经 FFI 验证 Zig 解码器"]
    end

    subgraph RustLayer["Rust 实时运行时 (doll.exe)"]
        R_AI["ONNX Runtime (DirectML)<br/>视频 2D/3D 人体姿态估计"]
        R_WIN["Win10/11 平台层 (windows-rs)<br/>DirectComposition 真透明 / 穿透 / PerMonitorV2 / 托盘"]
        R_AUD["WASAPI 音频引擎 (cpal + symphonia + rustfft)<br/>文件/视频音轨/系统环回 + 主时钟 + 节拍段落检测"]
        R_ANIM["实时动画调度与混合器<br/>enum 状态机 / 交叉淡入淡出 / 射线拾取"]
        R_GPU["wgpu (D3D12) 渲染器<br/>3D GPU 蒙皮 + 帧动画贴图 + 舞台视频大屏 + 透明视频玩偶"]
    end

    IN_LEG --> Z_DEC
    IN_LEG -- "UTF-8 转码" --> H_TXT
    IN_MOD --> R_GPU
    IN_VID --> Z_VID
    Z_VID -- "模式A: 视频纹理/绿幕透明帧" --> R_GPU
    Z_VID -- "模式B: RGB 帧" --> R_AI
    R_AI -- "3D 关节点序列" --> Z_RET
    Z_RET -- "统一动作 IR (.dmot)" --> H_VPOST
    Z_DEC -- "统一模型/动作 IR (.glb/.dmot)" --> R_ANIM
    H_TXT -- "材质动画/队形/皮肤 JSON" --> R_GPU
    H_VPOST --> H_DSL
    H_DSL --> H_BRAIN
    R_AUD -- "Beat / Section / 互动事件" --> H_BRAIN
    H_BRAIN -- "JSONL Cue 计划" --> R_ANIM
    R_AUD -- "AtomicU64 主时钟" --> R_ANIM
    R_ANIM --> R_GPU
    R_GPU --> R_WIN
    H_SPEC -. "测试期 FFI 校验" .-> Z_DEC
```

---

## 4. 统一中间表示（IR）：衔接遗留资产、现代资产与视频

为了把 **iDance 老资产**、**VRM/glTF 现代资产**、以及 **从视频中提取的动作与视频玩偶** 统一到一个渲染与编舞管线，项目定义 4 种轻量标准化本地资产（均存储在 `%APPDATA%\DesktopDancer\library\`）：

| 资产类型 | 扩展名 | 底层格式 | 内容说明 |
| :--- | :--- | :--- | :--- |
| **角色/舞台包** | `.glb` + `.mat.json` | 标准 glTF 2.0 + 附属材质脚本 | 网格、标准人形骨架映射表（Humanoid Bone Map）、贴图（PNG/KTX2）；`.mat.json` 保存由原 `RoFace.txt` 转换而来的毫秒级贴图帧动画与采样选项 |
| **动作片段** | `.dmot` | 紧凑二进制（或 glTF Animation） | 统一映射至 **Humanoid 24+ 骨骼标准**的 TRS 四元数序列 + 元数据（来源：`legacy_dmp` / `video_mocap` / `vmd`、原生 BPM、拍数、占用肢体掩码、建议循环区间） |
| **编舞时间线** | `.dance` | JSON / CBOR | 由 Haskell `dancec` 或 `.dsq` 导入生成：含节拍图（Tempo Map）、多角色队形（源自 `.cfg`）、动作 Cue 列表、镜头关键帧（源自 `.dcp`）、关联音频/MV 视频路径 |
| **视频玩偶/舞台包** | `.vdoll.json` | JSON 元数据 + 原视频引用 | 声明视频模式（`alpha_overlay` 透明视频玩偶 / `chroma_key` 绿幕抠像参数 / `stage_screen` 舞台背景屏 / `mv_sync` 伴奏同步）及起止时间、BPM 偏移 |

---

## 5. Zig 层开发规范：遗留二进制解码 + 视频像素/骨骼 SIMD 引擎

### 5.1 Zig 模块清单

* `zig/src/binio.zig`：`comptime` 小端二进制反序列化与魔数校验。
* `zig/src/chunks.zig`：`comptime` 2 字节 Chunk 标签分发表（适配原文档 `FUN_00433b80` 分块格式）。
* `zig/src/formats/`：
  * `rgn.zig`：`.rgn` / `.sgn`（已确认完整结构：24B `ctime` + `RGNDATA` 块）。
  * `dcz.zig` / `dsz.zig` / `dco.zig`：角色/舞台/道具 3D 网格与骨骼解码（基于 `FUN_00424a10`，版本 `0x81–0x85`）。
  * `dmp.zig` / `dcp.zig` / `dsq.zig`：动作池（`"MP\x01"`）、镜头池（`"CP\x01"`）、舞曲序列解码。
  * `emp.zig`：加密音频流解密（还原为标准 MP3 交 Rust `symphonia`）。
  * `vmd.zig`：MMD 动作导入（可选扩充）。
* `zig/src/video/chroma_simd.zig`：基于 `@Vector` SIMD 的 **NV12 → 预乘 BGRA**、**绿幕色键抠像与溢色抑制**。
* `zig/src/mocap/retarget_simd.zig`：基于 `@Vector` SIMD 的 **One-Euro 滤波器**、**3D 关键点 → 骨骼四元数重定向** 与 **脚部落地防滑（Foot Lock）**。
* `zig/src/ffi.zig`：对 Rust / Haskell 导出的统一 C ABI（`doll_core.lib`）。
* `zig/tools/legacy2gltf.zig`：独立批量转换 CLI。

### 5.2 发挥 Zig 特性一：`comptime` 类型反射与编译期布局验证

```zig
// zig/src/binio.zig (Zig 0.14.x)
const std = @import("std");
const builtin = @import("builtin");

pub fn readLe(comptime T: type, reader: anytype) !T {
    const info = @typeInfo(T);
    comptime {
        if (info != .@"struct" or info.@"struct".layout != .@"extern")
            @compileError(@typeName(T) ++ " 必须是 extern struct 以保证跨 ABI 字节布局");
    }
    var val: T = undefined;
    try reader.readNoEof(std.mem.asBytes(&val));
    if (builtin.cpu.arch.endian() == .big) std.mem.byteSwapAllFields(T, &val);
    return val;
}

pub fn ChunkDispatcher(comptime table: anytype) type {
    return struct {
        pub fn dispatch(ctx: anytype, reader: anytype) !void {
            while (true) {
                var tag: [2]u8 = undefined;
                reader.readNoEof(&tag) catch |e| switch (e) {
                    error.EndOfStream => return,
                    else => return e,
                };
                // 编译期展开为常量分支，无运行时哈希开销
                inline for (std.meta.fields(@TypeOf(table))) |f| {
                    if (std.mem.eql(u8, &tag, f.name)) {
                        try @field(table, f.name)(ctx, reader);
                        break;
                    }
                } else return error.UnknownChunkTag;
            }
        }
    };
}
```

### 5.3 发挥 Zig 特性二：`@Vector` SIMD 视频绿幕抠像 + 预乘 Alpha（用于视频玩偶导入）

当用户导入一段“绿幕/蓝幕真人或虚拟人跳舞视频”作为桌面玩偶时，Zig 以 8 像素宽 SIMD 向量直接在 CPU/缓存中完成 **YUV/RGBA → 色度距离抠像 → 边缘溢色抑制 → DComp 预乘 BGRA**，单帧 1080p 处理时间可压至毫秒级：

```zig
// zig/src/video/chroma_simd.zig
const std = @import("std");

const F8 = @Vector(8, f32);
const U8x8 = @Vector(8, u8);

pub const ChromaParams = extern struct {
    key_cb: f32,      // 幕布目标色度 Cb（标准绿幕约 -0.17）
    key_cr: f32,      // 幕布目标色度 Cr（标准绿幕约 -0.33）
    tola: f32,        // 完全透明阈值
    tolb: f32,        // 完全不透明阈值
    spill: f32,       // 绿边溢色抑制强度 [0..1]
};

/// 输入 RGBA8，原地输出供 DirectComposition 直接使用的预乘 BGRA8
pub fn chromaKeyPremulBgra8(pixels: []u8, p: ChromaParams) void {
    const inv_span: F8 = @splat(1.0 / @max(p.tolb - p.tola, 1e-4));
    const tola_v: F8 = @splat(p.tola);
    const kcb: F8 = @splat(p.key_cb);
    const kcr: F8 = @splat(p.key_cr);
    const zero: F8 = @splat(0.0);
    const one: F8 = @splat(1.0);
    const s255: F8 = @splat(255.0);

    var i: usize = 0;
    while (i + 32 <= pixels.len) : (i += 32) {
        var r: F8 = undefined;
        var g: F8 = undefined;
        var b: F8 = undefined;
        inline for (0..8) |lane| {
            r[lane] = @as(f32, @floatFromInt(pixels[i + lane * 4 + 0])) / 255.0;
            g[lane] = @as(f32, @floatFromInt(pixels[i + lane * 4 + 1])) / 255.0;
            b[lane] = @as(f32, @floatFromInt(pixels[i + lane * 4 + 2])) / 255.0;
        }
        // BT.709 Cb / Cr
        const cb = @as(F8, @splat(-0.1146)) * r + @as(F8, @splat(-0.3854)) * g + @as(F8, @splat(0.5)) * b;
        const cr = @as(F8, @splat(0.5)) * r + @as(F8, @splat(-0.4542)) * g + @as(F8, @splat(-0.0458)) * b;
        const dist = @sqrt((cb - kcb) * (cb - kcb) + (cr - kcr) * (cr - kcr));
        const alpha = @min(one, @max(zero, (dist - tola_v) * inv_span));

        // 绿幕溢色抑制：将超出 R/B 均值的绿色拉回
        const rb_avg = (r + b) * @as(F8, @splat(0.5));
        const g_clean = g - @max(zero, g - rb_avg) * @as(F8, @splat(p.spill));

        // 预乘 Alpha 并按 BGRA 写回
        const b_pm = b * alpha * s255;
        const g_pm = g_clean * alpha * s255;
        const r_pm = r * alpha * s255;
        const a_u8 = alpha * s255;
        inline for (0..8) |lane| {
            pixels[i + lane * 4 + 0] = @intFromFloat(b_pm[lane]);
            pixels[i + lane * 4 + 1] = @intFromFloat(g_pm[lane]);
            pixels[i + lane * 4 + 2] = @intFromFloat(r_pm[lane]);
            pixels[i + lane * 4 + 3] = @intFromFloat(a_u8[lane]);
        }
    }
}
```

### 5.4 发挥 Zig 特性三：视频姿态 → 3D 骨骼重定向（One-Euro 滤波 + 四元数求解）

视频姿态估计模型输出的 3D 关节点往往存在高频抖动，无法直接驱动 3D 玩偶。Zig 使用 **Arena 分配器 + `@Vector(4, f32)`** 一次性完成：
1. **One-Euro Filter**：静止时强平滑（消除抖动）、快速甩手/踢腿时低延迟（不拖影）。
2. **向量到四元数（From-To Quaternion）与层级父空间变换**：把世界空间骨段方向（如 `Shoulder → Elbow`）转换为局部关节旋转四元数，写入统一 `.dmot` 格式，使**同一段视频提取的动作可同时驱动原版 `.dcz` 角色与现代 VRM/glTF 角色**。
3. **脚部防滑锁定（Foot Locking）**：检测脚踝速度低于阈值时锚定 XZ 平面坐标，防止玩偶“太空步”滑行。

```zig
// zig/src/mocap/retarget_simd.zig
const std = @import("std");
const V4 = @Vector(4, f32); // [x, y, z, w]

pub fn quatFromTo(u_in: V4, v_in: V4) V4 {
    const u = normalize3(u_in);
    const v = normalize3(v_in);
    const d = dot3(u, v);
    if (d < -0.9999) return .{ 0, 1, 0, 0 }; // 180° 退化保护
    const c = cross3(u, v);
    const q = V4{ c[0], c[1], c[2], 1.0 + d };
    const len = @sqrt(@reduce(.Add, q * q));
    return q / @as(V4, @splat(len));
}

pub fn nlerp(a: V4, b_in: V4, t: f32) V4 {
    const b = if (@reduce(.Add, a * b_in) < 0) -b_in else b_in;
    const q = a + (b - a) * @as(V4, @splat(t));
    const len = @sqrt(@reduce(.Add, q * q));
    return q / @as(V4, @splat(len));
}
```

### 5.5 发挥 Zig 特性四：显式 Arena 分配器与安全 C ABI

每个从磁盘加载的遗留角色/动作或视频重定向结果，全部在一个独立 `std.heap.ArenaAllocator` 内分配，导出不透明 `handle: ?*anyopaque` 给 Rust 的 `Drop` 一次释放；以 **`-Doptimize=ReleaseSafe`** 构建，保证解析 20 年前损坏的 `.dcz/.dmp` 文件时只返回 `DollStatus` 错误码而不发生内存越界。同时借助 **`zig cc`** 统一编译可选 C/C++ 组件（精简 FFmpeg 解码器、Basis Universal KTX2 压缩器），无需在开发者机器上配置复杂 MSYS2/vcpkg 环境。

---

## 6. Rust 层开发规范：Win10/11 运行时、渲染、视频管线与 AI 姿态推理

### 6.1 Workspace 划分

| Crate | 核心职责 | 关键依赖 |
| :--- | :--- | :--- |
| `doll-platform` | DirectComposition 真透明窗体、点击穿透、PerMonitorV2 DPI、全屏检测、托盘与自启动 | `windows`（windows-rs） |
| `doll-render` | `wgpu`（D3D12）渲染器：3D GPU 蒙皮、材质帧动画（原 `RoFace.txt`）、舞台视频大屏纹理、透明视频玩偶图层、阴影与雪花粒子 | `wgpu`、`glam`、`bytemuck` |
| `doll-video` | **视频导入子系统**：Windows Media Foundation（DXVA/D3D11VA 硬解）为主、Zig FFmpeg 兜底；帧队列与音画同步；透明 WebM(VP9 α) 与绿幕模式 | `windows`、`rtrb`、`doll-core-sys` |
| `doll-mocap` | **视频转动作子系统**：ONNX Runtime（DirectML GPU 加速）运行人体检测 + 3D 姿态估计模型（如 RTMPose3D / MotionBERT 轻量化模型），将关节点送 Zig 重定向 | `ort`（DirectML EP）、`ndarray`、`doll-core-sys` |
| `doll-audio` | WASAPI 播放（本地音频 & 视频音轨）+ **WASAPI Loopback 系统声音监听** + 频谱通量节拍与段落检测 + `AtomicU64` 音频主时钟 | `cpal`、`symphonia`、`rustfft`、`rtrb` |
| `doll-anim` | 统一骨架、动作混合树（支持上下半身分层混合）、Cue 调度器、射线-胶囊体交互拾取 | `glam` |
| `doll-assets` | glTF 2.0 / VRM 1.0 / `.dmot` / `.dance` / `.vdoll.json` 加载、KTX2 纹理、GBK/CP949/Shift-JIS 自动转码 | `gltf`、`image`、`ktx2`、`encoding_rs`、`chardetng` |
| `doll-core-sys` | Zig `doll_core.lib` 安全 RAII 封装（绑定借用生命周期） | `build.rs` 调用 `zig build` |
| `doll-protocol` | Rust ↔ Haskell 协议结构体（`serde` + golden 对拍） | `serde`、`serde_json` |
| `doll-app` | 主循环、`egui` 设置与导入向导窗口、Job Object 托管 `choreographer.exe`、Dhall 配置、Fluent 本地化 | `tray-icon`、`muda`、`egui-wgpu`、`serde_dhall`、`fluent-bundle` |

### 6.2 发挥 Rust 特性一：DirectComposition 真透明窗体 + Typestate 渲染生命周期

1. **窗口样式（彻底解决 §5.1）**：
   * `WS_POPUP` + `WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE`。
   * `IDCompositionDevice → CreateTargetForHwnd → CreateVisual`，绑定 `wgpu::Surface`（D3D12 后端，`CompositeAlphaMode::PreMultiplied`）。
   * 3D 角色着色器与视频玩偶着色器均输出**预乘 Alpha** `vec4(rgb * a, a)`，DWM 直接按逐像素 Alpha 硬件合成，**桌面零回读、零残影、零黑边**。
2. **Typestate 编译期状态机**：
   ```rust
   pub struct Uninit;
   pub struct DeviceReady;
   pub struct SurfaceBound;

   pub struct Renderer<S> { inner: RendererInner, _state: PhantomData<S> }
   impl Renderer<Uninit> {
       pub async fn new_low_power() -> Result<Renderer<DeviceReady>> { /* LowPower 优先核显 */ }
   }
   impl Renderer<DeviceReady> {
       pub fn bind_dcomp(self, visual: DCompVisual) -> Result<Renderer<SurfaceBound>> { /* ... */ }
   }
   impl Renderer<SurfaceBound> {
       /// 只有完成设备初始化且绑定了 DComp 表面的渲染器才暴露渲染接口
       pub fn render_frame(&mut self, scene: &RenderScene) -> Result<()> { /* ... */ }
   }
   ```
3. **点击穿透 + 3D 交互拾取（替代 `GL_SELECT`）**：
   * 1/4 分辨率 `R8Unorm` Alpha 覆盖掩码通过双缓冲 Staging Buffer 异步回读（零管线停顿），透明像素自动切换 `WS_EX_TRANSPARENT` 使鼠标穿透到下层窗口；不透明区域拦截点击，再用 **CPU 射线-胶囊体求交** 判断点击部位（头/躯干/四肢），发 `{"t":"interact","part":"Head","kind":"pat"}` 给 Haskell 编舞大脑触发回应动作。

### 6.3 发挥 Rust 特性二：所有权驱动的无锁音视频与推理流水线

* **音频实时线程**：`rtrb::RingBuffer<f32>` 的 `Consumer` 被 `move` 进 WASAPI 回调（不可 `Clone`），Rust 类型系统静态证明单消费者无数据竞争；回调内零分配、零锁，更新 `AtomicU64` 作为全局唯一主时钟。
* **视频播放管线（零拷贝优先）**：
  * Windows 10/11 优先使用 **Media Foundation `IMFSourceReader`（开启 `MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS` + D3D11 Device Manager）** 硬件解码 H.264/HEVC/AV1/VP9，解出的帧经无锁队列按音频主时钟 PTS 提交给渲染器；若遇到 Media Foundation 不支持的封装/编码（如带 Alpha 的 WebM VP9 或老旧 AVI），自动回退到 Zig 封装的 FFmpeg 软解并由 Zig SIMD 输出预乘 BGRA。
* **视频转动作管线（异步离线/半实时任务）**：
  * 导入视频提取动作时，Rust 在独立任务线程中按抽帧步长（30 FPS）将帧送入 `ort`（**ONNX Runtime + DirectML Execution Provider**，自动利用 Win10/11 上的 AMD/NVIDIA/Intel GPU 加速推理），解出 3D 关键点数组 → 零拷贝切片传入 Zig `doll_mocap_retarget` → 产出 `.dmot` 动作文件并提交给 Haskell 做节拍对齐与循环切片。

### 6.4 发挥 Rust 特性三：`enum` 穷尽状态机驱动的多模式玩偶渲染

一个玩偶实例可以是 **3D 角色模式（原版 `.dcz` / VRM / glTF）**、**透明视频玩偶模式** 或 **3D 角色 + 视频舞台大屏混合模式**，全部由强类型 `enum` 表达：

```rust
pub enum DollVisual {
    /// 3D 角色（来源：原版 .dcz 转换、VRM 1.0、glTF 2.0）
    Model3D {
        rig: GpuSkinnedRig,
        mat_anims: Vec<MaterialFlipbook>, // 复现原 RoFace.txt 眨眼/口型贴图切换
        stage_video: Option<VideoTextureSlot>, // 可选：将导入视频映射到 3D 舞台大屏
    },
    /// 透明视频玩偶（来源：VP9/HEVC Alpha 视频 或 绿幕视频实时抠像）
    VideoSprite {
        decoder: VideoStreamHandle,
        chroma: Option<ChromaParams>,     // None 表示原生 Alpha 通道
        sync_audio: bool,
    },
}
```

### 6.5 Windows 10/11 系统礼仪与低功耗策略

* **DPI 自适应**：清单声明 `PerMonitorV2`，监听 `WM_DPICHANGED` 自动按比例缩放。
* **全屏游戏/演示自动休眠**：定时轮询 `SHQueryUserNotificationState`，检测到全屏 D3D 游戏或 PPT 演示时自动暂停渲染与视频解码、隐藏窗体，避免抢占 GPU 与遮挡画面。
* **智能帧率**：跳舞/视频播放 60 FPS（或匹配视频原生帧率）、待机呼吸 24 FPS、锁屏/最小化 0 FPS。
* **子进程安全托管**：Haskell `choreographer.exe` 以 `CREATE_NO_WINDOW` 启动并绑定 Win32 **Job Object**（`JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`），主程序异常退出时系统内核自动清理子进程，绝不留僵尸进程。

---

## 7. Haskell 层开发规范：编舞 DSL、视频动作节拍编排与可执行规范

### 7.1 发挥 Haskell 特性一：GADT + 类型族 —— 编译期杜绝肢体冲突

无论动作来自 **原版 `Motion Pool/*.dmp`**、**现代 glTF/VRM** 还是 **从视频中提取的 `.dmot`**，在编舞层都是统一的 `Move (ps :: [BodyPart])`：

```haskell
{-# LANGUAGE DataKinds, GADTs, TypeFamilies, TypeOperators, UndecidableInstances #-}
module Choreo.DSL where

import Data.Kind (Constraint)
import GHC.TypeLits (TypeError, ErrorMessage(..))

data BodyPart = Head | Torso | ArmL | ArmR | LegL | LegR

type family NotIn (x :: BodyPart) (ys :: [BodyPart]) :: Constraint where
  NotIn x '[]       = ()
  NotIn x (x ': ys) = TypeError ('Text "肢体冲突：" ':<>: 'ShowType x ':<>: 'Text " 不能同时运行两个并行动作")
  NotIn x (y ': ys) = NotIn x ys

type family Disjoint (xs :: [BodyPart]) (ys :: [BodyPart]) :: Constraint where
  Disjoint '[]       ys = ()
  Disjoint (x ': xs) ys = (NotIn x ys, Disjoint xs ys)

type family Swap (x :: BodyPart) :: BodyPart where
  Swap ArmL = ArmR; Swap ArmR = ArmL
  Swap LegL = LegR; Swap LegR = LegL
  Swap p    = p

type family MirrorParts (xs :: [BodyPart]) :: [BodyPart] where
  MirrorParts '[]       = '[]
  MirrorParts (x ': xs) = Swap x ': MirrorParts xs

newtype Beats = Beats Rational deriving newtype (Eq, Ord, Num, Fractional, Show)

data Move (ps :: [BodyPart]) where
  Clip   :: ClipId -> Beats -> Move ps
  Seq    :: Move ps -> Move ps -> Move ps
  Par    :: Disjoint ps qs => Move ps -> Move qs -> Move (ps ++ qs)
  Mirror :: Move ps -> Move (MirrorParts ps)
  Speed  :: Rational -> Move ps -> Move ps
  Repeat :: Int -> Move ps -> Move ps

-- 例：将“从抖音/MV视频提取的上半身手势舞”与“原版 iDance Motion Pool 下半身鬼步”合法叠加！
-- 上半身 '[Head, Torso, ArmL, ArmR] 与 下半身 '[LegL, LegR] 互斥 -> 编译通过！
hybridDance = Par videoUpperBodyClip legacyDmpFootwork
```

### 7.2 发挥 Haskell 特性二：视频提取动作的纯函数式节拍对齐与无缝循环切片

真人跳舞视频提取出的原始 `.dmot` 动作通常存在“开头站立发呆 2 秒”、“结尾走开”、“与新配乐 BPM 不一致”等问题。Haskell 以**纯函数管道 + 精确 `Rational` 有理数节拍**完成智能化清洗与切片：

```haskell
module Choreo.VideoPost (LoopWindow(..), findBestLoop, alignToBeats) where

-- | 姿态相似度代价函数（纯函数，易于 QuickCheck 验证对称性与边界）
-- 综合关节四元数夹角距离与角速度连续性，自动找出视频动作中最适合循环的 [start, end] 拍区间
findBestLoop
  :: Beats                -- ^ 目标循环拍数（如 8 拍 / 16 拍）
  -> Double               -- ^ 视频原生 BPM（由 Rust 音轨节拍分析给出）
  -> Vector PoseSummary   -- ^ 抽样姿态序列
  -> LoopWindow
findBestLoop targetBeats nativeBpm poses = ...

-- | 将任意视频动作精确拉伸对齐到目标音乐节拍网格（使用 Rational 避免累计漂移）
alignToBeats :: Rational -> Rational -> Move ps -> Move ps
alignToBeats sourceBpm targetBpm = Speed (targetBpm / sourceBpm)
```

### 7.3 发挥 Haskell 特性三：Template Haskell + 惰性无限流 + STM 编舞大脑

* **Template Haskell**：`$(clipsFromManifest "assets/manifest.json")` 在编译预制舞蹈时自动根据角色库、旧 `.dmp` 池与视频提取库生成强类型绑定，引用不存在的动作直接编译报错。
* **惰性流 + STM（`choreographer.exe`）**：
  * 从旧版 `Sequences/*.dsq` 中统计动作转移概率（马尔可夫链），构造惰性无限编舞流 `danceStream :: StdGen -> Style -> MusicState -> [Move Whole]`。
  * 通过 `STM` 的 `TVar` + `check (barsAhead s < 4)` 监听 Rust 发来的播放进度、音乐段落（`intro`/`verse`/`chorus`/`drop`）与用户互动（摸头/拖拽），提前 2–4 小节生成 JSON Lines Cue 计划下发。
  * 启动参数：`-threaded -rtsopts "-with-rtsopts=-N2 --nonmoving-gc"`。

### 7.4 发挥 Haskell 特性四：Megaparsec 遗留文本解析器 + QuickCheck 可执行规范

1. **全量遗留文本解析（`legacy-text.exe`）**：
   * `RoFace.txt` / `stage.txt`（`<map>` / `<time>` / `<mipmap>` 贴图动画脚本）→ `.mat.json`（复现角色眨眼、表情变化与舞台闪烁）。
   * `Characters/*/.cfg`（多人站位坐标与缩放）→ 多玩偶同屏编队配置。
   * `Skins/*/Skin.txt`（类 XML 皮肤按钮与色键）→ 复古迷你控制条主题 JSON。
   * `Info/campos.txt`、`Info/dancemp3.txt`、`Languages/*.txt` → 摄像机预设、舞曲映射与 Fluent `.ftl`。
2. **可执行格式规范 + QuickCheck 验证 Zig**：
   * 为每一个已逆向的遗留格式（`.rgn`、`.dmp`、`.dcp`、`.dcz`）在 Haskell 中编写声明式参考编码器，通过 `foreign import ccall` 直接调用 Zig `doll_core.lib` 进行属性测试（往返一致性 + 任意截断/畸形字节绝不崩溃）。

---

## 8. 导入能力详解：原应用人物/动作 + 视频导入双管线

这是本软件最核心的产品能力，完整梳理两类导入的端到端工程流程：

### 8.1 管线一：导入原应用（iDance / MySprite）人物、舞台与动作

用户只需在设置界面点击 **「导入旧版 D-Player / MySprite 目录」**，或直接将 `.dcz` / `.cfg` / `.dsq` / `.dmp` 文件拖到玩偶窗口：

1. **编码与路径清洗（Rust `doll-assets`）**：扫描目录，用 `encoding_rs` + `chardetng` 自动修正 GBK / EUC-KR / Shift-JIS 文件名与文本内容，解决原版在 Win10/11 UTF-8 模式下乱码找不到文件的问题。
2. **二进制几何与动作解码（Zig `doll_core.lib`）**：
   * `.dcz` / `.dco` / `.dsz` → 解析顶点、法线、UV、材质索引与骨骼层次 → 转换并标准化为 **glTF 2.0 (`.glb`)**，同时自动生成与标准 Humanoid 骨架的映射表（**使旧角色也能跳现代动作和视频提取动作！**）。
   * `Motion Pool/*.dmp` & `Camera Pool/*.dcp` → 解析骨骼关键帧与镜头轨 → 经 Zig SIMD 四元数重定向转换为标准 `.dmot`（**使现代 VRM/glTF 角色也能跳原版 iDance 经典舞步！**）。
   * `Sounds/*.emp` → 解密还原为标准音频流。
3. **脚本与队形解析（Haskell `legacy-text.exe`）**：
   * 解析角色目录下 `RoFace.txt` 等材质脚本，保留眨眼/口型时间轴。
   * 解析 `Characters/*/.cfg` 多人组合队形，支持桌面同时召唤多只玩偶协同齐舞。
   * 解析 `Sequences/*.dsq` 编排关系，转换为 `.dance` 时间线并提取动作衔接统计供编舞大脑学习。
4. **索引入库**：所有转换产物写入 `%APPDATA%\DesktopDancer\library\` 并更新 `manifest.json`，**永不修改用户原始目录**。

### 8.2 管线二：导入视频（四大场景全覆盖）

用户可将本地 `.mp4` / `.mkv` / `.webm` / `.mov` / `.avi` 直接拖入软件，导入向导提供 **4 种模式**（支持组合使用）：

| 视频导入模式 | 用户效果 | 技术实现分工 |
| :--- | :--- | :--- |
| **模式 A：视频转 3D 动作（Video-to-Motion）** | 导入真人或虚拟主播跳舞视频，**让桌面的 3D 玩偶（包括导入的原版 `.dcz` 人物或 VRM 人物）直接学会并跳出同款舞蹈** | **Rust**（Media Foundation 抽帧 + ONNX Runtime DirectML 3D 姿态推理）→ **Zig**（SIMD One-Euro 平滑 + 向量→四元数骨骼重定向 + 脚部锁定 → `.dmot`）→ **Haskell**（自动裁切静止前后摇、找无缝循环点、对齐音乐 BPM → 写入动作库） |
| **模式 B：MV 同步伴奏模式** | 导入 MV 舞蹈视频，提取音轨并分析节拍/副歌，3D 玩偶**跟着 MV 同步起舞**（可选小窗悬浮同步播放原 MV） | **Rust**（Media Foundation 分离音轨 + WASAPI 主时钟 + `rustfft` 节拍检测）→ **Haskell**（按 MV 能量曲线与段落实时规划舞步） |
| **模式 C：视频舞台背景模式** | 把导入的视频作为 3D 舞台大屏动态贴图（类似演唱会 LED 大屏），玩偶在舞台前起舞 | **Rust**（Media Foundation 硬解帧上传 `wgpu` 纹理槽）+ 3D 舞台模型 UV 映射 |
| **模式 D：透明/绿幕视频玩偶模式** | 直接把带 Alpha 通道的 WebM/MOV 视频，或纯绿幕/蓝幕舞蹈视频作为**无边框透明视频玩偶**放在桌面跳舞 | **Zig**（FFmpeg 软解 Alpha 流或 `@Vector` SIMD 实时绿幕抠像 + 溢色抑制 + 预乘 BGRA）→ **Rust**（`wgpu` + DirectComposition 原生透明合成 + 点击穿透） |

> [!TIP]
> **视频转动作的体量与隐私优势**：全部姿态估计模型（如轻量级 ONNX 检测+3D 姿态模型，总大小约 30–60 MB）均通过 **Windows DirectML 在本地 GPU/NPU 离线推理**，无需上传视频到云端，也不依赖 Python/PyTorch 环境。

---

## 9. 跨语言边界与通信协议（C ABI + JSONL/CBOR + Dhall）

### 9.1 三条边界与稳定性约束

1. **Rust ↔ Zig（进程内静态链接 C ABI）**：
   * 目标三元组统一为 `x86_64-windows-msvc`，头文件由 `zig/include/doll_core.h` 显式维护。
   * 内存所有权铁律：**谁分配谁释放**；Zig 返回的结构体自带 `handle: ?*anyopaque`，Rust 侧通过 `struct LegacyAsset(RawView)` + `impl Drop` 保证 100% 释放且切片借用生命周期绑定 `&self`。
   * 错误传递统一走 `enum(c_int) DollStatus`（绝不跨 FFI 抛出异常或 panic）。
2. **Rust ↔ Haskell（子进程 stdio JSON Lines / 可切换 CBOR）**：
   * 启动握手交换 `protocol` 版本号与 `manifest.json` 路径；版本不匹配或子进程意外退出时，Rust 自动切换 `Brain::Fallback`（本地规则延续当前舞步），保证画面与声音 0 中断。
   * 所有节拍与倍速字段用有理数字符串（如 `"1/4"`, `"4/3"`）传输，避免浮点舍入误差。
3. **共享配置（Dhall）**：
   * `%APPDATA%\DesktopDancer\config.dhall` 统一存储窗口偏好、音频模式、绿幕色键参数、导入库路径与编舞风格；Haskell 校验 schema，Rust 通过 `serde_dhall` 直接反序列化。

### 9.2 核心 C ABI 概览（`zig/include/doll_core.h`）

```c
typedef enum { DOLL_OK=0, DOLL_IO=1, DOLL_BAD_MAGIC=2, DOLL_UNSUPPORTED=3, DOLL_OOM=4, DOLL_CORRUPT=5 } DollStatus;

// 1. 遗留资产解码（.dmp / .dcz / .emp / .rgn）
DollStatus doll_motion_load(const uint8_t* utf8_path, size_t len, MotionView* out);
DollStatus doll_character_to_glb(const uint8_t* src_utf8, size_t slen, const uint8_t* dst_utf8, size_t dlen);
DollStatus doll_emp_decrypt(const uint8_t* src, size_t len, ByteBufView* out);
void       doll_arena_free(void* handle);

// 2. 视频 SIMD 抠像与姿态重定向
void       doll_chroma_key_premul_bgra8(uint8_t* rgba_inout, size_t byte_len, ChromaParams params);
DollStatus doll_mocap_retarget(const float* joints3d_xyz, uint32_t frame_count, uint32_t joint_count,
                               float fps, float one_euro_min_cutoff, float one_euro_beta, MotionView* out);
```

---

## 10. 工程目录、统一构建与测试策略

### 10.1 Monorepo 目录结构

```text
desktop-dancer/
├─ Cargo.toml / rust-toolchain.toml
├─ crates/
│  ├─ doll-app/          # 主程序入口、托盘、egui 设置与导入向导、Job Object
│  ├─ doll-platform/     # DirectComposition、穿透、PerMonitorV2 DPI、全屏检测
│  ├─ doll-render/       # wgpu (D3D12) 渲染器、GPU 蒙皮、视频纹理与透明图层
│  ├─ doll-video/        # Media Foundation 硬解 + Zig FFmpeg 兜底 + 音画同步
│  ├─ doll-mocap/        # ONNX Runtime (DirectML) 视频 3D 姿态推理
│  ├─ doll-audio/        # WASAPI 播放 / Loopback + symphonia + 节拍段落检测
│  ├─ doll-anim/         # 骨架、分层混合器、Cue 调度器、射线拾取
│  ├─ doll-assets/       # glTF/VRM/.dmot/.dance/.vdoll + encoding_rs
│  ├─ doll-core-sys/     # Zig doll_core.lib 安全封装 + build.rs
│  └─ doll-protocol/     # Rust ↔ Haskell 共享协议类型
├─ xtask/                # cargo xtask build | test | package | import-legacy
├─ zig/
│  ├─ build.zig / build.zig.zon / include/doll_core.h
│  ├─ src/ (binio.zig, chunks.zig, ffi.zig, formats/*, video/*, mocap/*)
│  └─ tools/legacy2gltf.zig
├─ haskell/
│  ├─ cabal.project / choreo.cabal
│  ├─ src/Choreo/ (Core.hs, DSL.hs, TH.hs, VideoPost.hs, Compile.hs, Style.hs, Protocol.hs)
│  ├─ src/Legacy/ (MaterialScript.hs, SkinTxt.hs, FormationCfg.hs, LangPack.hs)
│  ├─ app/ (Choreographer.hs, Dancec.hs, LegacyText.hs)
│  └─ test/ (ZigFormatSpec.hs, VideoLoopSpec.hs, DSLLaws.hs, ProtocolGolden.hs)
├─ schema/               # config.dhall + protocol-golden/*.json
├─ models/               # 本地 ONNX 姿态估计模型清单与校验和（按需下载）
└─ assets/               # CC0 默认 3D 角色与预制舞蹈（不含原版版权资产）
```

### 10.2 一键构建与分层测试

* **统一命令（`cargo xtask`）**：
  1. `zig build -Doptimize=ReleaseSafe -Dtarget=x86_64-windows-msvc` → 生成 `doll_core.lib` 与 `legacy2gltf.exe`。
  2. `cabal build all` → 生成 `choreographer.exe`、`dancec.exe`、`legacy-text.exe`（并可运行链接 `doll_core.lib` 的 QuickCheck FFI 测试）。
  3. `cargo build --release` → 链接 `doll_core.lib` 生成 `doll.exe`。
* **关键测试维度**：
  * **Zig**：`zig build test` + `comptime` 布局断言 + 损坏旧文件/畸形视频帧模糊测试（`ReleaseSafe`）。
  * **Haskell**：QuickCheck 跨语言验证 Zig 解码器；DSL 代数定律（时长可加性、双重镜像恒等、肢体冲突反例 `should-not-typecheck`）；视频动作循环点检测属性测试；协议 Golden JSON 双向对拍。
  * **Rust**：确定性动画调度测试（模拟音频时钟）；ONNX 姿态推理与 Zig 重定向端到端烟雾测试；Win10 22H2 / Win11 24H2 多 DPI（100%/150%/200%）+ 多屏 + 全屏游戏 + 非管理员账户实机回归。

---

## 11. 依赖版本锁定、安全加固与 Windows 打包发布

* **工具链锁定**：
  * **Rust**：Stable（2024 Edition，`x86_64-pc-windows-msvc`），写入 `rust-toolchain.toml`。
  * **Zig**：锁定单一 `0.14.x` 小版本（写入 `build.zig.zon`），避免 1.0 前标准库变动。
  * **Haskell**：GHC `9.10.x` + `cabal.project.freeze`。
* **核心安全与系统合规**：
  * 不使用任何壳（严禁 UPX/ASPack）；开启 ASLR、DEP、Control Flow Guard（`RUSTFLAGS="-C control-flow-guard"`）；全部 `.exe` 进行 **Authenticode 签名**。
  * Manifest 声明：`asInvoker`、`PerMonitorV2`、`longPathAware`。
  * **打包形态**：首选 **MSIX**（原生支持无管理员安装、干净卸载、`StartupTask` 自启与商店/侧载分发）；备选按用户安装的便携 ZIP / MSI（装至 `%LOCALAPPDATA%\Programs\DesktopDancer`）。
* **版权合规提醒**：原版 iDance/MySprite 角色、舞台、音乐与动作版权归属 SpaceIllusion, Inc. 及原作者。软件仅提供“用户本地已有资源的格式导入器”，公开发行包仅内置 CC0/明确授权的默认 VRM/glTF 角色与开源示例动作。

---

## 12. 分阶段开发路线图与风险控制

### 12.1 里程碑计划

| 阶段 | 周期 | 交付内容 | 核心语言 | 验收标准 |
| :--- | :--- | :--- | :--- | :--- |
| **M0 透明窗原型** | 1–2 周 | DirectComposition + `wgpu` 预乘 Alpha 透明窗、逐像素点击穿透、DPI 响应、全屏自动休眠 | Rust | Win10 1809/22H2 与 Win11 24H2 零黑边、零残影、待机 CPU < 1% |
| **M1 现代 3D 玩偶** | 2–3 周 | glTF/VRM 加载、GPU 蒙皮、阴影、镜像模式、托盘菜单、射线拾取交互 | Rust | CC0/VRM 角色在 150% DPI 桌面流畅跳舞并响应拖拽/点击 |
| **M2 音频与视频播放/抠像** | 2–3 周 | WASAPI 文件/环回节拍检测；Media Foundation 视频解码 + Zig SIMD 绿幕抠像；支持 **MV 同步、舞台大屏、透明视频玩偶** | Rust + Zig | 1080p 绿幕/Alpha 视频 60 FPS 透明播放无卡顿，BPM 偏差 < 2% |
| **M3 视频转 3D 动作** | 3 周 | `doll-mocap`（ONNX Runtime DirectML 3D 姿态推理）+ Zig SIMD One-Euro 滤波/重定向 + Haskell 自动循环切片与节拍对齐 | Rust + Zig + Haskell | 拖入一段 15 秒真人跳舞 MP4，本地离线提取动作并驱动桌面 3D 玩偶无滑步复现 |
| **M4 编舞 DSL 与实时大脑** | 2–3 周 | GADT+类型族 DSL、TH 清单绑定、STM 实时编舞大脑、`Bridging/Fallback` 优雅降级 | Haskell + Rust | 副歌/主歌与摸头互动自然切换动作；强杀 `choreographer.exe` 画面零卡顿 |
| **M5 原应用资产导入（可与 M2–M4 并行）** | 3–6 周 | 结合 REA/Ghidra 补齐 `.dcz/.dsz/.dsq/.dmp/.dcp/.emp` 逐字段逆向；Zig 解码转换 + Haskell 规范/QuickCheck + 遗留文本（`RoFace.txt`/`.cfg`/`Skin.txt`/`Languages`） | Zig + Haskell | 一键导入原 `xiaorui-D-Player` 目录，老角色眨眼/多人队形/老舞步在新程序完整复现，且老角色可跳视频提取的新舞 |
| **M6 发布打磨** | 1–2 周 | 设置与导入向导 UI（`egui`）、H.264/WebM(α) 录屏导出、Fluent 本地化、Authenticode 签名与 MSIX 打包 | Rust | 非管理员账户一键安装/卸载，Defender/SmartScreen 无警告 |

### 12.2 主要技术风险与兜底预案

1. **原版加密/专有格式逆向耗时（高风险）**：将 M5 与主线解耦并行；主线优先以 **VRM/glTF + 视频转动作 + 透明视频玩偶** 交付完整可用产品；每逆向出一个旧格式字段即先落 Haskell 规范，再用 QuickCheck 锁死 Zig 实现。
2. **DirectComposition + 点击穿透在旧版 Win10 行为差异**：在 M0 首周实测 Win10 1809/22H2 与 Win11 24H2；若 `WS_EX_LAYERED | WS_EX_NOREDIRECTIONBITMAP` 存在异常，立即切换为 `WM_NCHITTEST` 掩码 + 独立 Layered 穿透代理窗方案。
3. **视频转动作的遮挡/转身跳变问题**：ONNX 3D 姿态模型在人物背面转身时偶发左右腿翻转；通过 Zig 层 **四元数最短弧约束 + 关节物理转角限位** 与 Haskell 层 **跳变帧检测与样条修补** 联合兜底。
4. **三语言协作与链接复杂度**：统一使用 `cargo xtask` 编排；若 Zig 静态库与 MSVC CRT 符号冲突，一键切换为动态库 `doll_core.dll`；CI 缓存预编译的 Zig 与 Haskell 二进制，日常仅改 Rust UI/渲染时无需安装 GHC。
