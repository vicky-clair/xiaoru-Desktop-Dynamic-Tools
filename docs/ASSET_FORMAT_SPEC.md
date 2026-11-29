# Xiaoru Desktop Dynamic Tools — 资产二进制格式规范

> 本文档完整定义 **Xiaoru Desktop Dynamic Tools** 的 Zig 内核（`doll_core`）所支持的 5 类桌面 3D 与音频资产格式：**`.dcz / .dco`**（角色/道具模型）、**`.dmp`**（骨骼动作库）、**`.dsq`**（整曲编舞序列）、**`.emp`**（封装音频流）以及 **`.txt`** 贴图脚本。  
> 所有数值字段均采用 **小端字节序（Little-Endian）** 与 **IEEE-754 单精度浮点（`f32`）**。

---

## 1. 通用容器层（`container.zig`）

`.dcz`、`.dco`、`.dsq` 外层容器及 `.dmp` 内部每条 `"MM"` 动作载荷共享同一套封装与解包流程：

### 1.1 可选尾部元信息剥离（`stripTrailer`）
在反混淆与解压前，先检查文件末尾是否附带元数据尾块：
- **`DPID` 尾块**：若 `len >= 0x24` 且 `raw[len - 0x24 .. len - 0x20] == "DPID"`，截断末尾 `0x24` 字节。
- **`CPID` 尾块**：若 `len >= 0x28` 且 `raw[len - 0x24 .. len - 0x20] == "CPID"`，解析 `raw[len - 0x28 .. len - 0x24]` 为十进制 ASCII 整数 `dlen`，截断末尾 `0x28 + dlen` 字节（若 `dlen == 0` 或越界则截断 `0x28` 字节）。

### 1.2 首尾镜像字节交换反混淆 + RFC-1950 zlib 解压（`deobfuscateAndInflate`）
对剥离尾块后的载荷 `work[0..n]`：
1. 若 `n > 0x1FE`（510 字节）：
   - 取 `k = work[n - 1]`；
   - 若 `k != 0` 且 `k * 2 < n`，对 `i = 0 .. k - 1` 执行 `swap(work[i], work[n - 2 - i])`。
2. 将还原后的字节流送入标准 **RFC-1950 zlib** 解压器即可获得原始明文数据结构。

### 1.3 常用基础编码
- `StrU8`：`u8` 长度前缀 + 对应字节串；
- `StrU16`：`u16` 长度前缀 + 对应字节串；
- `RestrictionMeta`（高版本文件头扩展块）：连续 4 组 `{ StrU16, StrU16, [3]u8 }`。

---

## 2. 3D 角色与道具模型格式（`.dcz` / `.dco`，`dcz.zig`）

解压后的明文流按以下顺序排列：

| 序号 | 字段 | 类型 / 结构 | 说明 |
| --- | --- | --- | --- |
| 1 | `version` | `u8` | 支持范围 `0x80` ~ `0x85` |
| 2 | 高版本头 | 条件字段 | 若 `version > 0x81`：`RestrictionMeta` + 2×`StrU16`；若 `version > 0x82` 追加 `u32`；若 `version ∈ {0x84, 0x85}` 追加 `u32 clen` + `[clen]u8` |
| 3 | 顶点局部坐标 | `u32 vcoords` + `[vcoords / 3][3]i16` | 顶点处于其所属骨骼的局部坐标系中，单位约毫米 |
| 4 | 逐顶点 SLERP 权重 | `u32 wcount` + `[wcount]i8` | 解码规则：`b < 0` 时 `(-b) / 128.0`；`b >= 0` 时 `b / 127.0`，范围 `[0.0, 1.0]` |
| 5 | 主贴图 UV1 | `u32 uv1_count` + 数据 | `version < 0x81` 时为 `[uv1_count]u8`（乘 `1/255`）；否则为 `[uv1_count]f32`（交错 `u, v`；原点在贴图左下角，渲染上传前需垂直翻转） |
| 6 | 辅助 UV2 | `u32 uv2_count` + 数据 | 同 UV1 精度规则（当前渲染器跳过） |
| 7 | 材质子网格表 | `u16 mat_count` + 条目数组 | 每条：`flags: [2]u8`，`tex_name: StrU16`，`mat_param: u32`，`idx_count: u32`，`indices: [idx_count]u16`（三角形列表） |
| 8 | 骨骼层级定义 | `u16 bone_coords` + `[bone_coords / 3]` 条 | 标准人形骨架共 **19 根骨骼**；每条：`offset: [3]i16` + `parent: u16`（`0xFFFF` 表示根骨骼 `-1`），按拓扑序 `0..18` 排列 |
| 9 | 骨骼顶点归属表 | 连续 `bone_count` 组 | 第 `bi` 组：`vc: u16` + `[vc]u16` 顶点索引列表，将对应顶点的归属骨骼设为 `bi` |

> **平滑法线重建**：资产文件不存储法线，解析完成后引擎自动在绑定姿态（Bind Pose）下遍历全部材质三角形，将单位面法线累加到共享顶点并归一化，形成平滑光照法线。

### 贴图路径与 `.txt` 翻页贴图脚本
材质中的 `tex_name` 相对 `.dcz` 所在目录解析，支持大小写无关匹配。当 `tex_name` 指向 `.txt` 文件时，引擎按行解析形如：
```text
<map> <SubDir/Face01.jpg> <0>
```
的首条 `<map>` 声明并加载对应图片作为漫反射贴图。

---

## 3. 骨骼动作库格式（`.dmp`，`motion.zig`）

`.dmp`（Motion Pool）外层**未整体压缩**，文件头固定 9 字节，可实现超快 `PoolID` 索引扫描：

```text
Offset  Type        Field
0x00    [2]u8       magic        = "MP"
0x02    u8          version      = 1
0x03    u32         pool_id      动作池全局唯一 ID（供 .dsq 引用）
0x07    u16         count        包含的动作片段总数
0x09    [count]u32  entry_sizes  各条目压缩体积索引表
```

紧随其后连续存放 `count` 条动作记录：
1. `entry_idx: u16` — 逻辑条目编号；
2. `tag: [2]u8` — 固定 `"MM"`；
3. `comp_len: u32` + `comp_data: [comp_len]u8` — 经第 1.2 节反混淆 + zlib 解压后得到明文载荷：
   - `beat_span: u8` — 动作跨越节拍数；
   - `frame_count: u16` — 关键帧总数；
   - `root_translations: [frame_count][3]i16` — 逐帧根骨骼位移；
   - `bone_quats: [frame_count][19][4]i16` — 逐帧 19 根骨骼局部四元数 `(x, y, z, w)`，每个分量乘以 `0.0001` 后归一化为单位四元数。
4. 可选附加标记 `"AI"` + `u16`；
5. 必需结束标记 `"EM"`。

---

## 4. 整曲编舞序列格式（`.dsq`，`motion.zig`）

`.dsq`（Dance Sequence）整文件经第 1 节去尾块 + 反混淆 + zlib 解压后，结构如下：

1. **序列头**：
   - `magic: [2]u8` = `"SQ"`；
   - `version: u8`（若 `version > 1`，后接 `RestrictionMeta` + `u32 arr_cnt` + `[arr_cnt]u32` + 2×`StrU16`）；
   - `total_slots: u16` — 整首歌的总节拍槽位数。
2. **双字节标签区块流（Chunk Stream）**：循环读取 2 字节 ASCII 标识直到 `"SE"` 结束：
   - **`SF`（配乐文件名）**：`StrU8`，指定本曲关联音频文件名（如 `Aiya.mp3` 或 `HeyComeOn.emp`）。
   - **`MS` / `MU` / `M0`（舞蹈动作轨）**：
     - `mver: u8`，`slots: u16`，`mode: u8`；
     - `arr1: [slots]u16` — 每个节拍槽位对应的局部动作引用索引；
     - `arr2: [slots]u16` — 当前动作内的节拍步进计数（`0` 表示新一段动作起始）；
     - `ref_count: u16` + `[ref_count]{ pool_id: u32, entry_idx: u16 }` — 动作库引用表。
     - 引擎自动将 `(arr1, arr2)` 合并压缩为连续编舞段落 `SeqSegment { start_slot, slot_len, ref_idx }`，播放时按 `beat_f = (audio_pos / audio_duration) * total_slots` 精确锁拍采样。
   - **`CS`（镜头轨）**：`u8` + `u16 slots` + `[slots * 6]u8` + `u16 rcnt` + `[rcnt * 6]u8`（桌面人偶视角固定，解析时跳过）。
   - **`BS`（节拍辅助轨）**：`u8` + `u16` + `u16 bcnt` + 每条 `{ u8 n, [n * 2]u8 }`（解析时跳过）。
   - **`SS`**：无载荷段分隔标记。
   - **`SE`**：序列结束标记。

---

## 5. 封装音频流格式（`.emp`，`container.zig`）

`.emp` 音频无需落盘转换，加载进内存缓冲区 `buf[0..n]` 后原地执行以下两步即还原为标准 MP3 字节流，随后直接送入 `rodio / symphonia` 播放：

1. **递推流异或解码**：
   ```text
   key  = 0xB9
   prev = 0x00
   for i in 0..n:
       key    = (key + prev) mod 256
       prev   = buf[i] XOR key
       buf[i] = prev
   ```
2. **大文件首尾镜像块互换**：
   - 若 `n > 0x1FFFE`（131,070 字节），对 `i = 0 .. 0xFFFE`（前 65,535 字节）执行 `swap(buf[i], buf[n - 1 - i])`。
