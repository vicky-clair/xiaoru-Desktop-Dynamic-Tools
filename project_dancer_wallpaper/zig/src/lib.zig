//! Xiaoru Desktop Dynamic Tools — `doll_core` C ABI 导出入口。
//! 向 Rust 主程序提供角色网格（`.dcz/.dco`）、动作库（`.dmp`）、整曲编舞（`.dsq`）、
//! `.emp` 音频解密及每帧 SIMD 骨骼蒙皮求值接口。

const std = @import("std");
pub const container = @import("container.zig");
pub const dcz = @import("dcz.zig");
pub const motion = @import("motion.zig");
pub const skinning = @import("skinning.zig");

/// 使用 C 标准堆分配器，确保跨 Rust/Zig 边界创建与释放的句柄内存布局安全稳定。
const gpa_allocator = std.heap.c_allocator;

/// C ABI 材质描述结构（只读视图，生命周期依附于所属 `CharacterMesh`）。
pub const CMaterialInfo = extern struct {
    flags: [2]u8,
    _pad: [2]u8,
    tex_name_ptr: [*]const u8,
    tex_name_len: u32,
    indices_ptr: [*]const u16,
    index_count: u32,
};

// ---------------- 角色模型 (.dcz / .dco) ----------------

/// 从内存字节切片解析角色网格，失败返回 `null`。
pub export fn doll_load_dcz(data_ptr: [*]const u8, data_len: usize) callconv(.c) ?*dcz.CharacterMesh {
    const mesh = gpa_allocator.create(dcz.CharacterMesh) catch return null;
    mesh.* = dcz.parseDcz(gpa_allocator, data_ptr[0..data_len]) catch {
        gpa_allocator.destroy(mesh);
        return null;
    };
    return mesh;
}

/// 释放由 `doll_load_dcz` 分配的角色网格句柄。
pub export fn doll_free_dcz(mesh: ?*dcz.CharacterMesh) callconv(.c) void {
    if (mesh) |m| {
        m.deinit();
        gpa_allocator.destroy(m);
    }
}

/// 获取角色顶点总数。
pub export fn doll_dcz_vertex_count(mesh: *const dcz.CharacterMesh) callconv(.c) u32 {
    return @intCast(mesh.vertex_count);
}

/// 获取角色子网格材质总数。
pub export fn doll_dcz_material_count(mesh: *const dcz.CharacterMesh) callconv(.c) u32 {
    return @intCast(mesh.materials.len);
}

/// 读取第 `idx` 个子网格材质信息，越界返回 `false`。
pub export fn doll_dcz_get_material(mesh: *const dcz.CharacterMesh, idx: u32, out: *CMaterialInfo) callconv(.c) bool {
    if (idx >= mesh.materials.len) return false;
    const m = mesh.materials[idx];
    out.* = .{
        .flags = m.flags,
        ._pad = .{ 0, 0 },
        .tex_name_ptr = m.tex_name.ptr,
        .tex_name_len = @intCast(m.tex_name.len),
        .indices_ptr = m.indices.ptr,
        .index_count = @intCast(m.indices.len),
    };
    return true;
}

// ---------------- 动作库 (.dmp) ----------------

/// 从内存字节切片解析 `.dmp` 动作库，失败返回 `null`。
pub export fn doll_load_dmp(data_ptr: [*]const u8, data_len: usize) callconv(.c) ?*motion.MotionPool {
    const pool = gpa_allocator.create(motion.MotionPool) catch return null;
    pool.* = motion.parseDmp(gpa_allocator, data_ptr[0..data_len]) catch {
        gpa_allocator.destroy(pool);
        return null;
    };
    return pool;
}

/// 释放动作库句柄。
pub export fn doll_free_dmp(pool: ?*motion.MotionPool) callconv(.c) void {
    if (pool) |p| {
        p.deinit();
        gpa_allocator.destroy(p);
    }
}

/// 获取动作库全局 `pool_id`。
pub export fn doll_dmp_pool_id(pool: *const motion.MotionPool) callconv(.c) u32 {
    return pool.pool_id;
}

/// 获取动作库内包含的动作片段数量。
pub export fn doll_dmp_clip_count(pool: *const motion.MotionPool) callconv(.c) u32 {
    return @intCast(pool.clips.len);
}

/// 获取指定动作片段的帧数。
pub export fn doll_dmp_clip_frames(pool: *const motion.MotionPool, clip_idx: u32) callconv(.c) u32 {
    if (clip_idx >= pool.clips.len) return 0;
    return pool.clips[clip_idx].frame_count;
}

/// 获取指定动作片段的逻辑条目编号 `entry_idx`。
pub export fn doll_dmp_clip_entry_idx(pool: *const motion.MotionPool, clip_idx: u32) callconv(.c) u16 {
    if (clip_idx >= pool.clips.len) return 0;
    return pool.clips[clip_idx].entry_idx;
}

// ---------------- 整曲编舞序列 (.dsq) ----------------

/// 从内存字节切片解析 `.dsq` 整曲序列，失败返回 `null`。
pub export fn doll_load_dsq(data_ptr: [*]const u8, data_len: usize) callconv(.c) ?*motion.DanceSequence {
    const seq = gpa_allocator.create(motion.DanceSequence) catch return null;
    seq.* = motion.parseDsq(gpa_allocator, data_ptr[0..data_len]) catch {
        gpa_allocator.destroy(seq);
        return null;
    };
    return seq;
}

/// 释放 `.dsq` 序列句柄。
pub export fn doll_free_dsq(seq: ?*motion.DanceSequence) callconv(.c) void {
    if (seq) |s| {
        s.deinit();
        gpa_allocator.destroy(s);
    }
}

/// 获取序列引用的动作条目总数。
pub export fn doll_dsq_ref_count(seq: *const motion.DanceSequence) callconv(.c) u32 {
    return @intCast(seq.motion_refs.len);
}

/// 读取第 `idx` 条动作引用 `(pool_id, entry_idx)`。
pub export fn doll_dsq_get_ref(seq: *const motion.DanceSequence, idx: u32, out: *motion.PoolRef) callconv(.c) bool {
    if (idx >= seq.motion_refs.len) return false;
    out.* = seq.motion_refs[idx];
    return true;
}

/// 获取整曲总节拍槽位数。
pub export fn doll_dsq_total_slots(seq: *const motion.DanceSequence) callconv(.c) u16 {
    return seq.total_slots;
}

/// 获取序列内记录的配乐文件名指针与字节长度。
pub export fn doll_dsq_sound_name(seq: *const motion.DanceSequence, out_len: *u32) callconv(.c) [*]const u8 {
    out_len.* = @intCast(seq.sound_file.len);
    return seq.sound_file.ptr;
}

/// 获取压缩后的连续编舞段落数。
pub export fn doll_dsq_segment_count(seq: *const motion.DanceSequence) callconv(.c) u32 {
    return @intCast(seq.segments.len);
}

/// 读取第 `idx` 个连续编舞段落描述。
pub export fn doll_dsq_get_segment(seq: *const motion.DanceSequence, idx: u32, out: *motion.SeqSegment) callconv(.c) bool {
    if (idx >= seq.segments.len) return false;
    out.* = seq.segments[idx];
    return true;
}

// ---------------- 音频解码与蒙皮求值 ----------------

/// 对 `.emp` 音频字节缓冲区执行原地流解码。
pub export fn doll_decode_emp_inplace(data_ptr: [*]u8, data_len: usize) callconv(.c) void {
    container.decodeEmpInPlace(data_ptr[0..data_len]);
}

/// 在指定帧时间 `frame_f` 执行 SIMD 骨骼蒙皮并将结果写入 `out_verts`。
pub export fn doll_evaluate_pose(
    mesh: *const dcz.CharacterMesh,
    pool_opt: ?*const motion.MotionPool,
    clip_idx: u32,
    frame_f: f32,
    out_verts: [*]skinning.GpuVertex,
    out_len: u32,
) callconv(.c) void {
    var clip_ptr: ?*const motion.MotionClip = null;
    if (pool_opt) |pool| {
        if (clip_idx < pool.clips.len) {
            clip_ptr = &pool.clips[clip_idx];
        }
    }
    skinning.evaluatePose(mesh, clip_ptr, frame_f, out_verts[0..out_len]);
}

// ---------------- 单元测试与可选本地资产集成测试 ----------------

test "四元数旋转与 SLERP 数学正确性" {
    // 绕 Y 轴旋转 90 度：q = (0, sin(pi/4), 0, cos(pi/4))
    const half = std.math.pi / 4.0;
    const qy: skinning.Vec4 = .{ 0.0, @sin(half), 0.0, @cos(half) };
    const rotated = skinning.qRotateVec(qy, .{ 1.0, 0.0, 0.0 });
    try std.testing.expectApproxEqAbs(@as(f32, 0.0), rotated[0], 1e-5);
    try std.testing.expectApproxEqAbs(@as(f32, 0.0), rotated[1], 1e-5);
    try std.testing.expectApproxEqAbs(@as(f32, -1.0), rotated[2], 1e-5);

    // 单位四元数与自身 SLERP 应保持单位长度
    const mid = skinning.qSlerp(.{ 0.0, 0.0, 0.0, 1.0 }, qy, 0.5);
    const len = @sqrt(mid[0] * mid[0] + mid[1] * mid[1] + mid[2] * mid[2] + mid[3] * mid[3]);
    try std.testing.expectApproxEqAbs(@as(f32, 1.0), len, 1e-5);
}

test "本地资产集成：解析 .dcz 与 .dmp 并验证蒙皮视口约束" {
    const alloc = std.testing.allocator;
    const dcz_bytes = std.fs.cwd().readFileAlloc(
        alloc,
        "../../importable_assets/Characters/BoA_Black/BoA_Black.dcz",
        10 * 1024 * 1024,
    ) catch |err| switch (err) {
        error.FileNotFound => return, // 无本地可选资产包时优雅跳过
        else => return err,
    };
    defer alloc.free(dcz_bytes);

    var mesh = try dcz.parseDcz(alloc, dcz_bytes);
    defer mesh.deinit();

    try std.testing.expectEqual(@as(usize, 1149), mesh.vertex_count);
    try std.testing.expectEqual(@as(usize, 4), mesh.materials.len);

    const dmp_bytes = try std.fs.cwd().readFileAlloc(alloc, "../../importable_assets/Motions/073.dmp", 10 * 1024 * 1024);
    defer alloc.free(dmp_bytes);

    var pool = try motion.parseDmp(alloc, dmp_bytes);
    defer pool.deinit();

    try std.testing.expectEqual(@as(u32, 0x7764981C), pool.pool_id);
    try std.testing.expectEqual(@as(usize, 1), pool.clips.len);
    try std.testing.expectEqual(@as(u16, 993), pool.clips[0].frame_count);

    const out = try alloc.alloc(skinning.GpuVertex, mesh.vertex_count);
    defer alloc.free(out);
    for ([_]f32{ 0.0, 12.5, 496.0, 543.0 }) |tf| {
        skinning.evaluatePose(&mesh, &pool.clips[0], tf, out);
        var min_y: f32 = 1e9;
        var max_y: f32 = -1e9;
        for (out) |v| {
            try std.testing.expect(!std.math.isNan(v.pos[0]));
            try std.testing.expect(!std.math.isNan(v.pos[1]));
            try std.testing.expect(!std.math.isNan(v.pos[2]));
            if (v.pos[1] < min_y) min_y = v.pos[1];
            if (v.pos[1] > max_y) max_y = v.pos[1];
            const nlen = @sqrt(v.normal[0] * v.normal[0] + v.normal[1] * v.normal[1] + v.normal[2] * v.normal[2]);
            try std.testing.expect(nlen > 0.95 and nlen < 1.05);
        }
        // 验证人物始终处于桌面摄像机可见高度区间 [-0.95, +0.85] 内
        try std.testing.expect(min_y > -0.95 and max_y < 0.85);
    }
}

test "本地资产集成：解析 .dsq 整曲编舞序列" {
    const alloc = std.testing.allocator;
    const dsq_bytes = std.fs.cwd().readFileAlloc(
        alloc,
        "../../importable_assets/Sequences/aiya.dsq",
        1024 * 1024,
    ) catch |err| switch (err) {
        error.FileNotFound => return, // 无本地可选资产包时优雅跳过
        else => return err,
    };
    defer alloc.free(dsq_bytes);

    var seq = try motion.parseDsq(alloc, dsq_bytes);
    defer seq.deinit();

    try std.testing.expectEqual(@as(u8, 1), seq.version);
    try std.testing.expectEqualStrings("Aiya.mp3", seq.sound_file);
    try std.testing.expect(seq.motion_refs.len > 0);
    try std.testing.expect(seq.segments.len > 0);
}
