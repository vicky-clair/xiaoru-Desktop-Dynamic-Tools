const std = @import("std");
const dcz = @import("dcz.zig");
const motion = @import("motion.zig");

pub const Vec4 = @Vector(4, f32);
pub const BONE_COUNT = dcz.BONE_COUNT;

/// GPU vertex format written directly by Zig SIMD skinning for wgpu upload (32 bytes, 16-byte aligned).
pub const GpuVertex = extern struct {
    pos: [3]f32,
    normal: [3]f32,
    uv: [2]f32,
};

inline fn qIdentity() Vec4 {
    return .{ 0.0, 0.0, 0.0, 1.0 };
}

/// Hamilton product q1 * q2 in (x, y, z, w) layout (matches FUN_00419240).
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

/// Rotate 3D vector v by unit quaternion q: q * (v, 0) * q^-1 (matches FUN_004196d0).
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

/// Shortest-arc SLERP(a, b, t) for unit quaternions.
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

/// Evaluate character pose at continuous frame time `frame_f` (with SLERP frame interpolation)
/// or bind pose when `clip_opt == null`, writing scaled meters (`0.001`) centered at Y>=0 into `out_verts`.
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
            var wrapped = @mod(frame_f, fc_f);
            if (wrapped < 0.0) wrapped += fc_f;
            const f0: usize = @intFromFloat(@floor(wrapped));
            const f1: usize = (f0 + 1) % clip.frame_count;
            const alpha = wrapped - @floor(wrapped);

            const r0 = clip.root_translations[f0];
            const r1 = clip.root_translations[f1];
            const raw_rx = r0[0] + (r1[0] - r0[0]) * alpha;
            const raw_ry = r0[1] + (r1[1] - r0[1]) * alpha;
            const raw_rz = r0[2] + (r1[2] - r0[2]) * alpha;

            // Proportionally retarget stage-space root translation into character-local scale:
            // Legacy .dmp standing pelvis height is ~2450 units while character leg length is |min_bind_y| (~850 units).
            const leg_len = @max(@abs(mesh.min_bind_y), 400.0);
            const root_scale: f32 = if (clip.ref_root[1] > 100.0)
                leg_len / clip.ref_root[1]
            else
                1.0;

            // Keep horizontal sway subtle & bounded so stage-walking moves never leave the desktop overlay window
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

    // Forward Kinematics for 19 bones (matches FUN_00423b80 -> FUN_00424150..004249c0)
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

    // Scale to meters (~1.6m tall) and ground feet at Y=0
    const scale: f32 = 1.0 / mesh.bind_height;
    const y_shift: f32 = -mesh.min_bind_y;

    // Per-vertex SLERP skinning (exact match to FUN_004238c0)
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
                (bp[1] + rp[1] + y_shift) * scale - 0.5, // Center vertically around [-0.5, +0.5]
                (bp[2] + rp[2]) * scale,
            },
            .normal = rn,
            .uv = mesh.uvs[i],
        };
    }
}
