//! 基于 `@Vector(4, f32)` SIMD 的 19 骨骼正向运动学（FK）与逐顶点 SLERP 蒙皮求值内核。
//! 输出紧凑的 32 字节 GPU 顶点结构，可直接零拷贝上传至 `wgpu` 顶点缓冲区。

const std = @import("std");
const dcz = @import("dcz.zig");
const motion = @import("motion.zig");

/// 4 分量单精度浮点 SIMD 向量，用于四元数 `(x, y, z, w)` 并行运算。
pub const Vec4 = @Vector(4, f32);
pub const BONE_COUNT = dcz.BONE_COUNT;

/// 写入 GPU 顶点缓冲区的蒙皮顶点格式（32 字节，C 布局对齐，与 WGSL `VertexIn` 一一对应）。
pub const GpuVertex = extern struct {
    pos: [3]f32,
    normal: [3]f32,
    uv: [2]f32,
};

/// 单位四元数 `(0, 0, 0, 1)`，表示无旋转。
inline fn qIdentity() Vec4 {
    return .{ 0.0, 0.0, 0.0, 1.0 };
}

/// 四元数哈密顿乘积 `a * b`（存储顺序为 `x, y, z, w`）。
pub inline fn qMul(a: Vec4, b: Vec4) Vec4 {
    const ax = a[0];
    const ay = a[1];
    const az = a[2];
    const aw = a[3];
    const bx = b[0];
    const by = b[1];
    const bz = b[2];
    const bw = b[3];
    return .{
        aw * bx + ax * bw + ay * bz - az * by,
        aw * by - ax * bz + ay * bw + az * bx,
        aw * bz + ax * by - ay * bx + az * bw,
        aw * bw - ax * bx - ay * by - az * bz,
    };
}

/// 使用单位四元数 `q` 旋转三维向量 `v`（等价于 `q * (v, 0) * q^-1`）。
pub inline fn qRotateVec(q: Vec4, v: [3]f32) [3]f32 {
    const qx = q[0];
    const qy = q[1];
    const qz = q[2];
    const qw = q[3];
    const vx = v[0];
    const vy = v[1];
    const vz = v[2];

    // t = 2 * cross(q.xyz, v)
    const tx = 2.0 * (qy * vz - qz * vy);
    const ty = 2.0 * (qz * vx - qx * vz);
    const tz = 2.0 * (qx * vy - qy * vx);

    // v' = v + qw * t + cross(q.xyz, t)
    return .{
        vx + qw * tx + (qy * tz - qz * ty),
        vy + qw * ty + (qz * tx - qx * tz),
        vz + qw * tz + (qx * ty - qy * tx),
    };
}

/// 单位四元数最短弧球面线性插值 `SLERP(a, b, t)`。
/// 当夹角极小（`dot > 0.9995`）时自动退化为 NLERP 以避免除零并提升数值稳定性。
pub fn qSlerp(a: Vec4, b_in: Vec4, t: f32) Vec4 {
    var b = b_in;
    var dot = a[0] * b[0] + a[1] * b[1] + a[2] * b[2] + a[3] * b[3];
    if (dot < 0.0) {
        dot = -dot;
        b = -b;
    }
    var out: Vec4 = undefined;
    if (dot > 0.9995) {
        const s0: Vec4 = @splat(1.0 - t);
        const s1: Vec4 = @splat(t);
        out = a * s0 + b * s1;
    } else {
        const theta = std.math.acos(std.math.clamp(dot, -1.0, 1.0));
        const sin_theta = @sin(theta);
        const s0: Vec4 = @splat(@sin((1.0 - t) * theta) / sin_theta);
        const s1: Vec4 = @splat(@sin(t * theta) / sin_theta);
        out = a * s0 + b * s1;
    }
    const len_sq = out[0] * out[0] + out[1] * out[1] + out[2] * out[2] + out[3] * out[3];
    if (len_sq > 1e-10) {
        const inv: Vec4 = @splat(1.0 / @sqrt(len_sq));
        return out * inv;
    }
    return qIdentity();
}

/// 在连续浮点帧时刻 `frame_f` 求值角色蒙皮顶点并写入 `out_verts`。
/// - 若 `clip_opt == null`，按默认绑定姿态（Bind Pose）输出；
/// - 否则在相邻整数帧间进行根位移线性插值与 19 根骨骼四元数 SLERP 插值，
///   最终将角色归一化至身高 1.0 单位并垂直居中于 `[-0.5, +0.5]`。
pub fn evaluatePose(
    mesh: *const dcz.CharacterMesh,
    clip_opt: ?*const motion.MotionClip,
    frame_f: f32,
    out_verts: []GpuVertex,
) void {
    var local_q: [BONE_COUNT]Vec4 = undefined;
    var root_t: [3]f32 = .{ 0.0, 0.0, 0.0 };

    if (clip_opt) |clip| {
        if (clip.frame_count == 0) {
            for (&local_q) |*q| q.* = qIdentity();
        } else {
            const fc_f: f32 = @floatFromInt(clip.frame_count);
            const safe_f: f32 = if (std.math.isFinite(frame_f)) frame_f else 0.0;
            var wrapped = @mod(safe_f, fc_f);
            if (wrapped < 0.0 or wrapped >= fc_f) wrapped = 0.0;
            const f0: usize = @min(@as(usize, @intFromFloat(@floor(wrapped))), clip.frame_count - 1);
            const f1: usize = (f0 + 1) % clip.frame_count;
            const alpha = std.math.clamp(wrapped - @floor(wrapped), 0.0, 1.0);

            const r0 = clip.root_translations[f0];
            const r1 = clip.root_translations[f1];
            const raw_rx = r0[0] + (r1[0] - r0[0]) * alpha;
            const raw_ry = r0[1] + (r1[1] - r0[1]) * alpha;
            const raw_rz = r0[2] + (r1[2] - r0[2]) * alpha;

            // 将舞台空间根节点位移按角色腿长比例重定向至桌面局部尺度：
            // 原始动作库站立骨盆高度约 2450 单位，而角色模型腿长 |min_bind_y| 约 850 单位
            const leg_len = @max(@abs(mesh.min_bind_y), 400.0);
            const root_scale: f32 = if (clip.ref_root[1] > 100.0)
                leg_len / clip.ref_root[1]
            else
                1.0;

            // 限制水平摇摆幅度在身高 16% 内，避免大步走位动作移出透明桌面视口
            const max_horiz = mesh.bind_height * 0.16;
            const dx = std.math.clamp((raw_rx - clip.ref_root[0]) * root_scale * 0.45, -max_horiz, max_horiz);
            const dz = std.math.clamp((raw_rz - clip.ref_root[2]) * root_scale * 0.35, -max_horiz, max_horiz);
            const dy = std.math.clamp((raw_ry - clip.ref_root[1]) * root_scale, -leg_len * 0.85, leg_len * 0.45);
            root_t = .{ dx, dy, dz };

            for (0..BONE_COUNT) |b| {
                const q0_arr = clip.bone_quats[f0 * BONE_COUNT + b];
                const q1_arr = clip.bone_quats[f1 * BONE_COUNT + b];
                const q0: Vec4 = .{ q0_arr[0], q0_arr[1], q0_arr[2], q0_arr[3] };
                const q1: Vec4 = .{ q1_arr[0], q1_arr[1], q1_arr[2], q1_arr[3] };
                local_q[b] = if (alpha <= 1e-4) q0 else qSlerp(q0, q1, alpha);
            }
        }
    } else {
        for (&local_q) |*q| q.* = qIdentity();
    }

    // 19 根骨骼前向运动学（Forward Kinematics），按拓扑顺序 0..18 递推世界旋转与位移
    var world_q: [BONE_COUNT]Vec4 = undefined;
    var parent_q: [BONE_COUNT]Vec4 = undefined;
    var world_p: [BONE_COUNT][3]f32 = undefined;

    for (0..BONE_COUNT) |b| {
        const p = mesh.bones[b].parent;
        if (p < 0) {
            parent_q[b] = qIdentity();
            world_q[b] = local_q[b];
            world_p[b] = .{
                root_t[0] + mesh.bones[b].offset[0],
                root_t[1] + mesh.bones[b].offset[1],
                root_t[2] + mesh.bones[b].offset[2],
            };
        } else {
            const pi: usize = @intCast(p);
            parent_q[b] = world_q[pi];
            world_q[b] = qMul(world_q[pi], local_q[b]);
            const rot_off = qRotateVec(world_q[pi], mesh.bones[b].offset);
            world_p[b] = .{
                world_p[pi][0] + rot_off[0],
                world_p[pi][1] + rot_off[1],
                world_p[pi][2] + rot_off[2],
            };
        }
    }

    // 归一化缩放系数与接地偏移量
    const scale: f32 = 1.0 / mesh.bind_height;
    const y_shift: f32 = -mesh.min_bind_y;

    // 逐顶点关节权重 SLERP 蒙皮（w≈1 直接复用骨骼世界四元数，关节过渡顶点按权重插值）
    const n = @min(mesh.vertex_count, out_verts.len);
    for (0..n) |i| {
        const b = mesh.vertex_bone[i];
        const w = mesh.slerp_weights[i];
        const qv = if (w >= 0.999)
            world_q[b]
        else
            qMul(parent_q[b], qSlerp(qIdentity(), local_q[b], w));

        const rp = qRotateVec(qv, mesh.local_positions[i]);
        const rn = qRotateVec(qv, mesh.bind_normals[i]);
        const bp = world_p[b];

        out_verts[i] = .{
            .pos = .{
                (bp[0] + rp[0]) * scale,
                (bp[1] + rp[1] + y_shift) * scale - 0.5, // 垂直居中至 [-0.5, +0.5]
                (bp[2] + rp[2]) * scale,
            },
            .normal = rn,
            .uv = mesh.uvs[i],
        };
    }
}
