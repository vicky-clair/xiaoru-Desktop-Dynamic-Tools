const std = @import("std");
pub const container = @import("container.zig");
pub const dcz = @import("dcz.zig");
pub const motion = @import("motion.zig");
pub const skinning = @import("skinning.zig");

const gpa_allocator = std.heap.c_allocator;

pub const CMaterialInfo = extern struct {
    flags: [2]u8,
    _pad: [2]u8,
    tex_name_ptr: [*]const u8,
    tex_name_len: u32,
    indices_ptr: [*]const u16,
    index_count: u32,
};

pub export fn doll_load_dcz(data_ptr: [*]const u8, data_len: usize) callconv(.c) ?*dcz.CharacterMesh {
    const mesh = gpa_allocator.create(dcz.CharacterMesh) catch return null;
    mesh.* = dcz.parseDcz(gpa_allocator, data_ptr[0..data_len]) catch {
        gpa_allocator.destroy(mesh);
        return null;
    };
    return mesh;
}

pub export fn doll_free_dcz(mesh: ?*dcz.CharacterMesh) callconv(.c) void {
    if (mesh) |m| {
        m.deinit();
        gpa_allocator.destroy(m);
    }
}

pub export fn doll_dcz_vertex_count(mesh: *const dcz.CharacterMesh) callconv(.c) u32 {
    return @intCast(mesh.vertex_count);
}

pub export fn doll_dcz_material_count(mesh: *const dcz.CharacterMesh) callconv(.c) u32 {
    return @intCast(mesh.materials.len);
}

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

pub export fn doll_load_dmp(data_ptr: [*]const u8, data_len: usize) callconv(.c) ?*motion.MotionPool {
    const pool = gpa_allocator.create(motion.MotionPool) catch return null;
    pool.* = motion.parseDmp(gpa_allocator, data_ptr[0..data_len]) catch {
        gpa_allocator.destroy(pool);
        return null;
    };
    return pool;
}

pub export fn doll_free_dmp(pool: ?*motion.MotionPool) callconv(.c) void {
    if (pool) |p| {
        p.deinit();
        gpa_allocator.destroy(p);
    }
}

pub export fn doll_dmp_pool_id(pool: *const motion.MotionPool) callconv(.c) u32 {
    return pool.pool_id;
}

pub export fn doll_dmp_clip_count(pool: *const motion.MotionPool) callconv(.c) u32 {
    return @intCast(pool.clips.len);
}

pub export fn doll_dmp_clip_frames(pool: *const motion.MotionPool, clip_idx: u32) callconv(.c) u32 {
    if (clip_idx >= pool.clips.len) return 0;
    return pool.clips[clip_idx].frame_count;
}

pub export fn doll_dmp_clip_entry_idx(pool: *const motion.MotionPool, clip_idx: u32) callconv(.c) u16 {
    if (clip_idx >= pool.clips.len) return 0;
    return pool.clips[clip_idx].entry_idx;
}

pub export fn doll_dmp_clip_beat_span(pool: *const motion.MotionPool, clip_idx: u32) callconv(.c) u8 {
    if (clip_idx >= pool.clips.len) return 0;
    return pool.clips[clip_idx].beat_span;
}

pub export fn doll_load_dsq(data_ptr: [*]const u8, data_len: usize) callconv(.c) ?*motion.DanceSequence {
    const seq = gpa_allocator.create(motion.DanceSequence) catch return null;
    seq.* = motion.parseDsq(gpa_allocator, data_ptr[0..data_len]) catch {
        gpa_allocator.destroy(seq);
        return null;
    };
    return seq;
}

pub export fn doll_free_dsq(seq: ?*motion.DanceSequence) callconv(.c) void {
    if (seq) |s| {
        s.deinit();
        gpa_allocator.destroy(s);
    }
}

pub export fn doll_dsq_ref_count(seq: *const motion.DanceSequence) callconv(.c) u32 {
    return @intCast(seq.motion_refs.len);
}

pub export fn doll_dsq_get_ref(seq: *const motion.DanceSequence, idx: u32, out: *motion.PoolRef) callconv(.c) bool {
    if (idx >= seq.motion_refs.len) return false;
    out.* = seq.motion_refs[idx];
    return true;
}

pub export fn doll_dsq_total_slots(seq: *const motion.DanceSequence) callconv(.c) u16 {
    return seq.total_slots;
}

pub export fn doll_dsq_sound_name(seq: *const motion.DanceSequence, out_len: *u32) callconv(.c) [*]const u8 {
    out_len.* = @intCast(seq.sound_file.len);
    return seq.sound_file.ptr;
}

pub export fn doll_dsq_segment_count(seq: *const motion.DanceSequence) callconv(.c) u32 {
    return @intCast(seq.segments.len);
}

pub export fn doll_dsq_get_segment(seq: *const motion.DanceSequence, idx: u32, out: *motion.SeqSegment) callconv(.c) bool {
    if (idx >= seq.segments.len) return false;
    out.* = seq.segments[idx];
    return true;
}

pub export fn doll_decode_emp_inplace(data_ptr: [*]u8, data_len: usize) callconv(.c) void {
    container.decodeEmpInPlace(data_ptr[0..data_len]);
}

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

// ---------------- Unit & Real-Asset Integration Tests ----------------
test "load real BoA_Black.dcz and evaluate pose with 073.dmp" {
    const alloc = std.testing.allocator;
    const dcz_bytes = try std.fs.cwd().readFileAlloc(alloc, "../../importable_assets/Characters/BoA_Black/BoA_Black.dcz", 10 * 1024 * 1024);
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
        // Must remain framed within camera vertical bounds [-0.95, +0.85]
        try std.testing.expect(min_y > -0.95 and max_y < 0.85);
    }
}

test "load real aiya.dsq sequence" {
    const alloc = std.testing.allocator;
    const dsq_bytes = try std.fs.cwd().readFileAlloc(alloc, "../../importable_assets/Sequences/aiya.dsq", 1024 * 1024);
    defer alloc.free(dsq_bytes);

    var seq = try motion.parseDsq(alloc, dsq_bytes);
    defer seq.deinit();

    try std.testing.expectEqual(@as(u8, 1), seq.version);
    try std.testing.expectEqualStrings("Aiya.mp3", seq.sound_file);
    try std.testing.expect(seq.motion_refs.len > 0);
}
