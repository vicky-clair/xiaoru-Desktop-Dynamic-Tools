# Xiaoru Desktop Dynamic Tools — 动画制作与适配完全教程

> 本文档面向动画师、技术美术与爱好者，完整讲解如何从零制作舞蹈动画（支持 **Blender 手K / Mixamo / MMD `.vmd` / `.bvh` / AI 视频动捕**），并将其规范打包为 **Xiaoru Desktop Dynamic Tools** 可直接加载播放的 **`.dmp` 动作库** 与 **`.dsq` 整曲音画同步编舞**。

---

## 1. 先理解本软件的动画工作机制

本软件的 3D 人偶动画由两层资产协作驱动：

```mermaid
flowchart LR
    DCC["1. 动作制作<br/>Blender / Mixamo / VMD / BVH / 视频动捕"]
    EXP["2. 骨骼重定向 & 导出<br/>映射至 19 根标准骨骼<br/>30 FPS 局部四元数 JSON"]
    DMP["3. 打包动作库 (.dmp)<br/>tools/pack_animation.py pack-dmp<br/>分配全局唯一 PoolID"]
    DSQ["4. 编排整曲 (.dsq)<br/>tools/pack_animation.py pack-dsq<br/>绑定 MP3/WAV 配乐与节拍段"]
    APP["5. 导入本软件播放<br/>单段循环 (.dmp) 或<br/>全曲节拍同步 (.dsq + 音乐)"]

    DCC --> EXP --> DMP --> DSQ --> APP
    DMP -.单段自由动作模式.-> APP
```

| 播放模式 | 所需文件 | 适用场景 |
| --- | --- | --- |
| **单段自由动作模式** | 仅需 1 个 **`.dmp`** 文件 | 制作待机呼吸、挥手、循环街舞片段；面板支持调节「舞速倍率」和切换片段编号。 |
| **整曲音画同步模式** | **`.dsq`** + 对应 **`.dmp`** + **配乐（`.mp3/.wav/.flac/.ogg`）** | 制作完整的一首歌编舞，程序按音乐实时播放进度与总拍数精确锁拍切换每个动作段。 |

---

## 2. 制作前必读：19 骨骼规范与坐标系约定

> 这是保证动画导入后**动作不倒立、不镜像、不穿模**的最关键规范。

### 2.1 坐标系与时间基准
- **坐标系**：右手坐标系、**`+Y` 向上**、**`+Z` 朝前（角色面向桌面用户）**、**`+X` 为角色自身左侧**（正对屏幕看在画面右侧）。
- **绑定姿态（Bind Pose）**：标准 **T-Pose**（双臂水平沿 `+X / -X` 伸直，掌心向下，双腿垂直向下，脚尖指向 `+Z`）。在 T-Pose 下所有骨骼的局部旋转均为单位四元数 `(0, 0, 0, 1)`。
- **推荐帧率**：**30 FPS**（引擎在单段模式默认按 `30 FPS` 播放；帧间自动执行四元数 SLERP 插值，因此在 60 FPS 显示器上也能丝滑流畅）。
- **四元数格式**：每帧每根骨骼记录**相对父骨骼的局部旋转单位四元数**，字段顺序为 **`[x, y, z, w]`**（注意：Blender 的 `Quaternion` 默认是 `(w, x, y, z)`，导出脚本中必须重排为 `(x, y, z, w)`！）。
- **根节点参考高度**：`root_translations` 的 `Y` 分量在站立第 0 帧建议取 **`2450`** 左右（与内置角色骨架重定向比例一致；若下蹲则减小，起跳则增大）。

### 2.2 标准 19 骨骼索引与主流骨架映射表

下表经实测校验，必须严格按照 **`0 ~ 18`** 顺序导出：

| 索引 | 英文规范名 | 中文部位 | 父骨骼 | 绑定世界参考坐标 `(X, Y, Z)` | Mixamo 对应骨骼 | VRM / Unity Humanoid | MMD (PMX) 对应骨骼 |
| :---: | --- | --- | :---: | --- | --- | --- | --- |
| **0** | `Hips` | 骨盆（根） | `-1` | `(0, 0, 0)` | `mixamorig:Hips` | `Hips` | `センター` / `下半身` |
| **1** | `Spine` | 下腰 | `0` | `(0, 80, 0)` | `mixamorig:Spine` | `Spine` | `上半身` |
| **2** | `Chest` | 胸腔 | `1` | `(0, 200, 0)` | `mixamorig:Spine2` | `Chest` / `UpperChest` | `上半身2` |
| **3** | `Neck` | 颈部 | `2` | `(0, 420, -40)` | `mixamorig:Neck` | `Neck` | `首` |
| **4** | `Head` | 头部 | `3` | `(0, 470, -30)` | `mixamorig:Head` | `Head` | `頭` |
| **5** | `LeftShoulder` | 左锁骨 | `2` | `(+10, 370, -30)` | `mixamorig:LeftShoulder` | `LeftShoulder` | `左肩` |
| **6** | `LeftUpperArm` | 左上臂 | `5` | `(+120, 360, -30)` | `mixamorig:LeftArm` | `LeftUpperArm` | `左腕` |
| **7** | `LeftLowerArm` | 左前臂 | `6` | `(+340, 360, -30)` | `mixamorig:LeftForeArm` | `LeftLowerArm` | `左ひじ` |
| **8** | `LeftHand` | 左手 | `7` | `(+530, 360, -30)` | `mixamorig:LeftHand` | `LeftHand` | `左手首` |
| **9** | `RightShoulder` | 右锁骨 | `2` | `(-10, 370, -30)` | `mixamorig:RightShoulder` | `RightShoulder` | `右肩` |
| **10** | `RightUpperArm` | 右上臂 | `9` | `(-120, 360, -30)` | `mixamorig:RightArm` | `RightUpperArm` | `右腕` |
| **11** | `RightLowerArm` | 右前臂 | `10` | `(-340, 360, -30)` | `mixamorig:RightForeArm` | `RightLowerArm` | `右ひじ` |
| **12** | `RightHand` | 右手 | `11` | `(-530, 360, -30)` | `mixamorig:RightHand` | `RightHand` | `右手首` |
| **13** | `LeftUpperLeg` | 左大腿 | `0` | `(+80, -20, 0)` | `mixamorig:LeftUpLeg` | `LeftUpperLeg` | `左足` |
| **14** | `LeftLowerLeg` | 左小腿 | `13` | `(+80, -350, -10)` | `mixamorig:LeftLeg` | `LeftLowerLeg` | `左ひざ` |
| **15** | `LeftFoot` | 左脚 | `14` | `(+80, -720, -20)` | `mixamorig:LeftFoot` | `LeftFoot` | `左足首` |
| **16** | `RightUpperLeg` | 右大腿 | `0` | `(-80, -20, 0)` | `mixamorig:RightUpLeg` | `RightUpperLeg` | `右足` |
| **17** | `RightLowerLeg` | 右小腿 | `16` | `(-80, -350, -10)` | `mixamorig:RightLeg` | `RightLowerLeg` | `右ひざ` |
| **18** | `RightFoot` | 右脚 | `17` | `(-80, -720, -20)` | `mixamorig:RightFoot` | `RightFoot` | `右足首` |

---

## 3. 动作制作路线选择（4 种方式）

你可以按自己的技能栈任选一种路线准备原始动画：

### 路线 A：Mixamo 免费动作库 + Blender（最适合快速上手）
1. 在 [Mixamo](https://www.mixamo.com/) 下载任意 `Dance` 舞蹈动作（格式选 **FBX Binary**，帧率选 **30 FPS**，推荐勾选 **In Place（原地动作）**，Skin 选 With Skin）。
2. 在 **Blender 4.x** 中 `File -> Import -> FBX` 导入该动作。
3. 直接使用第 4 节的 **Blender 导出脚本**，无需手动重绑即可把 Mixamo 骨骼自动映射并导出为 19 骨骼 JSON！

### 路线 B：Blender 纯手工 K 帧（完全原创动作）
1. 在 Blender 中按第 2.2 节的 19 根骨骼名称（`Hips`, `Spine`, ...）建一套 T-Pose 骨架（或直接复用 Mixamo 骨架）。
2. 将时间轴帧率设为 **30 FPS**，按节拍长度设定总帧数（例如 `120 BPM` 音乐下，1 拍 = `0.5 秒 = 15 帧`，8 拍动作 = `120 帧`）。
3. **循环动作技巧**：让第 `0` 帧与第 `N` 帧姿态完全一致，导出范围设为 `0 .. N-1`，即可实现零卡顿无缝循环。

### 路线 C：MMD (`.vmd`) 或通用动捕 (`.bvh`) 转换
1. 在 Blender 中安装免费插件 **MMD Tools**（导入 `.pmx` + `.vmd`）或内置 **Motion Capture (`.bvh`)** 导入器。
2. 如骨架为 A-Pose（手臂下垂约 45°），建议先在 Blender 中用 **Rokoko Studio Live** 或 **ARP / Auto-Rig Pro** 将动作重定向到标准 T-Pose 的 19 骨骼骨架上，否则导入后双臂会整体偏高或偏低。
3. 导出为 19 骨骼 JSON 并打包。

### 路线 D：手机/舞蹈视频 → AI 视频动捕
1. 录制一段正面全身、光线充足的舞蹈视频（或使用开源 MV 片段）。
2. 使用 **DeepMotion / Plask / Move.ai / MediaPipe + Video2BVH** 提取 3D 人体骨骼动画（导出 `.fbx` 或 `.bvh`）。
3. 导入 Blender，在曲线编辑器（Graph Editor）中执行 `Key -> Smooth (Gaussian)` 消除抖动，将角色位置归中到原点后，按第 4 节脚本导出。

---

## 4. 从 Blender 导出 19 骨骼关键帧 JSON

在 Blender 中选中带动画的骨架对象（Armature），切换到 **Scripting** 工作区，新建脚本并粘贴以下代码运行：

```python
import bpy
import json
import math
from mathutils import Matrix, Quaternion

# 标准 19 骨骼映射表：每个槽位可写多个候选骨骼名（兼容自定义骨架与 Mixamo）
BONE_CANDIDATES = [
    ["Hips", "mixamorig:Hips"],                    # 0: 骨盆根
    ["Spine", "mixamorig:Spine"],                  # 1: 下腰
    ["Chest", "Spine2", "mixamorig:Spine2"],       # 2: 胸腔
    ["Neck", "mixamorig:Neck"],                    # 3: 颈部
    ["Head", "mixamorig:Head"],                    # 4: 头部
    ["LeftShoulder", "mixamorig:LeftShoulder"],    # 5: 左锁骨
    ["LeftUpperArm", "mixamorig:LeftArm"],         # 6: 左上臂
    ["LeftLowerArm", "mixamorig:LeftForeArm"],     # 7: 左前臂
    ["LeftHand", "mixamorig:LeftHand"],            # 8: 左手
    ["RightShoulder", "mixamorig:RightShoulder"],  # 9: 右锁骨
    ["RightUpperArm", "mixamorig:RightArm"],       # 10: 右上臂
    ["RightLowerArm", "mixamorig:RightForeArm"],   # 11: 右前臂
    ["RightHand", "mixamorig:RightHand"],          # 12: 右手
    ["LeftUpperLeg", "mixamorig:LeftUpLeg"],       # 13: 左大腿
    ["LeftLowerLeg", "mixamorig:LeftLeg"],         # 14: 左小腿
    ["LeftFoot", "mixamorig:LeftFoot"],            # 15: 左脚
    ["RightUpperLeg", "mixamorig:RightUpLeg"],     # 16: 右大腿
    ["RightLowerLeg", "mixamorig:RightLeg"],       # 17: 右小腿
    ["RightFoot", "mixamorig:RightFoot"],          # 18: 右脚
]

# Blender (右手 Z-up, -Y 朝前) -> 本引擎 (右手 Y-up, +Z 朝前) 坐标变换矩阵
BLENDER_TO_ENGINE = Matrix((
    (1.0,  0.0,  0.0, 0.0),
    (0.0,  0.0,  1.0, 0.0),
    (0.0, -1.0,  0.0, 0.0),
    (0.0,  0.0,  0.0, 1.0),
))
ENGINE_TO_BLENDER = BLENDER_TO_ENGINE.inverted()

# 配置导出参数（请按需修改）
OUTPUT_JSON = r"C:\temp\my_dance_clip.json"
POOL_ID_HEX = "0x58440010"  # 自定义唯一 PoolID（勿与已有 .dmp 冲突）
ENTRY_IDX = 0               # 本动作在池内的条目编号
BEAT_SPAN = 8               # 本段动作跨越的节拍数（如 8 拍或 16 拍）
ROOT_SCALE = 2450.0         # 将米制根高度映射到引擎标准骨盆参考高度 (~2450)

arm = bpy.context.active_object
assert arm and arm.type == "ARMATURE", "请先选中骨架对象 (Armature)！"

# 查找 19 根 PoseBone
pose_bones = []
for idx, names in enumerate(BONE_CANDIDATES):
    pb = next((arm.pose.bones.get(n) for n in names if arm.pose.bones.get(n)), None)
    pose_bones.append(pb)
    if pb is None:
        print(f"[警告] 未找到骨骼 {idx} ({names})，将填充单位四元数")

# 记录绑定姿态（Rest Pose）在引擎坐标系下的旋转矩阵
rest_rot_eng = []
for pb in pose_bones:
    if pb is None:
        rest_rot_eng.append(Matrix.Identity(3))
    else:
        m = (BLENDER_TO_ENGINE @ pb.bone.matrix_local @ ENGINE_TO_BLENDER).to_3x3()
        rest_rot_eng.append(m)

PARENTS = [-1, 0, 1, 2, 3, 2, 5, 6, 7, 2, 9, 10, 11, 0, 13, 14, 0, 16, 17]

scene = bpy.context.scene
f_start, f_end = scene.frame_start, scene.frame_end
roots = []
quats_frames = []

# 计算第 0 帧骨盆基准高度，将站立高度对齐至约 2450
scene.frame_set(f_start)
hips_pb = pose_bones[0]
hips_z0 = (arm.matrix_world @ hips_pb.head).z if hips_pb else 1.0
scale_factor = ROOT_SCALE / max(hips_z0, 0.2)

for f in range(f_start, f_end + 1):
    scene.frame_set(f)
    # 1. 导出根节点位移（Blender X,Y,Z -> 引擎 X, Z, -Y）
    if hips_pb:
        wpos = arm.matrix_world @ hips_pb.head
        roots.append([wpos.x * scale_factor, wpos.z * scale_factor, -wpos.y * scale_factor])
    else:
        roots.append([0.0, ROOT_SCALE, 0.0])

    # 2. 计算 19 根骨骼在引擎坐标系中的世界增量旋转，再求父子局部旋转四元数
    world_delta = []
    for i, pb in enumerate(pose_bones):
        if pb is None:
            world_delta.append(Quaternion((1.0, 0.0, 0.0, 0.0)))
        else:
            cur_eng = (BLENDER_TO_ENGINE @ pb.matrix @ ENGINE_TO_BLENDER).to_3x3()
            delta_mat = cur_eng @ rest_rot_eng[i].inverted()
            world_delta.append(delta_mat.to_quaternion().normalized())

    frame_q = []
    for i in range(19):
        p = PARENTS[i]
        lq = world_delta[i] if p < 0 else (world_delta[p].inverted() @ world_delta[i]).normalized()
        # 注意重排为本引擎约定的 [x, y, z, w] 顺序！
        frame_q.append([round(lq.x, 5), round(lq.y, 5), round(lq.z, 5), round(lq.w, 5)])
    quats_frames.append(frame_q)

payload = {
    "pool_id": POOL_ID_HEX,
    "clips": [
        {
            "entry_idx": ENTRY_IDX,
            "beat_span": BEAT_SPAN,
            "root_translations": roots,
            "bone_quats": quats_frames,
        }
    ],
}

with open(OUTPUT_JSON, "w", encoding="utf-8") as fp:
    json.dump(payload, fp)
print(f"[完成] 已导出 {len(roots)} 帧至 {OUTPUT_JSON}")
```

---

## 5. 使用内置脚本打包 `.dmp` 动作库与 `.dsq` 整曲编舞

本仓库已自带零依赖 Python 打包工具 [`tools/pack_animation.py`](../tools/pack_animation.py)。

### 5.1 打包单段或多段动作库（`.dmp`）

> 提示：同一个 `.dmp` 的 `clips` 数组里可以放多段不同舞步（如 `entry_idx: 0` 待机、`1` 主歌、`2` 副歌、`3` 转身），并赋予该文件一个全局唯一的 32 位十六进制 `pool_id`（建议自制动作统一使用 `0x58440001` ~ `0x5844FFFF` 区间，避免与现有资产冲突）。

```powershell
python tools/pack_animation.py pack-dmp C:\temp\my_dance_clip.json importable_assets\Motions\my_dance.dmp
```

### 5.2 编排整曲音画同步序列（`.dsq`）

如果想让人偶跟着一首完整的 `.mp3 / .wav / .flac / .ogg` 歌曲按节拍切换多段动作，只需编写一份简单的编舞清单 JSON（例如 `my_song_seq.json`）：

```json
{
  "sound_file": "my_song.mp3",
  "refs": [
    { "pool_id": "0x58440010", "entry_idx": 0 },
    { "pool_id": "0x58440010", "entry_idx": 1 },
    { "pool_id": "0x58440010", "entry_idx": 2 }
  ],
  "segments": [
    { "ref_idx": 0, "slot_len": 16 },
    { "ref_idx": 1, "slot_len": 32 },
    { "ref_idx": 2, "slot_len": 32 },
    { "ref_idx": 1, "slot_len": 32 },
    { "ref_idx": 0, "slot_len": 16 }
  ]
}
```

**对拍计算公式**：
- 先测出歌曲的 **BPM（每分钟拍数）** 与 **总时长（秒）**；
- 整曲总节拍数 $\text{total\_slots} \approx \text{round}\left(\frac{\text{歌曲秒数} \times \text{BPM}}{60}\right)$；
- 例如一首 `128 BPM`、时长 `180 秒` 的歌约有 `384` 拍（48 个八拍小节）；让 `segments` 中所有 `slot_len` 之和等于该总拍数，程序就会在播放音乐时严格按 `(当前播放秒数 / 歌曲总秒数) * total_slots` 精确踩点切换动作！

运行命令打包为 `.dsq`：
```powershell
python tools/pack_animation.py pack-dsq my_song_seq.json importable_assets\Sequences\my_song.dsq
```

### 5.3 一键生成示例测试动画（5 秒体验全流程）

想先不装 Blender 就测试自制动画导入？直接运行：
```powershell
python tools/pack_animation.py demo --out-dir my_test_pack --sound my_song.mp3
python tools/pack_animation.py inspect my_test_pack\Motions\demo_wave.dmp
python tools/pack_animation.py inspect my_test_pack\Sequences\demo_wave.dsq
```

---

## 6. 适配并导入 Xiaoru Desktop Dynamic Tools

1. **按标准目录归放文件**：
   ```text
   你的资产目录/
   ├── Characters/     # 已有或自制的 .dcz 人偶模型与贴图
   ├── Motions/        # 放入刚生成的 my_dance.dmp
   ├── Sequences/      # 放入刚生成的 my_song.dsq
   └── Sounds/         # 放入对应配乐 my_song.mp3（文件名须与 .dsq 的 sound_file 一致）
   ```
2. **单段动作快速预览**：
   - 打开控制面板 →「桌面 3D 人偶与单段动作」→ 点击 **「导入 .dmp」**，选中 `my_dance.dmp` 即可立即预览；
   - 如包含多个片段，可拖动 **「动作段」** 滑块逐个检查，并拖动 **「旋转角度」** 从 360° 检查关节过渡是否自然。
3. **整曲音画同步验收**：
   - 在控制面板点击 **「关联资产目录」**（如已关联，重启或重新关联即可刷新 `PoolID` 索引）；
   - 在 **「舞曲音乐与整曲编舞 (.dsq)」** 下拉框中搜索 `my_song` 选中播放，检查进度条总时长、动作切换卡点与音乐节拍是否吻合。

---

## 7. 桌面场景适配技巧与常见坑排查

| 常见问题 | 原因说明 | 解决方案 |
| --- | --- | --- |
| **动作导入后双臂举得太高/太低** | 原动画基于 A-Pose 骨架制作，但未以 T-Pose 作为零旋转参考 | 在 Blender 中将骨架 Rest Pose 调整为标准 T-Pose（或使用重定向插件将动作烘焙到 T-Pose 骨架）后再导出。 |
| **角色左右手镜像、朝向背对屏幕** | 未执行 Z-up → Y-up 坐标转换，或四元数按 `(w, x, y, z)` 写入 | 确认使用第 4 节的 `BLENDER_TO_ENGINE` 变换，且四元数严格按 `[x, y, z, w]` 顺序写出。 |
| **人物跳舞时大幅度平移或跳出窗口** | 大舞台走位动作根位移过大 | 本软件引擎已自动将水平摇摆限幅在 `±16%` 身高内；制作时仍建议勾选 **In Place（原地动作）**，观感最自然。 |
| **导入 `.dsq` 后人偶一动不动** | `.dsq` 引用的 `pool_id` 在 `Motions/` 目录中未索引到 | 用 `pack_animation.py inspect` 核对 `.dmp` 的 `pool_id` 是否与 `.dsq` 一致，并确保 `.dmp` 已放入已关联的资产目录。 |
| **动作在特定帧突然抽搐/翻转 360°** | 导出四元数未归一化或相邻帧出现反号跳变 | `pack_animation.py` 会自动归一化，引擎 SLERP 已内置最短弧反号修正（`dot < 0` 自动取反）；若仍抽搐请检查 Blender 原始曲线是否存在欧拉万向锁跳变。 |
| **音乐播完动作提前/延后结束** | 音频首尾有较长静音段，导致 `total_slots` 与实际旋律错位 | 裁剪 MP3 首尾多余空白静音，或把前奏/尾奏拍数计入 `segments` 首尾的待机段落中。 |
