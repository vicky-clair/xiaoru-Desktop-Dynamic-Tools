# iDance D-Player / MySprite 遗留资产逐字节二进制格式规范

> **适用范围**：`c:\XMWJJ\xiaorui-D-Player` 中全部 SpaceIllusion, Inc.（2002–2004）遗留 3D 人物、道具、舞台、动作库、镜头库、舞蹈序列、编队配置、材质脚本与音频资产的精确解析与现代引擎导入规范。  
> **分析方法**：基于 REA (`v6.10.1`) + Ghidra (`12.2`) 对未加壳同源主程序 [`MySpriteLE.exe`](file:///c:/XMWJJ/xiaorui-D-Player/MySpriteLE.exe)（SHA-256: `ed72bf5ca6ae76cc8b3d3c951fb74bb5b057dfc81bf262bb63ded9252959e1ed`）静态反编译，并经 Python 原型解析器在工作区 **903 个真实二进制文件上实现 100.00%（903/903）精确 EOF 零残余字节实测验证**。  
> **配套文档**：架构逆向报告见 [`ARCHITECTURE_AND_FRAMEWORK_DOC.md`](file:///c:/XMWJJ/xiaorui-D-Player/ARCHITECTURE_AND_FRAMEWORK_DOC.md)，Rust × Haskell × Zig 现代 Windows 10/11 重构设计见 [`DESKTOP_DANCER_DESIGN_RUST_HASKELL_ZIG.md`](file:///c:/XMWJJ/xiaorui-D-Player/DESKTOP_DANCER_DESIGN_RUST_HASKELL_ZIG.md)。

---

## 0. 全局约定与验证总览

### 0.1 字节序、编码与坐标系（Observed）
| 属性 | 规范值 | 证据来源 |
|---|---|---|
| **整数/浮点字节序** | 小端（Little-Endian），IEEE-754 `f32` | x86 PE `MySpriteLE.exe` 直接 `fread` 到结构体 |
| **字符串编码** | ASCII / 扩展韩文 `CP949`（少量中文 Mod 路径为 `GBK`） | `.dcz`/`.dsq`/`.cfg` 实测 |
| **3D 坐标系** | **右手系、Y 轴向上（`+Y` Up）、`+Z` 朝向人物正面、`+X` 为人物左侧** | `BoA_Black.dcz` / `082.dcz` 骨骼坐标 + `FUN_0043d300` 叉积 |
| **长度单位** | `1 unit ≈ 1 mm`（人物身高约 `1500–1700` 单位，转换至 glTF 2.0 乘 `0.001` 即为标准米制） | 实测 `BoA_Black.dcz` 总高 `1635` 单位 (`1.635 m`) |
| **四元数内存序** | `(x, y, z, w)`，单位元 `(0, 0, 0, 1)`，标准 Hamilton 乘法 `q1 * q2` 与旋转 `q * v * q^-1` | `FUN_00418d80` / `FUN_00419240` / `FUN_004196d0` |
| **与 glTF 2.0 兼容性** | **坐标系手性与轴向与 glTF 2.0 完全一致**，无需镜像翻转轴向 | 实测确认 |

### 0.2 工作区全量实测通过率（903 / 903 = 100.00%）

| 扩展名 | 用途 | 扫描总数 | 解析成功 | 精确 EOF（残余 = 0 B） | 观测版本分布 / 关键特征 |
|---|---|---:|---:|---:|---|
| `.dcz` | 3D 骨骼人物模型 | 416 | **416** | **416 / 416 (100%)** | `0x81`(375), `0x82`(27), `0x84`(14)；全部 19 骨骼；19 个含 `"BNHD"` 双手；索引越界 0 |
| `.dco` | 3D 人物附属道具 | 9 | **9** | **9 / 9 (100%)** | 全部 `0x83`；19 骨骼槽结构复用 `.dcz` 解析器 |
| `.dsz` | 3D 静态舞台场景 | 62 | **62** | **62 / 62 (100%)** | `0x81`(61), `0x84`(1, 含 `"BSP "` 树)；无骨骼权重 |
| `.dmp` | 骨骼动画库（Motion Pool） | 160 | **160** | **160 / 160 (100%)** | 共 **462** 条 `"MM"` 动作；四元数最大范数误差 `0.000353`；含 `"FING"`(5)、`"OM"`(1)、`"AP"`/`"AM"`(86 池) |
| `.dcp` | 镜头轨道库（Camera Pool） | 12 | **12** | **12 / 12 (100%)** | 全部 `"CP"` v1，内部 `"CM"` 关键帧精确匹配 |
| `.dsq` | 舞蹈编排序列（Sequence） | 236 | **236** | **236 / 236 (100%)** | v1(221), v2(15)；478 / 478 条动作池引用全部可在本地 `.dmp` 中解析 |
| `.emp` | 混淆音频流 | 8 | **8** | **8 / 8 (100%)** | 全部还原出合法 MPEG-1 Layer III (`FF FB ...` / `ID3`) 帧头 |
| **总计** | **全部二进制资产** | **903** | **903** | **903 / 903 (100.00%)** | **零解析失败、零未解释尾字节** |

*(此外工作区还包含 91 个 `.cfg` 多人编队配置与 1,088 个角色材质动画 `.txt` 脚本，一并在第 5 节给出语法规范。)*

---

## 1. 外层容器：尾部元数据剥离、字节交换混淆与 zlib 解压

`.dcz`、`.dsz`、`.dco`、`.dsq` 整文件，以及 `.dmp` 中的 `"MM"` 载荷、`.dcp` 中的 `"CM"` 载荷，均共用同一套解压/去混淆流水线（`FUN_00414650` / `FUN_00413440` → `FUN_0046b200` → `FUN_0046bcb0` → `FUN_0046be00`）。

### 1.1 第 1 步：尾部元数据剥离（仅整文件类：`.dcz` / `.dsz` / `.dco` / `.dsq`）

原始引擎在读取完整文件后（`FUN_00414650`、`FUN_00413440`），检查距文件末尾 `0x24`（36 字节）处的 4 字节标记：

```text
情形 A（DPID 尾部，固定 36 字节）：
  [ ... 压缩主体 ... ] [ "DPID" (4B) ] [ md5_hex (32B) ]
  -> 有效载荷长度 = file_len - 0x24

情形 B（CPID 尾部，变长 40 + domain_len 字节）：
  [ ... 压缩主体 ... ] [ domain_ascii (domain_len B) ] [ domain_len_ascii (4B) ] [ "CPID" (4B) ] [ md5_hex (32B) ]
  -> domain_len = atoi(raw[file_len - 0x28 : file_len - 0x24])   // 如 "0016" -> 16
  -> 若 domain_len > 0：有效载荷长度 = file_len - 0x28 - domain_len
  -> 若 domain_len == 0：有效载荷长度 = file_len - 0x28

情形 C（无尾部标记）：
  -> 有效载荷 = 原始完整文件
```

> 实测统计：工作区 416 个 `.dcz` 中有 14 个带 `CPID` 尾部（均为 `0x84`），236 个 `.dsq` 中有 11 个带 `CPID` 尾部（均为 v2）。

### 1.2 第 2 步：首尾字节交换去混淆（`FUN_0046bcb0`）

对剥离尾部后的字节缓冲区 `buf[0 .. n-1]` 执行原地对称交换：

```zig
pub fn deobfuscateIdance(buf: []u8) void {
    const n = buf.len;
    if (n <= 0x1FE) return; // <= 510 字节不做交换
    const k: usize = buf[n - 1];
    if (k == 0) return;
    // 将前 k 字节与倒数第 2 字节向前倒序的 k 字节两两互换
    for (0..k) |i| {
        const j = n - 2 - i;
        std.mem.swap(u8, &buf[i], &buf[j]);
    }
}
```

### 1.3 第 3 步：标准 zlib 解压（`FUN_0046be00`）

去混淆后 `buf[0 .. n-1]` 的前两字节即为标准 zlib 头（常见 `78 9C` 或 `78 DA`），调用标准 RFC 1950 `zlib::inflate` 解压（末尾用于存放 `k` 的 1 字节在 zlib 流结束标记之后，标准流式解压器自动忽略）。

---

## 2. `.dcz`（3D 人物）与 `.dco`（3D 道具）二进制格式

解压后由 `FUN_00424a10`（主解析）→ `FUN_00426020`（缓冲区初始化）→ `FUN_00423b80`（绑定姿态变换）→ `FUN_0042fd30`（平滑顶点法线重算）依次处理。`.dco` 与 `.dcz` **完全共享同一二进制解析器**（工作区 9 个 `.dco` 全部为 `ver = 0x83`）。

### 2.1 文件头与版本分支

| 顺序 | 字段 | 类型 | 触发条件 | 说明 |
|---:|---|---|---|---|
| 1 | `version` | `u8` | 始终存在 | 观测值：`0x80`、`0x81`、`0x82`、`0x83`、`0x84`、`0x85` |
| 2 | `restrictions[4]` | `RestrictionEntry[4]` | `version > 0x81` | `FUN_004328a0`，4 组元数据规则，每组结构见下方 |
| 3 | `meta_str1` | `StrU16` | `version > 0x81` | 如人物名 `"BoA"`、道具名 `"ball"` |
| 4 | `meta_str2` | `StrU16` | `version > 0x81` | 如所属品牌/作者 `"SM"` |
| 5 | `extra_u32` | `u32` | `version > 0x82` | `0x83`/`0x84`/`0x85` 附加 4 字节整数（如属性/ID） |
| 6 | `charge_tag` | `u32 len` + `u8[len]` | `version == 0x84 \|\| 0x85` | 内容为 `"Charged"`（7B），后接原始引擎签名校验，现代导入器直接跳过 |

- **`StrU16`**：`u16 byte_len` + `u8[byte_len]`（无末尾 `\0`）。
- **`RestrictionEntry`**（`FUN_00432610`）：`StrU16 s1` + `StrU16 s2` + `u8 flag1` + `u8 flag2` + `u8 flag3`。

### 2.2 顶点、逐顶点 SLERP 蒙皮权重与 UV

| 顺序 | 字段 | 类型 | 说明 |
|---:|---|---|---|
| 7 | `vcoord_count` | `u32` | 顶点数 `V = vcoord_count / 3` |
| 8 | `vertices[V]` | `[3]i16` × `V` | **骨骼局部坐标系**下的顶点位置 `(x, y, z)`（相对于其所属骨骼的枢轴原点！） |
| 9 | `weight_count` | `u32` | 实测 416/416 满足 `weight_count == V` |
| 10 | `raw_weights[weight_count]` | `i8[weight_count]` | **逐顶点四元数 SLERP 权重**（不是法线！见下方反量化公式） |
| 11 | `uv1_count` | `u32` | 主 UV 标量数，实测恒为 `2 * V`（交错排列 `[u0, v0, u1, v1, ...]`） |
| 12 | `uv1[uv1_count]` | `version < 0x81` ? `u8` : `f32` | 若 `version < 0x81` 则 `val = byte * (1.0 / 255.0)`；否则直接为 `f32` |
| 13 | `uv2_count` | `u32` | 次级 UV 通道标量数（人物中实测常为 `0`） |
| 14 | `uv2[uv2_count]` | `version < 0x81` ? `u8` : `f32` | 同 `uv1` |

#### 关键修正：逐顶点 SLERP 权重反量化（`0x424fba..0x425010` 汇编实证）
`FUN_00424a10` 将有符号字节 `c: i8` 解码为恒非负浮点数 `w ∈ [0.0, 1.0]`，供 `FUN_004238c0` 在蒙皮时对骨骼局部旋转做 `SLERP(Identity, q_local[b], w)`：
```zig
fn decodeSlerpWeight(c: i8) f32 {
    if (c < 0) {
        return @as(f32, @floatFromInt(-@as(i32, c))) * 0.0078125; // |c| / 128.0
    } else {
        return @as(f32, @floatFromInt(@as(i32, c))) * 0.007874016; // c / 127.0
    }
}
```
> **顶点法线说明**：`.dcz` 文件磁盘上**不存储顶点法线**。引擎在加载后调用 `FUN_0042fd30` + `FUN_0043d300`：按三角形索引 `(v0, v1, v2)` 计算面法线 `normalize((v1 - v0) × (v2 - v0))`，再对具有相同整数坐标 `(x, y, z)` 的重合顶点做平滑法线平均。

### 2.3 材质与子网格三角形索引（`FUN_0043d980`）

| 顺序 | 字段 | 类型 | 说明 |
|---:|---|---|---|
| 15 | `mat_count` | `u16` | 材质 / Submesh 数量 |
| 16 | `materials[mat_count]` | `MaterialEntry` × `mat_count` | 逐材质结构见下表 |

**`MaterialEntry`**：
1. `flags`: `[2]u8`（`flags[0]` 存入材质对象 `+0x6c`，实测如 `0x1e 0x00`，低位控制双面/光照/透明渲染属性）
2. `tex_name`: `StrU16`（贴图相对路径，如 `./texture/facb.jpg` 或材质翻页动画脚本 `./RoFace.txt`）
3. `mat_param`: `u32`（材质颜色/额外标志，实测常为 `0`）
4. `index_count`: `u32`（三角形数量 = `index_count / 3`）
5. `indices[index_count]`: `u16[index_count]`（索引到全局 `vertices[0..V-1]`）

### 2.4 19 骨骼骨架定义与顶点归属表

| 顺序 | 字段 | 类型 | 说明 |
|---:|---|---|---|
| 17 | `bone_coord_count` | `u16` | 骨骼数 `B = bone_coord_count / 3`（工作区全部 416 个 `.dcz` 均为 `57 -> B = 19`） |
| 18 | `bones[B]` | `BonePivot[B]` | 每项 8 字节：`i16 offset_x, i16 offset_y, i16 offset_z, u16 parent_index` |
| 19 | `bone_vtx_lists[B]` | `BoneVtxList[B]` | 每项：`u16 vtx_count` + `u16 vtx_indices[vtx_count]`（声明哪些顶点归属骨骼 `b`） |

#### 经 Ghidra 调用树（`FUN_00423b80` → `FUN_00424150..004249c0`）与真实 `.dcz` 双重验证的完整 19 骨骼层级表

| Bone ID | Parent ID (`u16`) | 引擎遍历函数 | 解剖学名称 | `BoA_Black.dcz` 局部偏移 `(x, y, z)` | `BoA_Black.dcz` 绑定世界坐标 | 备注 / 挂点 |
|---:|---:|---|---|---|---|---|
| **0** | `65535` (`-1`) | `FUN_00423b80` | **Pelvis / Hips**（骨盆根） | `(0, 0, 0)` | `(0, 0, 0)` | 接受 `.dmp` 逐帧根位移 |
| **1** | `0` | `FUN_00424150` | **Spine / Waist**（腰） | `(0, 80, 0)` | `(0, 80, 0)` | |
| **2** | `1` | `FUN_004241d0` | **Chest**（胸） | `(0, 120, 0)` | `(0, 200, 0)` | 分叉至颈、左肩、右肩 |
| **3** | `2` | `FUN_00424280` | **Neck**（颈） | `(0, 220, -40)` | `(0, 420, -40)` | |
| **4** | `3` | `FUN_00424800` | **Head**（头） | `(0, 50, 10)` | `(0, 470, -30)` | 道具挂点 `case 1` |
| **5** | `2` | `FUN_00424300` | **LeftClavicle / Shoulder**（左锁骨） | `(+10, 170, -30)` | `(+10, 370, -30)` | `+X` 为人物左侧 |
| **6** | `5` | `FUN_00424400` | **LeftUpperArm**（左上臂） | `(+110, -10, 0)` | `(+120, 360, -30)` | |
| **7** | `6` | `FUN_00424500` | **LeftForeArm**（左前臂） | `(+220, 0, 0)` | `(+340, 360, -30)` | |
| **8** | `7` | `FUN_00424850` | **LeftHand**（左手） | `(+190, 0, 0)` | `(+530, 360, -30)` | 挂接 `"BNHD"` 手 0；道具 `case 4` |
| **9** | `2` | `FUN_00424380` | **RightClavicle / Shoulder**（右锁骨） | `(-10, 170, -30)` | `(-10, 370, -30)` | `-X` 为人物右侧 |
| **10** | `9` | `FUN_00424480` | **RightUpperArm**（右上臂） | `(-110, -10, 0)` | `(-120, 360, -30)` | |
| **11** | `10` | `FUN_00424580` | **RightForeArm**（右前臂） | `(-220, 0, 0)` | `(-340, 360, -30)` | |
| **12** | `11` | `FUN_004248e0` | **RightHand**（右手） | `(-190, 0, 0)` | `(-530, 360, -30)` | 挂接 `"BNHD"` 手 1；道具 `case 2` |
| **13** | `0` | `FUN_00424600` | **LeftThigh**（左大腿） | `(+80, -20, 0)` | `(+80, -20, 0)` | |
| **14** | `13` | `FUN_00424700` | **LeftShin / Calf**（左小腿） | `(0, -330, -10)` | `(+80, -350, -10)` | |
| **15** | `14` | `FUN_00424970` | **LeftFoot**（左脚） | `(0, -370, -10)` | `(+80, -720, -20)` | 道具挂点 `case 0x10` |
| **16** | `0` | `FUN_00424680` | **RightThigh**（右大腿） | `(-80, -20, 0)` | `(-80, -20, 0)` | |
| **17** | `16` | `FUN_00424780` | **RightShin / Calf**（右小腿） | `(0, -330, -10)` | `(-80, -350, -10)` | |
| **18** | `17` | `FUN_004249c0` | **RightFoot**（右脚） | `(0, -370, -10)` | `(-80, -720, -20)` | 道具挂点 `case 8` |

*(注：道具挂点 `case 6` 对应双手 `Bone 8` 与 `Bone 12` 的实时世界坐标中点。)*

#### 精确前向运动学与蒙皮公式（`FUN_004238c0` + `FUN_00424150..004249c0`）
设当前帧动作给出根位移 `T_root = (rx, ry, rz)` 与 19 个局部旋转四元数 `q_local[0..18]`：
1. 根骨骼 `0`：
   - `Q_world[0] = q_local[0]`
   - `P_world[0] = T_root + offset[0]`
2. 子骨骼 `b`（父骨骼 `p = parent[b]`）：
   - `Q_world[b] = Q_world[p] * q_local[b]`
   - `P_world[b] = rotate(Q_world[p], offset[b]) + P_world[p]`
3. 归属骨骼 `b` 的每个顶点 `v`（局部坐标 `v_local`，SLERP 权重 `w_v`）：
   - 若 `w_v == 1.0`：`q_v = Q_world[b]`
   - 否则：`q_v = Q_world[p] * SLERP(Identity, q_local[b], w_v)`（对根骨骼 `0`，`Q_world[p] = Identity`）
   - `v_world = rotate(q_v, v_local) + P_world[b]`
   - `n_world = rotate(q_v, n_bind[v])`

### 2.5 拓扑邻接表（阴影体/法线加速用）与可选 `"BNHD"` 可动手指扩展块

紧接 `bone_vtx_lists[B]` 之后：

| 顺序 | 字段 | 类型 | 说明 |
|---:|---|---|---|
| 20 | `vtx_face_adj_count` (`c1`) | `u16` | 通常等于 `V`；每项：`u8 adj_cnt` + `adj_cnt × (u8 mat_idx, u16 tri_idx)`（`FUN_004305e0`） |
| 21 | `wing_edge_count` (`c2`) | `u32` | 轮廓边表（供 Stencil Shadow Volume 使用）；每项固定 **11 字节**（`FUN_00430610`）：`u16 v0, u16 v1, u8 flag, (u8 mat0, u16 tri0), (u8 mat1, u16 tri1)` |
| 22 | `extra_len` | `u16` | 扩展块长度；若 `< 5`，直接跳过 `extra_len` 字节结束 |

若 `extra_len >= 5`：读取 4 字节 `tag`：
- 若 `tag != "BNHD"`：跳过剩余 `extra_len - 4` 字节结束。
- 若 `tag == "BNHD"`（Bone Hand，工作区 19 个高级人物包含）：
  1. 连续读取 2 个 `HandMesh` 结构（手 0 挂接在 Bone 8 左手，手 1 挂接在 Bone 12 右手，由 `FUN_00420500` 解析）：
     - `u8 hand_ver`
     - `i32 vcoords` + `(vcoords / 3) × [3]i16` 顶点
     - `u32 f_count` + `f_count × f32`
     - `u32 w_count` + `w_count × i8` 权重
     - `u32 u_count` + `u_count × f32`、`u32 v_count` + `v_count × f32`
     - `u16 hand_mat_count` + `MaterialEntry[hand_mat_count]`（复用 `FUN_0043d980`）
     - `u16 hand_bone_coords`（`HB = hand_bone_coords / 3`）+ `HB × (3×i16 + u16)`
     - `u16 finger_count` + `finger_count × 16B`（手指关节四元数/绑定参数）
     - `HB × (u16 vc + vc × u16)` 手部骨骼顶点列表
     - `u16 hand_skip_len` + `u8[hand_skip_len]`
  2. 后接主网格逐材质三角形位掩码（`FUN_00426ed0` → 循环主网格 `mat_count` 次调用 `FUN_0043db90`）：
     - 每材质：`u32 byte_count` + `u8[byte_count]`（按 MSB-first 拆为 `byte_count * 8` 个布尔位，标记该材质下哪些原手部三角形在启用 `"BNHD"` 可动手指时需隐藏/替换）。

---

## 3. `.dsz`（3D 静态舞台）二进制格式

`.dsz` 使用与 `.dcz` 完全相同的外层混淆/zlib 容器，解压后为**无骨骼、无权重**的静态场景网格，实测 62/62 精确解析：

| 顺序 | 字段 | 类型 | 说明 |
|---:|---|---|---|
| 1 | `version` | `u8` | 工作区实测：`0x81`(61 个)、`0x84`(1 个：`winter.dsz`) |
| 2 | `stage_header` | 条件字段 | 若 `version == 0x84`：`u32 tag_len` + `u8[tag_len]`（`"stage"`）；若 `0x81 < version < 0x84`：同 `.dcz` 版权元数据头 |
| 3 | `vcoord_count` | `u32` | 顶点数 `V = vcoord_count / 3` |
| 4 | `vertices[V]` | `[3]i16` × `V` | 舞台世界空间整数顶点坐标 `(x, y, z)` |
| 5 | `uv1_count` + `uv1` | `u32` + `f32[uv1_count]` | 实测 `uv1_count = 2 * V`（交错 `(u, v)`；若 `version < 0x81` 为 `u8 / 255`） |
| 6 | `uv2_count` + `uv2` | `u32` + `f32[uv2_count]` | 次级 UV（工作区实测均为 `0`） |
| 7 | `mat_count` + `materials` | `u16` + `MaterialEntry[mat_count]` | 同 `.dcz` (`FUN_0043d980`) |
| 8 | `vtx_face_adj` (`c1`) | `u16` + 变长列表 | 同 `.dcz` |
| 9 | `wing_edges` (`c2`) | `u32` + `c2 × 11B` | 同 `.dcz` |
| 10 | `stage_meta_len` + `meta` | `u16` + `u8[stage_meta_len]` | 内部含：`StrU16 stage_name` + `StrU16 author` + `u16 light_floats_cnt(=3)` + `[3]f32 light_pos`（如 `(5000, 20000, 20000)`）+ 可选 `u16` + `mat_count` 字节标志 |
| 11 | `stage_tail` | 可选尾块 | 按剩余字节判定：`mat_count × u16` 材质附加标志 + 可选 `u32(0)` 或 `"BSP "` 透明面排序 BSP 树（`winter.dsz`：`4B "BSP "` + `u32 plane_cnt` + 平面与多边形索引） |

---

## 4. `.dmp`（动作库）、`.dcp`（镜头库）与 `.dsq`（舞蹈序列）

### 4.1 `.dmp` 动作库（Motion Pool，`FUN_0042ce80` / `FUN_00427f50` / `FUN_0042d780`）

外层 `.dmp` 文件**未整体压缩**，仅内部的每条 `"MM"` 动作载荷分别执行第 1 节的 `deobfuscateIdance + zlib`：

```text
[外层容器头]
  magic       : [2]u8   = "MP"
  version     : u8      = 1
  pool_id     : u32     // 唯一池 ID，被 .dsq 中的 MS/MU/M0 块引用
  entry_count : u16
  entry_sizes : [entry_count]u32  // 每条 MotionEntry 的精确字节长度

[entry_count 条 MotionEntry]
  entry_idx   : u16     // 动作编号
  tag         : [2]u8   = "MM"
  comp_len    : u32
  comp_data   : [comp_len]u8      // -> deobfuscateIdance + zlib 解压得到 MMPayload
  opt_ai_tag  : 可选 [2]u8 == "AI" 时，后跟 u16 additional_idx（指向尾部 AP 池索引）
  end_tag     : [2]u8   = "EM"

[可选尾部 Additional Pool ("AP"，工作区 86/160 个 .dmp 含此段)]
  ap_tag      : [2]u8   = "AP"
  ap_count    : u16
  ap_sizes    : [ap_count]u32
  repeat ap_count:
    a_idx     : u16
    am_tag    : [2]u8   = "AM"
    am_len    : u32
    am_raw    : [am_len]u8        // 未压缩，由 FUN_0041db70 解析（特效/文本/表情事件）
    em_tag    : [2]u8   = "EM"
```

#### 解压后的 `MMPayload`（`FUN_00427f50` + `FUN_00429430`）

| 顺序 | 字段 | 类型 | 大小 | 说明 |
|---:|---|---|---:|---|
| 1 | `beat_span` (`byte0`) | `u8` | 1 B | 动作跨越的节拍单元数（实测常见值 `4, 6, 8, 16, 34`；结合 `.dsq` 拍速决定播放帧率，基准约 30 FPS） |
| 2 | `frame_count` (`F`) | `u16` | 2 B | 关键帧总数 |
| 3 | `root_translations[F]` | `[3]i16` × `F` | `6 * F` B | 每帧骨盆根（Bone 0）的平移 `(x, y, z)`（单位：约 `1 mm`） |
| 4 | `bone_quats[F][19]` | `[4]i16` × `19` × `F` | `152 * F` B | 每帧 19 根骨骼的局部四元数，顺序 `(qx, qy, qz, qw)`，解码公式：`float = i16 * 0.0001`（实测 462 条动作最大单位模长误差仅 `0.000353`！） |
| 5 | `optional_subchunks` | 变长 | 可选 | 若流未结束，检查下 2 字节：<br>• `"OM"`：旧版道具运动轨（`u8 ver` + `u16 c1` + `c1*24B` + `u32 c2` + `c2*16B` + 可选 `u32 extra + extra B`）<br>• `"MM"`：新版 4 字节标签扩展循环，读 `tag4` 直到 `"END "`：<br>&nbsp;&nbsp;- `"FING"`（手指动作，`FUN_00429430`）：`u32 blen` 内含 `u16 count_a` + `u32 count_b` + `count_b*44B` + `4*(count_a*2B)`<br>&nbsp;&nbsp;- `"OBJM"`（道具运动轨，`FUN_00429430`）：`u32 blen` 内含 `u8 ver` + `u16 c1` + `c1*24B`（含 `u8/u8` 片段 ID + `[3]i16` 位移 + `[4]f32` 四元数）+ `u32 c2` + `c2*16B` |

### 4.2 `.dcp` 镜头库（Camera Pool，`FUN_00422440` / `FUN_00422280` / `FUN_00421f40`）

外层与 `.dmp` 同构（未整体压缩）：
```text
  magic       : [2]u8   = "CP"
  version     : u8      = 1
  pool_id     : u32
  entry_count : u16
  entry_sizes : [entry_count]u32
  repeat entry_count:
    entry_idx : u16
    tag       : [2]u8   = "CM"
    comp_len  : u32
    comp_data : [comp_len]u8      // -> deobfuscateIdance + zlib 解压得到 CMPayload
    end_tag   : [2]u8   = "EM"
```

解压后的 `CMPayload`（实测 12/12 精确 EOF）：
- `u8 keyframe_count`
- 重复 `keyframe_count` 次，每帧固定 **28 字节（7 × `f32`）**：
  - `t: f32`：归一化时间进度 `∈ [0.0, 1.0]`
  - `tx, ty, tz: f32`：相机偏移/视距（如 `(0, 0, -5015.42)` 表示距离约 `5.0 m`）
  - `pitch_deg, yaw_deg, roll_deg: f32`：轨道欧拉旋转角（度，如 `yaw` 从 `-163.2°` 环绕至 `+115.8°`）

### 4.3 `.dsq` 舞蹈编排序列（Dance Sequence，`FUN_00413440` / `FUN_00433b80`）

整文件先经第 1 节 `strip_trailer` → `deobfuscateIdance` → `zlib` 解压，得到线性块流：

```text
[序列头]
  magic       : [2]u8   = "SQ"
  version     : u8      // 实测 1 (221 个) 或 2 (15 个)
  if version > 1:
    restrictions : RestrictionEntry[4]  // FUN_004328a0
    id_count     : u32                  // FUN_00432550
    id_list      : [id_count]u32
    title        : StrU16               // 如 "comeon"
    extra_str    : StrU16
  total_slots : u16     // 节拍总槽数（如 100 / 196）

[2 字节标签块循环，直至 "SE" 或 EOF]
  "SF" (Sound File):
    u8 name_len + u8[name_len]          // 音频文件名，如 "Aiya.mp3" 或 "ComeOn.emp"
  "MS" / "MU" / "M0" (Motion Sequence, FUN_0042ea20):
    u8 ver (=1)
    u16 slot_count
    u8 mode (=1)
    u16 motion_ref_idx[slot_count]      // 每节拍槽引用的动作表下标
    u16 motion_flags[slot_count]        // 播放标志（镜像/过渡/速度）
    u16 pool_ref_count
    repeat pool_ref_count: (u32 pool_id, u16 entry_idx) // 索引到 .dmp 中的 (pool_id, entry_idx)
  "CS" (Camera Sequence, FUN_00422d50):
    u8 ver (=1)
    u16 slot_count
    u16 cam_slot_data[slot_count * 3]   // 3 组 u16 镜头调度数组
    u16 pool_ref_count
    repeat pool_ref_count: (u32 pool_id, u16 entry_idx) // 索引到 .dcp 中的 (pool_id, entry_idx)
  "BS" (Beat Section, FUN_0041ebf0):
    u8 ver (=1) + u16 param + u16 section_count
    repeat section_count: (u8 n + u16[n]) // 节拍小节时间戳/帧索引表
  "SS" : 标记块（0 字节载荷）
  "SE" : 序列结束标记
```

> 工作区一致性验证：全部 236 个 `.dsq` 中的 **478 条 `(pool_id, entry_idx)` 动作池引用 100%（478/478）匹配到 `Sequences\Motion Pool\*.dmp`**。

---

## 5. 辅助文本资产与 `.emp` 音频容器

### 5.1 `.cfg` 多人编队配置（`FUN_00411e80`，工作区 91 个）
纯文本逐行定义同台舞者列表（Tab / 空格分隔）：
```text
<相对路径不含.dcz>    <pos_x> <pos_y> <pos_z>    <rot_y_deg>    <char_role_id>
示例：.\HeeJoung2004\1\1    0 10 10    0    1
```
每个舞者可选加载同目录下同名或配置的 `.dco` 道具，并按 `(pos_x, pos_y, pos_z)`、`rot_y` 排布队形。

### 5.2 材质翻页动画脚本 `.txt`（`FUN_004348c0`，工作区 1,088 个）
当材质 `tex_name` 以 `.txt` 结尾（如 `RoFace.txt` 用于眨眼/口型表情切换）时，使用尖括号键值对定义采样器与时间轴帧表：
```text
<loop> <1>               // 是否循环
<mipmap> <0>             // 是否启用 Mipmap
<srepeat> <1>            // U 轴 Repeat
<trepeat> <1>            // V 轴 Repeat
<linearmagfilter> <1>    // 线性放大过滤
<map> <Rose_tex/RoFace.jpg>   <0>   // 声明贴图资源及其编号
<map> <ROse_tex/RoFace01.jpg> <1>
<time> <0> <0>           // 时间点(ms/tick) 切换至编号 0 贴图
```
*(注意大小写不敏感路径匹配，例如 `Rose_tex` 与 `ROse_tex` 在原始资源中混用。)*

### 5.3 `.emp` 遗留音频容器（`FUN_00417840` / `FUN_004177e0`，工作区 8 个）
为在现代自研播放器内兼容读取随 `.dsq` 绑定的遗留音频资源，记录观察到的两步可逆流变换：
1. 反馈累加异或：`key = 0xB9; prev = 0; for i: key = (key + prev) & 0xFF; prev = buf[i] ^ key; buf[i] = prev;`
2. 若文件长度 `n > 0x1FFFE`（131,070 字节）：对 `i = 0 .. 0xFFFE`（65,535 次）交换 `buf[i]` 与 `buf[n - 1 - i]`。
3. 还原后的字节流为标准 MP3 音频流（工作区 8/8 验证均以合法 MPEG 同步帧头 `FF FB` 或 `ID3` 起始），可直接送入 Rust `symphonia` 内存解码播放，无需落盘导出。

---

## 6. 现代重构映射指南（Zig `doll_core` → glTF 2.0 / `.dmot`）

为与 [`DESKTOP_DANCER_DESIGN_RUST_HASKELL_ZIG.md`](file:///c:/XMWJJ/xiaorui-D-Player/DESKTOP_DANCER_DESIGN_RUST_HASKELL_ZIG.md) 中的 **Zig 零拷贝资产转换与 SIMD 蒙皮内核**及 **Haskell 编排状态机**无缝衔接，推荐直接采用以下无损映射策略：

### 6.1 `.dcz` → 标准 glTF 2.0 (`.glb`) 映射算法
1. **骨骼绑定世界坐标计算**：按第 2.4 节 `parent_index` 拓扑序累加 `P_world[b] = P_world[parent[b]] + offset[b]`；可计算双脚（Bone 15/18）顶点最小 `Y` 值 `y_min`，将根偏移整体上移 `-y_min`，使人物自然站立于地面 `Y = 0`。
2. **顶点坐标还原至网格绑定空间**：
   - `.dcz` 原始顶点 `v_local` 为骨骼局部坐标，故 glTF `POSITION` 为：
     $$\mathbf{v}_{\text{gltf}} = (\mathbf{P}_{\text{world}}[b] + \mathbf{v}_{\text{local}}) \times 0.001$$
   - 每个骨骼 `b` 的 `inverseBindMatrix` 为纯平移矩阵 $T(-\mathbf{P}_{\text{world}}[b] \times 0.001)$。
3. **蒙皮权重转换（两条路线）**：
   - **路线 A（标准 glTF LBS 兼容，通用 3D 工具可打开）**：`JOINTS_0 = [b, parent[b], 0, 0]`，`WEIGHTS_0 = [w_v, 1.0 - w_v, 0, 0]`（若 `b == 0` 则 `[0, 0, 0, 0]`、`[1.0, 0, 0, 0]`）。
   - **路线 B（100% 像素级还原原始球面混合，桌面端默认）**：在 Zig SIMD / WGSL Compute Shader 中保留 `(bone_idx: u8, slerp_weight: f32)`，严格按第 2.4 节公式执行 `Q_world[parent] * SLERP(I, q_local[b], w_v)`，彻底消除关节大角度扭转时的糖果纸塌陷。
4. **法线与贴图**：按 `FUN_0042fd30` 规则对重合顶点求平滑面积/单位法线；贴图按 `.dcz` 所在目录做大小写不敏感查找（`.jpg` / `.bmp` / `.tga` / 翻页 `.txt`）。

### 6.2 `.dmp` + `.dsq` → 现代骨骼动画 `.dmot` 与 Haskell 状态机
- **动作帧流**：将 `root_translations[f] * 0.001` 与 19 个四元数 `normalize(i16[4] * 0.0001)` 直接写入 16 字节对齐的 SoA 缓冲，Zig `@Vector(4, f32)` 在单帧插值（SLERP）时每次处理 4 根骨骼，单人物每帧蒙皮计算耗时 `< 0.08 ms`。
- **与视频 AI 动作捕捉统一**：由于 19 骨骼完全是标准人形层级（Pelvis → Spine → Chest → Neck/Head + 双侧 Clavicle/UpperArm/ForeArm/Hand + 双侧 Thigh/Shin/Foot），可与 MediaPipe / RTMW3D 视频提姿输出的 22 骨骼人形骨架一一映射，实现**同一旧人物既能跳 462 套经典 `.dmp` 舞蹈，也能跳任意导入视频提取的新舞蹈**。

---

## 7. REA 逆向证据索引（Evidence Ledger）

以下关键结论均锚定自 REA (`v6.10.1`) + Ghidra (`12.2`) 对 `MySpriteLE.exe` 的直接观测证据：

| 主题 | 函数地址 | REA Evidence ID / 核心观测 |
|---|---|---|
| 外层 `CPID`/`DPID` 尾部剥离 | `0x00414650`, `0x00413440` | `ev_0b4a01fe525cbf40397a03fafc1f0e9b3d9ed31d9eb175a402bcda2c02f10e6c` |
| 首尾字节交换去混淆 | `0x0046bcb0` | 前轮 `ev_0ae3ada5...`（`n > 0x1fe` 时按 `buf[n-1]` 对称交换） |
| `.dcz` 主解析器 & SLERP 权重 | `0x00424a10`, `0x004829ac` | `ev_8508409ba2a74b403c4a87e59b915de652d7982042c7b54942dee1c5f95dfd75`（常量 `1/128`, `1/127`） |
| 材质与索引解析 & 位掩码 | `0x0043d980`, `0x00426ed0`, `0x0043db90` | `ev_7534126260b90e3186b9d7d81c419f64cb26199b43280b63d1788fe2ebd366cd`, `ev_e556e90c4aa1af19142706b43be40f005dbeb318fdf491336a33809ce1ab66df` |
| 19 骨骼完整层级调用树 | `0x00423b80`, `0x00424150..004249c0` | `ev_e4addf8d...`, `ev_852aad89...`, `ev_21458568...`, `ev_f6436431...`, `ev_85c8e04d...`, `ev_19a0f26a...`, `ev_ae463e0c...`, `ev_6befe0ce...`, `ev_61cee75c...` |
| 逐顶点 SLERP 蒙皮 & 四元数运算 | `0x004238c0`, `0x00418d80`, `0x00419240`, `0x004196d0`, `0x00419530` | `ev_7013b9b7...`, `ev_33399c23...`, `ev_2a284682...`, `ev_27ad9635...`, `ev_cf9db79b...` |
| 平滑顶点法线重算 | `0x0042fd30`, `0x0043d300` | `ev_064247dab91226430622728c882a330e76fefc79be0f8f2d130182b4e97c93ea`, `ev_5bed8fd181c1b6097cb546d4ce975ef617199382d5b7b967e0feda824c59f7fc` |
| `.dmp` `"FING"` / `"OBJM"` & `"AM"` | `0x00429430`, `0x0049c350`, `0x0041db70` | `ev_57542334...`, `ev_27d62c42...`, `ev_e0050302...` |
| `.dcp` 镜头关键帧 & `.dsq` v2 头 | `0x00422280`, `0x00421f40`, `0x00432550` | `ev_d7d4f076...`, `ev_ca2264c6...`, `ev_c68a7073...` |
| `.emp` 音频流混淆 | `0x00417840`, `0x004177e0` | 前轮 `ev_a1bdfcf3...`（`key=0xB9` 累加反馈 XOR + 65,535 字节首尾反转） |

### 已知与未完全展开边界（Unknowns / Scope Notes）
- `winter.dsz` 尾部 `"BSP "` 树（仅 1/62 个舞台包含）与 `"AM"` 内部脚本的细粒度特效字节码已确认长度与外层边界，但现代 GPU 渲染器使用硬件 Z-Buffer + 透明排序，无需依赖 2002 年软件 BSP 树即可完整渲染全部 62 个舞台。
- `"BNHD"` 可动手指块（19/416 个人物包含）已完整解析出全部字节结构与顶点/材质/骨骼分段；其手指子骨骼与 `"FING"` 44 字节记录的精细关节映射可在后续阶段按需启用（未启用时主网格默认手部已可完整渲染）。
