# iDance D-Player / MySprite 开发框架与技术架构逆向分析文档

> **分析对象**：`xiaorui-D-Player`（韩国 **SpaceIllusion, Inc.** 开发的 **iDance D-Player** 与 **MySprite** 3D 桌面舞蹈播放套件的中文社区整合版）  
> **分析方法**：使用 **REA (Reverse Engineer Anything v6.10.1)** 静态 PE 分析器、安全归档图谱（Artifact Graph）与 **Ghidra 12.2** 无头反编译引擎进行纯静态逆向分析（未执行任何目标程序）。  
> **证据原则**：本文严格区分 **已观测事实（Observed）**、**技术推断（Inferred）** 与 **未知/未覆盖项（Unknown）**，关键结论均附 REA Evidence ID 与二进制地址依据。

---

## 1. 软件概述与组件清单

该软件并非现代跨平台框架或托管语言开发，而是一套典型的 **2000–2004 年原生 32 位 Windows C++ / Win32 API + OpenGL 1.1 桌面 3D 应用程序套件**。原始开发商为韩国 **SpaceIllusion, Inc.**（`www.spaceillusion.com` / `www.idance.co.kr`），当前工作区包含社区二次整理/汉化资源（如 `binling.com`、中文语言包与第三方皮肤/角色包）。

### 1.1 核心二进制文件清单

| 文件 | 大小 | PE 编译时间戳 (UTC) | 架构/子系统 | 加壳状态与熵值 | 角色与职责 | SHA-256（前 16 位） |
| :--- | ---: | :--- | :--- | :--- | :--- | :--- |
| `D-Player.exe` | 313,344 B | `2003-12-12 10:23:41` | PE32 x86 / Win32 GUI 4.0 | **ASPack 加壳**（`.aspack`/`.adata` 节，熵值 `7.9448`） | 主播放器（完整换肤界面、舞台/角色/舞曲选择、浮动窗口、全屏、AVI 录屏、Miles 音频与频谱可视化） | `048d7c7933686801...` |
| `MySpriteLE.exe` | 679,936 B | `2003-07-19 08:01:00` | PE32 x86 / Win32 GUI 4.0 | 未加壳（熵值 `6.6101`） | 轻量化桌面精灵播放器 + 3D 贺卡邮件发送器（共享同一 3D 引擎，内置 Xaudio 与 SMTP 客户端） | `ed72bf5ca6ae76cc...` |
| `MySpriteLE.bin` | 346,968 B | — | ZIP 归档 | ZIP 压缩（熵值 `7.9965`） | 内含早期构建版 `MySpriteLE.exe`（679,936 B，PE 时间戳 `2003-06-05`），供邮件贺卡打包功能作为运行体模板 | `d0f31eb0f40cb883...` |
| `MyspriteUFO.exe` | 647,168 B | `2002-07-23 07:43:14` | PE32 x86 / Win32 GUI 4.0 | 未加壳（熵值 `6.5873`） | 2002 年早期版本桌面精灵（无 `iphlpapi.dll` 与气泡窗口 GDI 区域功能） | `acff7353c3549928...` |
| `MyspriteUFO.bin` | 329,408 B | — | ZIP 归档 | ZIP 压缩（熵值 `7.9975`） | 与磁盘 `MyspriteUFO.exe` 逐字节一致的 ZIP 模板包 | `d3dc8f5642261c8f...` |
| `Mss32.dll` | 348,160 B | `2000-06-12 19:55:31` | PE32 x86 DLL | 未加壳 | **RAD Game Tools Miles Sound System 6.0h**（导出 331 个函数），供 `D-Player.exe` 音频播放 | `5254f76a279ab51e...` |
| `Mp3dec.asi` | 126,976 B | `2000-06-12 19:56:42` | PE32 x86 DLL (ASI 插件) | 未加壳 | Miles Sound System 的 MP3 解码插件（通过 `RIB_register_interface` 注册，使用 MMX 优化） | `9fc1fb12f5edcc0c...` |

---

## 2. 编译工具链与底层开发栈

通过 PE Optional Header、Rich Header 解析与 Ghidra 反编译，可精确还原原始编译环境：

### 2.1 编译器、链接器与标准库

* **开发语言**：**C++（C++98 早期方言）** + 少量 C / MASM 汇编模块。
* **IDE 与编译器**：**Microsoft Visual C++ 6.0 SP5**（Linker `6.0`，PE Rich Header 观测到 `Utc12_C` / `Utc12_CPP` Build `8966`、`Linker 6.00.9210`、`MASM 6.13 (7299)`、`Cvtres 5.00.1735`）。
* **运行库链接方式**：**静态链接多线程 CRT（`/MT`）**（`D-Player.exe`、`MySpriteLE.exe`、`MyspriteUFO.exe` 均不依赖外部 `MSVCRT.dll` 或 `MFC42.dll`）。
* **STL 与 I/O 库**：
  * **STLport / SGI STL**（静态链接）：在 `MySpriteLE.exe` 中观测到 RTTI 类型 `.?AV__Named_exception@std@@`（`0x49a700`）以及 SGI STL 标志性的 `__node_alloc` 小内存池分配器（`<= 128 B` 走 16 级 8 字节对齐空闲链表 + 自旋锁 `DAT_004a3e0c`，见 `FUN_004013e0`、`FUN_0042ccd0`）。当年 VC6 自带的 Dinkumware STL 存在大量模板与线程缺陷，因此开发团队选用了 STLport。
  * **旧式 `<iostream.h>` 流库**：RTTI 含 `.?AVifstream@@`、`.?AVstrstreambuf@@`、`.?AVistrstream@@`（`0x49c740–0x49c810`），二进制模型/动作文件直接经由 `istream::read`（`FUN_00445c13`）反序列化。
* **字符集模式**：**ANSI / MBCS（多字节字符集）**，全线调用 Win32 `...A` 系列 API（`CreateWindowExA`、`RegOpenKeyExA`、`MessageBoxA`、`CreateFileA` 等），**完全不支持 Unicode (UTF-16)**。
* **目标平台与安全加固**：
  * PE `OSVersion = 4.0`、`SubsystemVersion = 4.0`（面向 **Windows 95 / 98 / NT 4.0 / 2000 / XP**）。
  * 安全特性全关（由 REA `inspect_binary_hardening` 验证）：**无 ASLR (`DYNAMIC_BASE`)、无 DEP (`NX_COMPAT`)、无 CFG、无 SEH 保护、无 Authenticode 数字签名、无 DPI Aware 清单（Manifest）**。
* **加壳保护（仅 `D-Player.exe`）**：使用 **ASPack** 压缩壳（入口点 OEP 位于 `.aspack` 节 `0x000E1001`，原始 `.text`/`.rdata`/`.data`/`.rsrc` 均在内存中解压并修复 IAT）。

### 2.2 第三方开源与商业依赖库全景

| 子系统 | 依赖库 / 技术 | 版本与来源（REA 实证） | 使用模块 |
| :--- | :--- | :--- | :--- |
| **3D 图形渲染** | OpenGL 1.1 + GLU | 系统 `OPENGL32.dll`（71 个导出调用）+ `GLU32.dll` | 全部主程序 |
| **JPEG 纹理图像解码** | **IJG `libjpeg`** | `6b  27-Mar-1998`（Thomas G. Lane，静态链接，见 `0x4a3204`） | 全部主程序（推断 D-Player 共用引擎） |
| **数据压缩** | **zlib** | `1.1.3`（Jean-loup Gailly / Mark Adler，静态链接，见 `0x495b58`） | `MySpriteLE.exe` / 通用引擎 |
| **ZIP 打包** | **minizip** | `0.15a`（Gilles Vollant 1998，静态链接，见 `0x482ae8`） | `MySpriteLE.exe`（邮件贺卡打包） |
| **音频引擎（主播放器）** | **Miles Sound System** | `6.0h`（RAD Game Tools 1991–2000，`Mss32.dll` + `Mp3dec.asi`） | `D-Player.exe` |
| **音频引擎（桌面精灵）** | **MpegTV Xaudio SDK** | API `3.0.8`（静态链接：MPEG Codec 1.2 / WAVE 1.0 / NetStream 1.4 / Win32 Wave 1.3，见 `0x4188d0`, `0x49c1e0–0x4a0d24`） | `MySpriteLE.exe`、`MyspriteUFO.exe` |
| **视频录制** | **Video for Windows (VFW)** | `avifil32.dll` (`AVIStreamWrite`) + `msvfw32.dll` | `D-Player.exe` |
| **网络与邮件** | **Winsock 2 + URLMon + IPHlpApi** | `WS2_32.dll`（自研 SMTP MIME 客户端）、`urlmon.dll` (`URLDownloadToCacheFileA`)、`iphlpapi.dll` (`GetAdaptersInfo`) | `D-Player.exe`、`MySpriteLE.exe` |
| **UI 与窗口框架** | **纯 Win32 API（无 MFC/Qt/DirectUI）** | `USER32.dll` + `GDI32.dll` + `COMCTL32.dll` + `COMDLG32.dll` + `SHELL32.dll` + `OLE32/OLEAUT32` | 全部主程序 |

---

## 3. 系统架构与核心模块设计

```mermaid
flowchart TD
    subgraph UI["Win32 原生窗口与皮肤层 (无 MFC)"]
        DP_UI["D-Player.exe 换肤引擎<br/>Skin.txt XML + GIF 色键 + .rgn/.sgn RGNDATA 缓存<br/>ExtCreateRegion / 主窗体 / 选择器 / 浮动窗 / 全屏"]
        MS_UI["MySpriteLE.exe 桌面精灵窗体<br/>WS_POPUP + WS_EX_TRANSPARENT<br/>BalloonControllerClass 气泡窗 (SetWindowRgn)"]
    end

    subgraph Engine["SpaceIllusion 自研 3D 舞蹈引擎 (C++ / VC6 SP5 / STLport)"]
        GL["OpenGL 1.1 固定管线渲染器<br/>wglCreateContext (16-bit Color/Depth)<br/>Vertex Arrays / Display Lists / MultiTexture / CVA"]
        PICK["3D 拾取模块<br/>glSelectBuffer + gluPickMatrix + GL_SELECT"]
        DESK["桌面伪透明背景捕获器<br/>GetDC(Desktop) -> BitBlt -> GetDIBits -> glTexSubImage2D"]
        ANIM["骨骼/顶点动画与镜头系统<br/>Motion Pool (.dmp) / Camera Pool (.dcp) / Sequence (.dsq)"]
        RES["资源与 DRM 加载器<br/>角色 (.dcz/.dco/.cfg) / 舞台 (.dsz) / 贴图脚本 (.txt)<br/>MD5 + HKLM/HKCU 注册表 + MAC 校验"]
    end

    subgraph Media["多媒体与外部交互层"]
        MSS["Miles Sound System 6.0h<br/>Mss32.dll + Mp3dec.asi -> WINMM waveOut"]
        XA["MpegTV Xaudio SDK 3.0.8<br/>内置 MP3/WAV/流媒体 -> WINMM waveOut/mixer"]
        VFW["VFW 视频录制<br/>avifil32.dll + msvfw32.dll"]
        NET["网络/邮件/ActiveX<br/>URLDownloadToCacheFileA / Winsock2 SMTP / WingCtl ActiveX"]
    end

    DP_UI --> Engine
    MS_UI --> Engine
    DP_UI --> VFW
    Engine --> MSS
    Engine --> XA
    MS_UI --> NET
    DP_UI --> NET
```

### 3.1 3D 渲染管线（OpenGL 1.1 固定功能管线）

通过对 `MySpriteLE.exe` 关键函数的 Ghidra 反编译，还原了引擎的真实渲染实现：

1. **像素格式与上下文初始化（`FUN_00402000` @ `0x402000`）**：
   * 构造 `PIXELFORMATDESCRIPTOR`：
     * `dwFlags = 0x25`（`PFD_DOUBLEBUFFER | PFD_DRAW_TO_WINDOW | PFD_SUPPORT_OPENGL`）
     * `iPixelType = PFD_TYPE_RGBA (0)`
     * **`cColorBits = 16`**、**`cDepthBits = 16`**、**`cAlphaBits = 0`**、**`cStencilBits = 0`**
   * 调用 `ChoosePixelFormat` -> `SetPixelFormat` -> `wglCreateContext` -> `wglMakeCurrent`。
2. **OpenGL 扩展探测与显卡兼容补丁（`FUN_00418c20` @ `0x418c20`）**：
   * 通过 `glGetString(GL_EXTENSIONS)` 探测以下 1998–2000 年代扩展并 `wglGetProcAddress` 加载：
     * `GL_EXT_compiled_vertex_array`（`glLockArraysEXT` / `glUnlockArraysEXT`）
     * `GL_ARB_multitexture`（`glActiveTextureARB` / `glClientActiveTextureARB`）
     * `GL_WIN_swap_hint`（`glAddSwapHintRectWIN`）
   * 针对早期 **Matrox** 显卡做了硬编码变通：若 `glGetString(GL_VENDOR)` 包含 `"Matrox"`，强制关闭多重纹理标志 `DAT_004a4a89 = 0`。
3. **几何绘制与材质系统**：
   * 结合使用客户端顶点数组（`glVertexPointer`、`glNormalPointer`、`glTexCoordPointer`、`glColorPointer`、`glDrawElements`）、显示列表（`glNewList` / `glEndList`）与立即模式（`glBegin` / `glEnd`）。
   * 贴图支持 **帧动画材质脚本**（如 `Characters/082/RoFace.txt`），通过 `<map>` 与 `<time>` 标签按毫秒切换多张 `.jpg`/`.tga` 贴图，控制角色眨眼、口型、舞台灯光闪烁，并支持 `<mipmap>`、`<srepeat>`、`<trepeat>`、`<linearmagfilter>` 等 OpenGL 采样参数。
   * 使用 `gluBuild2DMipmaps` / `gluScaleImage` 生成 Mipmap 与缩放非 2 次幂贴图。
4. **3D 鼠标命中检测（`FUN_00416aa0` @ `0x416aa0`）**：
   * 采用传统的 **OpenGL 选择模式（`GL_SELECT`）**：调用 `glSelectBuffer(1024)` -> `glRenderMode(GL_SELECT)` -> `gluPickMatrix` -> `glFrustum` -> 重新渲染角色网格 -> `glRenderMode(GL_RENDER)` 判断命中数。

### 3.2 桌面伪透明与异形窗体实现机制

这套软件开发于 Windows 98/2000/XP 时代，当时 `UpdateLayeredWindow` + OpenGL 无法直接进行硬件加速透明合成，因此软件采用了两种经典“黑科技”：

1. **桌面精灵伪透明机制（`MySpriteLE.exe`：`FUN_0040fc80`、`FUN_00402150`、`FUN_004166d0`、`FUN_00402510`、`FUN_00402540`、`FUN_00401060`）**：
   * 主窗口以 **`CreateWindowExA(WS_EX_TRANSPARENT (0x20), ..., WS_POPUP (0x80000000), ...)`** 创建（**未启用 `WS_EX_LAYERED`**）。
   * 初始化时调用 `GetDC(GetDesktopWindow())` 持有整个桌面的设备上下文，并创建离屏 GDI 兼容位图（瓦片尺寸 `DAT_0049a120`）。
   * 渲染前通过 `FUN_004166d0` 将窗口所在屏幕矩形切分为网格瓦片：
     1. `BitBlt`（`SRCCOPY = 0xCC0020`）从桌面 DC 截取窗口背后的屏幕图像；
     2. `GetDIBits` 提取 24 位 BGR 像素数据；
     3. `glTexImage2D` / `glTexSubImage2D(..., GL_RGB, ..., GL_BGR_EXT, GL_UNSIGNED_BYTE, ...)` 将桌面截屏瓦片上传为 OpenGL 纹理；
     4. OpenGL 先将桌面截屏瓦片铺满背景，再在上面绘制 3D 舞蹈角色与半透明投影阴影。
2. **换肤异形窗体机制（`D-Player.exe` 与 `Skins/`）**：
   * 界面通过类似 XML 的 `Skin.txt` 声明（`<skin>`、`<window>`、`<DanceWindow>`、`<button>`、`<barScrollbar>`、`<SpeedScrollbar>`、`<WindowButton>`、`<VisControl>`）。
   * 每个控件/窗体通过 RGB `maskcolor` 与 `stretchcolor` 对应一张 `.gif` 掩码图，程序计算非透明像素区域后，直接将 Win32 `RGNDATA` 结构连同 24 字节 `ctime()` 时间戳缓存为 `.rgn`（窗口区域）和 `.sgn`（拉伸区域）文件，下次启动直接读取并交由 `GDI32!ExtCreateRegion` + `USER32!SetWindowRgn` 裁切窗口形状。
3. **气泡提示窗体（`BalloonControllerClass`，`FUN_004442f0`）**：
   * 使用 `CreateRoundRectRgn` + `CreatePolygonRgn`（三角形尖角）+ `CombineRgn` + `SetWindowRgn` 动态拼装圆角对话框区域（反编译显示中间 `HRGN` 未调用 `DeleteObject` 释放，存在 GDI 句柄泄漏）。

### 3.3 音频与多媒体架构

* **`D-Player.exe`**：采用商业音频中间件 **Miles Sound System 6.0h**（`Mss32.dll` + `Mp3dec.asi`）。从 `Mss32.dll` 的导入表可见其底层纯依赖 **`WINMM.dll`**（`waveOut*`、`midiOut*`、`mixer*`、`timeGetTime`），未直接导入 DirectSound/WASAPI。支持 `.mp3` 与加密的 `.emp` 音乐、节拍同步（Beat Mode）、变速播放（1/2、1/4 速）、音效（`Waves/`）以及频谱分析仪控件（`<VisControl>`）。
* **`MySpriteLE.exe` / `MyspriteUFO.exe`**：为避免随单文件邮件贺卡携带 `Mss32.dll`，静态链接了 **MpegTV Xaudio SDK 3.0.8**，通过创建隐藏消息窗口（`Xaudio Hidden Window`，类名 `XaWrW%08x`）管理异步解码线程，底层同样输出至 `WINMM.dll` (`waveOut*` / `mixer*`)，并内置 `http://`、`ftp://`、`udp://`、`icy://` 网络流解码能力。
* **视频导出与截图（`D-Player.exe`）**：通过 `avifil32.dll` (`AVIStreamWrite`) 与 `msvfw32.dll` 调用旧版 **Video for Windows (VFW)** API 录制 AVI 视频，并提供 Dance Shot 抓图功能。

### 3.4 DRM、注册表与网络/邮件机制

* **内容版权校验（`FUN_0043c7c0`、`FUN_0043cb60`、`FUN_0043e1e0`）**：
  * 角色（`.dcz`）、舞曲（`.dsq`）、舞台（`.dsz`）均内置版本头与版权校验字段（包含角色/舞台/皮肤之间的绑定白名单校验，见 `Languages/chinese.txt` 中的 `Dance Deny Character/Stage/Skin` 提示）。
  * 校验逻辑对发行方标识计算 **MD5**（`FUN_0043e1e0`），随后打开：
    * `HKEY_CURRENT_USER\Software\CPID`（权限标志 **`0xF003F = KEY_ALL_ACCESS`**）
    * 若域名匹配 `www.idance.co.kr`，进一步打开 **`HKEY_LOCAL_MACHINE\Software\Microsoft\Windows\CurrentVersion`**（同样以 **`0xF003F = KEY_ALL_ACCESS`**）读取 `user_id`！
  * 同时导入 `iphlpapi.dll!GetAdaptersInfo` 用于获取网卡 MAC 地址/硬件指纹。
* **本地化机制（`Languages/`）**：
  * 程序通过 `GetUserDefaultLangID` 获取 16 位 Windows `LANGID`，映射到 `Languages/<hex>.txt` 或保留名（`0x0804`/`0x0404` -> `Chinese.txt`、`0x0412` -> `Korean.txt`、`0x0411` -> `Japanese.txt`、`0x0407` -> `German.txt`）。文件采用 `[Key] <Tab> Value` 纯文本格式，编码依赖本地 ANSI 代码页（GBK / EUC-KR / Shift-JIS）。
* **贺卡邮件与 IE ActiveX（`MySpriteLE.exe`）**：
  * 读取 Outlook Express 历史注册表路径 `HKCU\Software\Microsoft\Internet Account Manager\Accounts\` 获取 SMTP 服务器与邮箱，用 Winsock2 手写原始明文 SMTP（`EHLO`/`AUTH LOGIN`/`DATA`，无 TLS/SSL）发送 HTML 邮件。
  * 邮件 HTML 内嵌 IE ActiveX 控件 `<OBJECT ID="WingCtl" CLASSID="CLSID:ED5896AC-7F1A-4095-87A8-08206DE7835C" CODEBASE="http://www.idance.co.kr/mysprite/install/ava.cab#version=1,2,0,1">`，并利用 `minizip` 将 `MySpriteLE.bin` + 角色/动作数据打包为 `mysprite.zip`。

---

## 4. 自定义资源目录与文件格式规范

工作区共包含 8 个资源目录，其格式特征经静态解析汇总如下：

| 目录 | 文件类型 | 格式与用途说明 |
| :--- | :--- | :--- |
| `Characters/` | `.dcz`, `.dco`, `.cfg`, `.bmp`, `.jpg`, `.tga`, `.txt` | `.dcz`：专有二进制/加密 3D 角色网格与骨骼模型（版本字节 `0x81–0x85`）；`.dco`：附加 3D 道具模型；`.cfg`：多角色编舞队形配置（相对路径 + X/Y/Z 偏移 + 缩放/朝向）；`.txt`：帧动画贴图与 OpenGL 采样参数脚本（如 `RoFace.txt`）；`.bmp`：角色缩略图。 |
| `Stages/` | `.dsz`, `.bmp`, `.jpg`, `.tga`, `.txt` | `.dsz`：专有 3D 舞台场景模型；`.txt`：舞台材质与动态贴图脚本；`texture/` 或 `*_tex/` 存放 JPG/TGA 贴图。 |
| `Sequences/` | `.dsq`, `.dmp`, `.dcp` | `.dsq`：舞蹈编排序列（含动作引用、镜头引用、音乐关联与 DRM 校验）；`Motion Pool/*.dmp`：动作捕捉骨骼数据池（魔数 `4D 50 01 ...` = `"MP"`）；`Camera Pool/*.dcp`：自由镜头关键帧池（魔数 `43 50 01 ...` = `"CP"`）。 |
| `Sounds/` | `.mp3`, `.emp` | `.mp3`：标准 MP3 伴奏；`.emp`：加密/混淆的 MP3 音频文件（非简单单字节 XOR，供引擎内部解密后交由 Miles/Xaudio 播放）。 |
| `Skins/` | `Skin.txt`, `.gif`, `.bmp`, `.rgn`, `.sgn` | `Skin.txt`：类 XML 布局与事件绑定定义；`.gif`：皮肤底图、按钮多态图与色键掩码；`.rgn`/`.sgn`：24 字节 `ctime` 时间戳 + 4 字节大小 + 原始 Win32 `RGNDATA` 结构体缓存。 |
| `Info/` | `BasicFont.ttf`, `campos.txt`, `dancemp3.txt`, `*.tga` | `BasicFont.ttf`：内置字体；`campos.txt`：默认摄像机 9 维参数（位置/目标/FOV `48.6667`）；`dancemp3.txt`：舞曲与 MP3 映射表（甚至含硬编码 `C:\Program Files\D-Player\...` 路径）；`snow.tga`：雪花粒子贴图。 |
| `Languages/` | `*.txt` | 基于 Windows `LANGID` 的 ANSI 多语言词典。 |
| `Waves/` | `.mp3` | 交互短音效。 |
| 根目录配置 | `current.txt`, `mysprite.txt`, `sprite.log` | 精灵窗体宽高、坐标、置顶、阴影、循环与当前角色/舞曲路径（注意：`mysprite.txt` 中可见中文路径因 GBK/编码问题乱码）。 |

---

## 5. 在 Windows 10 / 11 上无法良好运行的根因分析

结合 REA 静态证据与 Ghidra 反编译代码，该软件在 Windows 10/11 上出现 **黑框/残影/闪屏、卡顿崩溃、配置/注册失效、乱码、DPI 错位、无法播放/录屏** 的根本原因如下：

### 5.1 【致命】DWM 桌面合成器与伪透明渲染机制彻底冲突
* **代码实证**：`MySpriteLE.exe` (`FUN_0040fc80`, `FUN_00402150`, `FUN_00402510`, `FUN_00402540`, `FUN_00401060`) 使用 `WS_EX_TRANSPARENT | WS_POPUP`（无 `WS_EX_LAYERED`）+ `GetDC(GetDesktopWindow())` + `BitBlt` + `GetDIBits` + OpenGL 纹理贴图模拟透明。
* **Win10/11 冲突机理**：
  * Windows 8/10/11 **强制开启 DWM（Desktop Window Manager）且不可关闭**。
  * 在 DWM 下，每个顶层窗口渲染在独立的重定向离屏表面中，`WS_EX_TRANSPARENT` 对无 `WS_EX_LAYERED` 的 OpenGL 顶层窗口不再产生“透视穿透”效果；同时 `BitBlt(DesktopDC)` 捕获的是合成后的屏幕（**把软件窗口自己也截进去了**），导致拖影、镜像残影或纯黑背景。
  * 每次 `BitBlt` + `GetDIBits` 都会强制触发一次 DWM GPU -> CPU 同步回读管线停顿，导致帧率暴跌和窗口拖动极度卡顿。
  * 在 `D-Player.exe` 中，将硬件加速 OpenGL 子窗口与 `ExtCreateRegion`/`SetWindowRgn` 异形窗口混合使用时，在现代 WDDM + DWM 驱动上同样极易出现剪裁区失效、闪烁或黑屏。

### 5.2 【高危】OpenGL 1.1 16 位像素格式与已弃用特性退化
* **代码实证**：`FUN_00402000` 硬编码请求 `cColorBits = 16`、`cDepthBits = 16`、`cAlphaBits = 0`；`FUN_00418c20` 探测 `GL_EXT_compiled_vertex_array`、`GL_ARB_multitexture`、`GL_WIN_swap_hint`；`FUN_00416aa0` 使用 `glRenderMode(GL_SELECT)` 拾取。
* **Win10/11 冲突机理**：
  * Windows 8/10/11 桌面强制 32 位色深，16 位显示模式已被系统移除。`ChoosePixelFormat` 请求 16 位色深时，部分现代显卡驱动（尤其核显/虚拟显卡）可能退回 **Microsoft GDI Generic 1.1 软渲染器**，或返回深度精度异常导致模型穿插/闪烁。
  * `GL_WIN_swap_hint` 与 `GL_SELECT` 在现代 OpenGL ICD 中大多已被废弃或走极慢的软件模拟路径，鼠标点击/拖拽人物时严重掉帧。
  * 全屏模式若调用旧式 16 位色深分辨率切换（`%d by %d Pixels - %d Bit Colors`），在 Win10/11 高刷/多屏/WDDM 下常直接失败或导致桌面分辨率错乱。

### 5.3 【高危】UAC 权限模型、注册表 `KEY_ALL_ACCESS` 与虚拟化冲突
* **代码实证**：`FUN_0043c7c0` 以 **`KEY_ALL_ACCESS (0xF003F)`** 打开 `HKLM\Software\Microsoft\Windows\CurrentVersion` 仅用于读取 `user_id`；程序同时将运行状态（`current.txt`、`mysprite.txt`、`sprite.log`、`base.rgn` 缓存等）直接写入程序所在目录。
* **Win10/11 冲突机理**：
  * Win10/11 启用 UAC 后，普通用户权限下以 `KEY_ALL_ACCESS` 打开 `HKLM` 必然返回 `ERROR_ACCESS_DENIED (5)`，导致 DRM/注册态读取失败。
  * 32 位程序在 64 位 Windows 上受 **WOW64 注册表重定向** 影响（`HKLM\Software\...` 被重定向至 `HKLM\Software\WOW6432Node\...`），旧注册表导入脚本容易写错节点。
  * 若软件安装在 `C:\Program Files (x86)\`，非管理员运行写入 `.rgn`/`.txt` 会触发 UAC 虚拟化或写入失败（尤其 `Info\dancemp3.txt` 中还存在硬编码 `C:\Program Files\D-Player\...` 路径）。

### 5.4 【中高】高 DPI 缩放不感知（DPI-Unaware）与多显示器坐标错位
* **代码实证**：PE 资源中无 `RT_MANIFEST`（无 DPI Awareness 声明）；窗口位置、点击区域、`BitBlt` 桌面截屏坐标与 `GetSystemMetrics` 均基于原始像素假设。
* **Win10/11 冲突机理**：在 125% / 150% / 200% 缩放的现代高分屏上，系统对 DPI-Unaware 程序进行位图拉伸，导致界面模糊、`Skin.txt` 按钮热区/异形 `.rgn` 与鼠标命中偏移、桌面截屏 `BitBlt` 坐标与 OpenGL 视口比例彻底错位。

### 5.5 【中高】ASPack 加壳、无安全特性与现代系统/杀软拦截
* **代码实证**：`D-Player.exe` 使用 2003 年的 ASPack 壳（高熵 `7.9448`、节表特征 `.aspack`/`.adata`、无数字签名、无 ASLR/DEP、自修改代码段且 `.text` 同时可写 `0xC0000040`）。
* **Win10/11 冲突机理**：
  * Windows Defender / SmartScreen 与现代杀毒软件对 ASPack 老壳和 RWX 自解压行为误报率极高。
  * 严格开启系统级强制 DEP / Exploit Protection 的 Win10/11 环境下，ASPack 解压壳可能直接触发访问冲突（`0xC0000005`）崩溃。

### 5.6 【中】非 Unicode 编码（MBCS）与老旧多媒体/网络生态失效
* **代码实证**：全线使用 `...A` ANSI API；存在韩文（CP949 / EUC-KR）、中文（GBK）混合文件名与配置（如 `current.txt` 中的 `CW(1)`）。
* **Win10/11 冲突机理**：
  * 在非简体中文或启用“Beta 版：使用 Unicode UTF-8 提供全球语言支持”的 Win10/11 系统上，ANSI 路径打开失败、语言包与文件名乱码，导致直接报错 `Character or Dance does not exist!!`。
  * **音频/录屏**：`Mss32.dll` (6.0h, 2000 年) 与 `Xaudio` (3.0.8) 依赖旧式 `WINMM` `waveOut`/`mixer` 混音器接口，在 Win10/11 WASAPI 架构下音量控制失效、易出现音频爆音或采样率不同步；VFW (`avifil32.dll`) 缺少现代编解码器，AVI 录屏极易失败。
  * **网络/邮件**：`www.idance.co.kr` 官网早已关停；`URLDownloadToCacheFileA` 依赖已弃用的 IE URLMon 栈；明文 25 端口 SMTP 与 IE ActiveX (`WingCtl`) 在现代网络与 Windows 11（IE 已彻底移除）中完全不可用。

---

## 6. 兼容性缓解与现代化重构路线建议

### 6.1 短期运行缓解方案（不改源码，尽量在 Win10/11 下跑起来）

1. **避免装在 `Program Files`**：将目录置于非系统权限目录（如 `D:\D-Player`），避开 UAC 文件写入虚拟化；若必须读取 `HKLM` 注册表校验，需右键以管理员身份运行或通过 Application Compatibility Toolkit (ACT) 注入 `RegKeyRedirect` / `ForceAdminAccess` shim。
2. **高 DPI 与显示兼容设置**：
   * 右键 `D-Player.exe` / `MySpriteLE.exe` -> 属性 -> 兼容性 -> 勾选 **Windows XP (SP3)** 兼容模式；
   * 点击 **更改高 DPI 设置** -> 勾选 **替代高 DPI 缩放行为** -> 选择 **应用程序**（避免坐标错位，虽然在 4K 屏下窗口会变小）。
3. **OpenGL 兼容封装层（推荐）**：
   * 若出现 OpenGL 16-bit 像素格式错误或黑屏，可尝试将 **Mesa3D `opengl32.dll` (x86 llvmpipe/zink)** 或 **dgVoodoo2 / WineD3D** 的兼容 OpenGL 封装放入程序同目录测试；
   * 对于 `MySpriteLE.exe` 的桌面伪透明失灵问题，由于 Win10/11 无法关闭 DWM，纯兼容性开关无法彻底修复 `BitBlt(DesktopDC)` 截屏残影。
4. **区域与编码**：确保系统“非 Unicode 程序的语言”为 **中文（简体，中国）**，并**关闭**“Beta 版：使用 Unicode UTF-8 提供全球语言支持”。

### 6.2 长期现代化重构方案（推荐架构）

如果希望彻底复活这套软件并完美支持 Windows 10/11（以及高分屏、透明桌面宠物与现代 GPU），建议采用**“逆向资产解析器 + 现代引擎重写”**的路线（复刻所有 `Characters/`、`Stages/`、`Sequences/`、`Skins/`、`Sounds/` 资产）：

| 模块 | 原有实现（2002–2004） | 现代 Windows 10/11 替代方案 |
| :--- | :--- | :--- |
| **编程语言与工具链** | VC6 SP5 / 32-bit C++ / STLport / ANSI | **C++20 (MSVC x64 / CMake)** 或 **Rust / C#**，全面 UTF-8/UTF-16 Unicode 化 |
| **3D 渲染引擎** | OpenGL 1.1 固定管线（16-bit PFD、`GL_SELECT`） | **OpenGL 3.3+ Core / Direct3D 11 / Vulkan / wgpu**（32-bit RGBA + 24-bit Depth + Raycast 射线拾取替代 `GL_SELECT`） |
| **桌面透明宠物窗口** | `WS_EX_TRANSPARENT` + 桌面 `BitBlt`/`GetDIBits` | **DirectComposition + DXGI `DXGI_ALPHA_MODE_PREMULTIPLIED`** 或 **WS_EX_LAYERED + 离屏 FBO 渲染 Alpha 通道**（真正硬件加速 Per-Pixel Alpha 透明，零 DWM 残影） |
| **换肤 UI 框架** | `Skin.txt` + `.rgn`/`.sgn` `ExtCreateRegion` | 解析原 `Skin.txt` 与 GIF 贴图，直接用 GPU 渲染无边框透明窗口（支持 Per-Monitor DPI V2 矢量缩放） |
| **音频引擎** | Miles Sound System 6.0h / Xaudio 3.0.8 (`WINMM`) | **miniaudio / FMOD / BASS / SDL_mixer**（原生 WASAPI 低延迟输出，直接支持 MP3/OGG/WAV + FFT 频谱可视化 + 变速不变调） |
| **视频导出** | VFW (`avifil32.dll`) | **FFmpeg (`libavcodec`/`libavformat`)** 或 Windows Media Foundation（导出 H.264 MP4） |
| **资产解析层** | 专有二进制/加密流（`.dcz/.dsz/.dsq/.dmp/.dcp/.emp`） | 基于对 `MySpriteLE.exe` 的进一步函数逆向（如 `FUN_00424a10`、 `FUN_00433b80`）编写独立解码器，将老资产实时加载或批量转换为 **glTF 2.0 + MP3** |

---

## 7. 逆向分析证据索引与局限性声明

### 7.1 核心 REA 证据索引

| 证据编号 (Evidence ID) | 操作与目标 | 支撑结论 |
| :--- | :--- | :--- |
| `ev_cc8b0d7b...` | `inspect_pe_imports` (`D-Player.exe`) | 16 个导入 DLL（每 DLL 仅 1~3 个代表导入），确认为加壳存根，暴露 OpenGL、Miles、VFW、ExtCreateRegion、OLE、URLMon、IPHlpApi 依赖 |
| `ev_c7f5f1c6...` / `ev_524c34ee...` | `inspect_binary_hardening` (`D-Player.exe` / `MySpriteLE.exe`) | PE32 x86，ASLR/NX/CFG/Authenticode 均禁用 |
| `ev_2c6b21fa...` / `ev_9b811bff...` | `inspect_byte_entropy` (`D-Player.exe` / `MySpriteLE.exe`) | `D-Player.exe` 熵值 `7.9448`（加壳），`MySpriteLE.exe` 熵值 `6.6101`（未加壳） |
| `ev_cfdb5b23...` | `inspect_artifact` (`MySpriteLE.bin`) | 确认 `.bin` 为标准 ZIP 容器，内嵌 `MySpriteLE.exe`（679,936 B） |
| `ev_08a4b0d3...` / `ev_3db70968...` / `ev_56ce1348...` | `inspect_native_exports` / `inspect_pe_resources` / `inspect_pe_imports` (`Mss32.dll`, `Mp3dec.asi`) | 确认 Miles Sound System 6.0h（331 导出，WINMM 后端）及 ASI MP3 解码插件 |
| `ev_16eb94f0...` / `ev_44d561a7...` | `binary_overview` / `list_strings` (Ghidra 12.2, `MySpriteLE.exe`) | 2,313 个函数、1,248 个字符串；确认 libjpeg 6b、zlib 1.1.3、minizip 0.15a、STLport、Xaudio SDK 3.0.8、SpaceIllusion ActiveX 模板 |
| `ev_185cca3c...` / `ev_a9cbf0c9...` | `analyze_function` (`0x402000`, `0x418c20`) | OpenGL 16-bit PixelFormat、扩展探测（CVA/MultiTexture/SwapHint）与 Matrox 补丁 |
| `ev_c030ac69...` / `ev_3beffef5...` / `ev_950a00ef...` / `ev_3befdb8d...` / `ev_e84af99b...` | `procedure_pseudo_code` (`0x402150`, `0x4166d0`, `0x402510`, `0x402540`, `0x401060`) | 完整实证桌面 DC `BitBlt` -> `GetDIBits` -> `glTexSubImage2D(GL_BGR_EXT)` 伪透明管线 |
| `ev_213df1fc...` / `ev_12834cfc...` | `procedure_pseudo_code` (`0x40fc80`, `0x4442f0`) | 主窗体 `WS_EX_TRANSPARENT | WS_POPUP` 创建与气泡窗 `SetWindowRgn` 实现 |
| `ev_1bd17ca3...` | `procedure_pseudo_code` (`0x416aa0`) | `glSelectBuffer` + `gluPickMatrix` OpenGL 选择模式拾取 |
| `ev_35908e74...` / `ev_8d8164f3...` | `procedure_pseudo_code` (`0x43c7c0`, `0x43cb60`) | `KEY_ALL_ACCESS (0xF003F)` 打开 `HKLM`/`HKCU` 注册表及 MD5 校验逻辑 |
| `ev_a4bc0d1d...` / `ev_36213bd7...` | `procedure_pseudo_code` (`0x424a10`, `0x433b80`) | `.dcz` 3D 模型与 `.dsq/.dmp` 动作流反序列化入口 |

### 7.2 已知局限性与未覆盖项（Unknowns）

1. **`D-Player.exe` 内部函数未脱壳反编译**：由于 `D-Player.exe` 经 ASPack 加壳且本次采用纯静态只读分析（未运行脱壳），其独有模块（如 `Skin.txt` 解析器、AVI 录制循环、Miles 频谱同步细节）系基于其 PE 导入表、Rich Header、资产目录结构及未加壳同源兄弟程序 `MySpriteLE.exe` 综合推断得出。如需 100% 函数级还原 `D-Player.exe` 独有代码，后续可在安全隔离环境中对 `D-Player.exe` 进行 ASPack 脱壳后再导入 REA/Ghidra。
2. **未执行动态运行时测试**：本文所有 Windows 10/11 兼容性根因均为静态代码机制分析与 OS 架构对照得出，未在当前主机实际启动 `D-Player.exe` 或 `MySpriteLE.exe` 观测崩溃栈。
3. **专有格式逐字段规范**：`.dcz`、`.dsz`、`.dsq`、`.dmp`、`.dcp` 及 `.emp` 已确认解析入口与加密/校验机制，但完整的逐字节文件结构规范（供编写资产转换工具使用）需进一步针对 `FUN_00424a10`、`FUN_00433b80` 与音频解密流做专项完整逆向。
