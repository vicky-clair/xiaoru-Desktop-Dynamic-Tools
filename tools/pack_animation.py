#!/usr/bin/env python3
"""
Xiaoru Desktop Dynamic Tools — 动画资产打包与校验工具 (tools/pack_animation.py)

零第三方依赖（仅使用 Python 3 标准库），提供以下功能：
1. `pack-dmp` ：将 Blender 导出的 19 骨骼关键帧 JSON 打包为标准 `.dmp` 动作库；
2. `pack-dsq` ：将整曲节拍编舞清单 JSON 打包为标准 `.dsq` 舞曲序列；
3. `demo`     ：一键生成可直接导入本软件测试的示例动作 `demo_wave.dmp` 与 `demo_wave.dsq`；
4. `inspect`  ：解析并校验任意 `.dmp` / `.dsq` 文件的头信息、PoolID 与段落表。
"""

from __future__ import annotations

import argparse
import json
import math
import struct
import zlib
from pathlib import Path
from typing import Any

BONE_COUNT = 19


def obfuscate_zlib(plain: bytes) -> bytes:
    """将明文载荷执行 RFC-1950 zlib 压缩，并按容器规范做首尾镜像字节交换混淆。"""
    comp = bytearray(zlib.compress(plain, level=6))
    n = len(comp)
    if n > 0x1FE:
        # 混淆与反混淆互为逆操作：取末字节 k，交换前 k 字节与倒数第 2 字节起的 k 字节
        k = comp[n - 1]
        if k != 0 and k * 2 < n:
            for i in range(k):
                j = n - 2 - i
                comp[i], comp[j] = comp[j], comp[i]
    return bytes(comp)


def deobfuscate_inflate(raw: bytes) -> bytes:
    """反混淆并解压容器载荷（用于 inspect 校验）。"""
    buf = bytearray(raw)
    n = len(buf)
    if n > 0x1FE:
        k = buf[n - 1]
        if k != 0 and k * 2 < n:
            for i in range(k):
                j = n - 2 - i
                buf[i], buf[j] = buf[j], buf[i]
    return zlib.decompress(bytes(buf))


def clamp_i16(v: float) -> int:
    return max(-32768, min(32767, int(round(v))))


def normalize_quat(q: list[float]) -> tuple[float, float, float, float]:
    qx, qy, qz, qw = float(q[0]), float(q[1]), float(q[2]), float(q[3])
    length = math.sqrt(qx * qx + qy * qy + qz * qz + qw * qw)
    if length < 1e-6:
        return (0.0, 0.0, 0.0, 1.0)
    return (qx / length, qy / length, qz / length, qw / length)


def encode_mm_payload(clip: dict[str, Any]) -> bytes:
    """将单段动作 JSON 编码为压缩混淆后的 `"MM"` 载荷。"""
    beat_span = int(clip.get("beat_span", 8)) & 0xFF
    roots: list[list[float]] = clip["root_translations"]
    quats_frames: list[list[list[float]]] = clip["bone_quats"]

    frame_count = len(roots)
    if frame_count == 0 or len(quats_frames) != frame_count:
        raise ValueError("root_translations 与 bone_quats 帧数必须一致且大于 0")
    if frame_count > 65535:
        raise ValueError(f"单段动作帧数不能超过 65535，当前为 {frame_count}")

    out = bytearray()
    out += struct.pack("<BH", beat_span, frame_count)

    # 1. 写入逐帧根节点位移 [x, y, z] (i16)
    for r in roots:
        if len(r) != 3:
            raise ValueError("每帧 root_translations 必须包含 3 个数值 [x, y, z]")
        out += struct.pack("<hhh", clamp_i16(r[0]), clamp_i16(r[1]), clamp_i16(r[2]))

    # 2. 写入逐帧 19 根骨骼局部单位四元数 (x, y, z, w)，量化因子 10000
    for f_idx, frame_bones in enumerate(quats_frames):
        if len(frame_bones) != BONE_COUNT:
            raise ValueError(f"第 {f_idx} 帧骨骼数量必须为 {BONE_COUNT}，当前为 {len(frame_bones)}")
        for q in frame_bones:
            qx, qy, qz, qw = normalize_quat(q)
            out += struct.pack(
                "<hhhh",
                clamp_i16(qx * 10000.0),
                clamp_i16(qy * 10000.0),
                clamp_i16(qz * 10000.0),
                clamp_i16(qw * 10000.0),
            )

    return obfuscate_zlib(bytes(out))


def pack_dmp(spec: dict[str, Any], out_path: Path) -> None:
    """将动作库 JSON 打包为标准 `.dmp` 文件。"""
    pool_id_raw = spec["pool_id"]
    pool_id = int(pool_id_raw, 0) if isinstance(pool_id_raw, str) else int(pool_id_raw)
    clips: list[dict[str, Any]] = spec["clips"]
    if not clips:
        raise ValueError("clips 不能为空")

    encoded_clips: list[tuple[int, bytes]] = []
    for idx, clip in enumerate(clips):
        entry_idx = int(clip.get("entry_idx", idx)) & 0xFFFF
        payload = encode_mm_payload(clip)
        encoded_clips.append((entry_idx, payload))

    out = bytearray()
    # 9 字节标准 "MP" 文件头 + count * u32 条目体积表
    out += b"MP"
    out += struct.pack("<BIH", 1, pool_id & 0xFFFFFFFF, len(encoded_clips))
    for _, payload in encoded_clips:
        # 每条记录体积 = entry_idx(2) + "MM"(2) + comp_len(4) + payload + "EM"(2)
        out += struct.pack("<I", len(payload) + 10)

    for entry_idx, payload in encoded_clips:
        out += struct.pack("<H", entry_idx)
        out += b"MM"
        out += struct.pack("<I", len(payload))
        out += payload
        out += b"EM"

    out_path.parent.mkdir(parents=True, exist_ok=True)
    out_path.write_bytes(bytes(out))
    print(f"[OK] 已生成动作库: {out_path} (pool_id=0x{pool_id:08X}, 动作段={len(encoded_clips)}, 体积={len(out)} B)")


def pack_dsq(spec: dict[str, Any], out_path: Path) -> None:
    """将整曲编舞清单 JSON 打包为标准 `.dsq` 序列文件。"""
    sound_file: str = spec.get("sound_file", "")
    refs: list[dict[str, Any]] = spec["refs"]
    segments: list[dict[str, Any]] = spec["segments"]

    if not refs or not segments:
        raise ValueError("refs 与 segments 均不能为空")

    # 将段落表展开为逐节拍槽位 arr1（引用下标）与 arr2（动作内节拍步进）
    arr1: list[int] = []
    arr2: list[int] = []
    for seg in segments:
        ref_idx = int(seg["ref_idx"])
        slot_len = int(seg["slot_len"])
        if ref_idx < 0 or ref_idx >= len(refs):
            raise ValueError(f"段落 ref_idx={ref_idx} 越界 (refs 总数={len(refs)})")
        if slot_len <= 0:
            raise ValueError("段落 slot_len 必须大于 0")
        for beat in range(slot_len):
            arr1.append(ref_idx)
            arr2.append(beat)

    total_slots = int(spec.get("total_slots", len(arr1)))
    if len(arr1) != total_slots:
        total_slots = len(arr1)

    plain = bytearray()
    # SQ 头：magic("SQ") + version(1) + total_slots(u16)
    plain += b"SQ"
    plain += struct.pack("<BH", 1, total_slots)

    # SF 块：关联音频文件名
    if sound_file:
        sf_bytes = sound_file.encode("utf-8")
        if len(sf_bytes) > 255:
            raise ValueError("sound_file 字节长度不能超过 255")
        plain += b"SF"
        plain += struct.pack("<B", len(sf_bytes))
        plain += sf_bytes

    # MS 块：主舞者动作轨
    plain += b"MS"
    plain += struct.pack("<BHB", 1, total_slots, 0)
    for v in arr1:
        plain += struct.pack("<H", v)
    for v in arr2:
        plain += struct.pack("<H", v)
    plain += struct.pack("<H", len(refs))
    for r in refs:
        pid_raw = r["pool_id"]
        pid = int(pid_raw, 0) if isinstance(pid_raw, str) else int(pid_raw)
        eidx = int(r["entry_idx"]) & 0xFFFF
        plain += struct.pack("<IH", pid & 0xFFFFFFFF, eidx)

    # 序列结束标记 SE
    plain += b"SE"

    packed = obfuscate_zlib(bytes(plain))
    out_path.parent.mkdir(parents=True, exist_ok=True)
    out_path.write_bytes(packed)
    print(
        f"[OK] 已生成整曲序列: {out_path} (slots={total_slots}, 段落={len(segments)}, 配乐='{sound_file}', 体积={len(packed)} B)"
    )


def euler_xyz_to_quat(rx: float, ry: float, rz: float) -> list[float]:
    """将弧度制 XYZ 欧拉角转换为单位四元数 [x, y, z, w]。"""
    cx, sx = math.cos(rx * 0.5), math.sin(rx * 0.5)
    cy, sy = math.cos(ry * 0.5), math.sin(ry * 0.5)
    cz, sz = math.cos(rz * 0.5), math.sin(rz * 0.5)
    return [
        sx * cy * cz + cx * sy * sz,
        cx * sy * cz - sx * cy * sz,
        cx * cy * sz + sx * sy * cz,
        cx * cy * cz - sx * sy * sz,
    ]


def generate_demo(out_dir: Path, sound_name: str) -> None:
    """生成一段自然律动+挥手的 30 FPS 4 秒循环示例动作（.dmp + .dsq），方便快速测试导入流程。"""
    fps = 30
    frames = fps * 4  # 120 帧 = 4 秒（120 BPM 下刚好 8 拍）
    roots: list[list[float]] = []
    quats: list[list[list[float]]] = []

    for f in range(frames):
        t = (f / frames) * 2.0 * math.pi  # 完整周期，保证首尾无缝循环
        bounce = math.sin(t * 4.0) * 45.0
        sway_x = math.sin(t * 2.0) * 70.0
        # 站立基准骨盆高度约 2450（与引擎重定向比例一致）
        roots.append([sway_x, 2450.0 + bounce, 0.0])

        frame_q = [[0.0, 0.0, 0.0, 1.0] for _ in range(BONE_COUNT)]
        # Bone 0 骨盆微微左右摆动
        frame_q[0] = euler_xyz_to_quat(0.0, math.sin(t * 2.0) * 0.14, math.sin(t * 2.0) * 0.06)
        # Bone 1/2 脊柱与胸腔随节拍轻晃
        frame_q[1] = euler_xyz_to_quat(0.05 * math.sin(t * 4.0), 0.0, -math.sin(t * 2.0) * 0.08)
        frame_q[2] = euler_xyz_to_quat(0.04 * math.cos(t * 4.0), math.sin(t * 2.0) * 0.10, 0.0)
        # Bone 4 头部轻点节拍
        frame_q[4] = euler_xyz_to_quat(0.08 * math.sin(t * 4.0), math.sin(t) * 0.12, 0.0)
        # 左臂（Bone 6/7）自然下垂轻摆
        frame_q[6] = euler_xyz_to_quat(0.15 * math.sin(t * 2.0), 0.0, -1.15 + 0.12 * math.sin(t * 4.0))
        frame_q[7] = euler_xyz_to_quat(0.0, -0.35 - 0.15 * math.sin(t * 2.0), 0.0)
        # 右臂（Bone 10/11）高举并左右挥手打招呼
        frame_q[10] = euler_xyz_to_quat(0.10, 0.0, -0.55 + 0.18 * math.sin(t * 4.0))
        frame_q[11] = euler_xyz_to_quat(0.0, 0.25, -0.75 + 0.35 * math.sin(t * 4.0))
        # 双膝微屈弹性律动（Bone 13/14 左腿，Bone 16/17 右腿）
        knee = max(0.0, -math.sin(t * 4.0)) * 0.22
        frame_q[13] = euler_xyz_to_quat(-knee * 0.5, 0.0, 0.04)
        frame_q[14] = euler_xyz_to_quat(knee, 0.0, 0.0)
        frame_q[16] = euler_xyz_to_quat(-knee * 0.5, 0.0, -0.04)
        frame_q[17] = euler_xyz_to_quat(knee, 0.0, 0.0)

        quats.append(frame_q)

    pool_id = 0x5844_0001  # 自定义示例 PoolID（"XD" + 0001）
    dmp_spec = {
        "pool_id": f"0x{pool_id:08X}",
        "clips": [
            {
                "entry_idx": 0,
                "beat_span": 8,
                "root_translations": roots,
                "bone_quats": quats,
            }
        ],
    }
    dsq_spec = {
        "sound_file": sound_name,
        "refs": [{"pool_id": f"0x{pool_id:08X}", "entry_idx": 0}],
        "segments": [{"ref_idx": 0, "slot_len": 8} for _ in range(4)],
    }

    pack_dmp(dmp_spec, out_dir / "Motions" / "demo_wave.dmp")
    pack_dsq(dsq_spec, out_dir / "Sequences" / "demo_wave.dsq")
    print("提示：可将生成的 Motions/demo_wave.dmp 与 Sequences/demo_wave.dsq 复制到你的资产目录中测试！")


def inspect_file(path: Path) -> None:
    """校验并打印 `.dmp` 或 `.dsq` 文件内部结构摘要。"""
    raw = path.read_bytes()
    ext = path.suffix.lower()
    if ext == ".dmp":
        if raw[:2] != b"MP":
            raise ValueError("无效的 .dmp 魔数（应为 MP）")
        ver, pool_id, count = struct.unpack_from("<BIH", raw, 2)
        print(f"文件: {path.name} | 类型: .dmp | ver={ver} | pool_id=0x{pool_id:08X} | 动作段数={count}")
        pos = 9 + count * 4
        for i in range(count):
            eidx = struct.unpack_from("<H", raw, pos)[0]
            tag = raw[pos + 2 : pos + 4]
            clen = struct.unpack_from("<I", raw, pos + 4)[0]
            comp = raw[pos + 8 : pos + 8 + clen]
            pos += 8 + clen
            if raw[pos : pos + 2] == b"AI":
                pos += 4
            end_tag = raw[pos : pos + 2]
            pos += 2
            dec = deobfuscate_inflate(comp)
            beat_span, fc = struct.unpack_from("<BH", dec, 0)
            print(
                f"  - Clip[{i}]: entry_idx={eidx}, tag={tag.decode()}, beat_span={beat_span}, frames={fc}, end={end_tag.decode()}"
            )
    elif ext == ".dsq":
        dec = deobfuscate_inflate(raw)
        if dec[:2] != b"SQ":
            raise ValueError("无效的 .dsq 魔数（应为 SQ）")
        ver = dec[2]
        print(f"文件: {path.name} | 类型: .dsq | ver={ver} | 解压大小={len(dec)} B")
        if ver == 1:
            total_slots = struct.unpack_from("<H", dec, 3)[0]
            print(f"  - total_slots={total_slots}")
    else:
        raise ValueError(f"仅支持校验 .dmp 或 .dsq 文件，收到: {ext}")


def main() -> None:
    parser = argparse.ArgumentParser(
        description="Xiaoru Desktop Dynamic Tools 动画资产 (.dmp / .dsq) 打包与校验工具"
    )
    sub = parser.add_subparsers(dest="cmd", required=True)

    p_dmp = sub.add_parser("pack-dmp", help="从关键帧 JSON 打包生成 .dmp 动作库")
    p_dmp.add_argument("input_json", type=Path, help="输入 JSON 文件路径")
    p_dmp.add_argument("output_dmp", type=Path, help="输出 .dmp 文件路径")

    p_dsq = sub.add_parser("pack-dsq", help="从编舞清单 JSON 打包生成 .dsq 整曲序列")
    p_dsq.add_argument("input_json", type=Path, help="输入编舞清单 JSON 路径")
    p_dsq.add_argument("output_dsq", type=Path, help="输出 .dsq 文件路径")

    p_demo = sub.add_parser("demo", help="生成示例挥手律动 .dmp 与 .dsq 测试资产")
    p_demo.add_argument("--out-dir", type=Path, default=Path("demo_assets"), help="输出目录")
    p_demo.add_argument("--sound", type=str, default="", help="可选关联音频文件名（如 my_song.mp3）")

    p_ins = sub.add_parser("inspect", help="校验并打印 .dmp / .dsq 内部结构")
    p_ins.add_argument("target", type=Path, help="目标 .dmp 或 .dsq 文件路径")

    args = parser.parse_args()
    if args.cmd == "pack-dmp":
        spec = json.loads(args.input_json.read_text(encoding="utf-8"))
        pack_dmp(spec, args.output_dmp)
    elif args.cmd == "pack-dsq":
        spec = json.loads(args.input_json.read_text(encoding="utf-8"))
        pack_dsq(spec, args.output_dsq)
    elif args.cmd == "demo":
        generate_demo(args.out_dir, args.sound)
    elif args.cmd == "inspect":
        inspect_file(args.target)


if __name__ == "__main__":
    main()
