const std = @import("std");
const container = @import("container.zig");
const Cursor = container.Cursor;
const ReadError = container.ReadError;

pub const BONE_COUNT: usize = 19;

pub const Material = struct {
    flags: [2]u8,
    tex_name: []u8,
    mat_param: u32,
    indices: []u16,
};

pub const Bone = struct {
    offset: [3]f32, // Parent-relative bind offset (in original units, ~mm)
    parent: i16, // -1 for root (Bone 0)
    world_bind: [3]f32, // Accumulated bind-pose world position
};

pub const CharacterMesh = struct {
    allocator: std.mem.Allocator,
    version: u8,
    vertex_count: usize,
    /// Bone-local vertex positions [x, y, z] in original units (~mm)
    local_positions: [][3]f32,
    /// Smooth welded bind-pose normals (computed in bind pose, rotated into bone space)
    bind_normals: [][3]f32,
    /// Per-vertex owning bone index (0..18)
    vertex_bone: []u8,
    /// Per-vertex SLERP weight in [0.0, 1.0]
    slerp_weights: []f32,
    /// Per-vertex UV [u, v]
    uvs: [][2]f32,
    /// 19-bone skeleton
    bones: [BONE_COUNT]Bone,
    /// Submesh materials & triangle index lists
    materials: []Material,
    /// Lowest Y in bind pose (for grounding character feet at Y=0)
    min_bind_y: f32,
    /// Total height in bind pose (in original units)
    bind_height: f32,

    pub fn deinit(self: *CharacterMesh) void {
        self.allocator.free(self.local_positions);
        self.allocator.free(self.bind_normals);
        self.allocator.free(self.vertex_bone);
        self.allocator.free(self.slerp_weights);
        self.allocator.free(self.uvs);
        for (self.materials) |m| {
            self.allocator.free(m.tex_name);
            self.allocator.free(m.indices);
        }
        self.allocator.free(self.materials);
    }
};

fn decodeSlerpWeight(raw_b: i8) f32 {
    if (raw_b < 0) {
        return @as(f32, @floatFromInt(-@as(i32, raw_b))) * 0.0078125;
    } else {
        return @as(f32, @floatFromInt(@as(i32, raw_b))) * 0.007874016;
    }
}

pub fn parseDcz(allocator: std.mem.Allocator, raw_file: []const u8) !CharacterMesh {
    const stripped = container.stripTrailer(raw_file);
    const dec = try container.deobfuscateAndInflate(allocator, stripped);
    defer allocator.free(dec);

    var c = Cursor{ .data = dec };
    const ver = try c.readU8();
    if (ver < 0x80 or ver > 0x85) return ReadError.UnsupportedVersion;

    if (ver > 0x81) {
        try container.skipRestrictionMeta(&c);
        _ = try c.readStrU16();
        _ = try c.readStrU16();
        if (ver > 0x82) {
            _ = try c.readU32();
        }
    }
    if (ver == 0x84 or ver == 0x85) {
        const clen = try c.readU32();
        try c.skip(clen);
    }

    // Vertices (bone-local i16 triples)
    const vcoords = try c.readU32();
    const vcount: usize = vcoords / 3;

    const local_positions = try allocator.alloc([3]f32, vcount);
    errdefer allocator.free(local_positions);
    const bind_normals = try allocator.alloc([3]f32, vcount);
    errdefer allocator.free(bind_normals);
    const vertex_bone = try allocator.alloc(u8, vcount);
    errdefer allocator.free(vertex_bone);
    @memset(vertex_bone, 0);
    const slerp_weights = try allocator.alloc(f32, vcount);
    errdefer allocator.free(slerp_weights);
    @memset(slerp_weights, 1.0);
    const uvs = try allocator.alloc([2]f32, vcount);
    errdefer allocator.free(uvs);
    @memset(uvs, .{ 0.0, 0.0 });

    for (0..vcount) |i| {
        const x = try c.readI16();
        const y = try c.readI16();
        const z = try c.readI16();
        local_positions[i] = .{ @floatFromInt(x), @floatFromInt(y), @floatFromInt(z) };
    }

    // Per-vertex SLERP weights
    const wcount = try c.readU32();
    for (0..wcount) |i| {
        const b = try c.readI8();
        if (i < vcount) {
            slerp_weights[i] = decodeSlerpWeight(b);
        }
    }

    // UV1 (interleaved [u, v] pairs)
    const uv1_count = try c.readU32();
    if (ver < 0x81) {
        const raw_uv = try c.readBytes(uv1_count);
        const pairs = @min(vcount, uv1_count / 2);
        for (0..pairs) |i| {
            uvs[i] = .{
                @as(f32, @floatFromInt(raw_uv[i * 2])) * 0.003921569,
                @as(f32, @floatFromInt(raw_uv[i * 2 + 1])) * 0.003921569,
            };
        }
    } else {
        const pairs = uv1_count / 2;
        for (0..pairs) |i| {
            const u = try c.readF32();
            const v = try c.readF32();
            if (i < vcount) {
                uvs[i] = .{ u, v };
            }
        }
        if (uv1_count % 2 == 1) _ = try c.readF32();
    }

    // UV2 (secondary, skip)
    const uv2_count = try c.readU32();
    try c.skip(if (ver < 0x81) uv2_count else uv2_count * 4);

    // Materials (FUN_0043d980)
    const mat_count = try c.readU16();
    const materials = try allocator.alloc(Material, mat_count);
    var mat_loaded: usize = 0;
    errdefer {
        for (materials[0..mat_loaded]) |m| {
            allocator.free(m.tex_name);
            allocator.free(m.indices);
        }
        allocator.free(materials);
    }

    for (0..mat_count) |mi| {
        const fl = try c.readBytes(2);
        const tname_slice = try c.readStrU16();
        const tname = try allocator.dupe(u8, tname_slice);
        errdefer allocator.free(tname);
        const param = try c.readU32();
        const idx_count = try c.readU32();
        const indices = try allocator.alloc(u16, idx_count);
        errdefer allocator.free(indices);
        for (0..idx_count) |k| {
            indices[k] = try c.readU16();
        }
        materials[mi] = .{
            .flags = .{ fl[0], fl[1] },
            .tex_name = tname,
            .mat_param = param,
            .indices = indices,
        };
        mat_loaded += 1;
    }

    // Bones (19 bones)
    var bones: [BONE_COUNT]Bone = undefined;
    for (&bones) |*b| {
        b.* = .{
            .offset = .{ 0, 0, 0 },
            .parent = -1,
            .world_bind = .{ 0, 0, 0 },
        };
    }

    const bone_coords = try c.readU16();
    const bone_count: usize = bone_coords / 3;
    for (0..bone_count) |bi| {
        const ox = try c.readI16();
        const oy = try c.readI16();
        const oz = try c.readI16();
        const parent_u16 = try c.readU16();
        if (bi < BONE_COUNT) {
            const p: i16 = if (parent_u16 == 0xFFFF or parent_u16 >= BONE_COUNT) -1 else @intCast(parent_u16);
            bones[bi].offset = .{ @floatFromInt(ox), @floatFromInt(oy), @floatFromInt(oz) };
            bones[bi].parent = p;
        }
    }

    // Accumulate bind-pose world origins (topological order is 0..18)
    for (0..BONE_COUNT) |bi| {
        const p = bones[bi].parent;
        if (p < 0) {
            bones[bi].world_bind = bones[bi].offset;
        } else {
            const pw = bones[@intCast(p)].world_bind;
            bones[bi].world_bind = .{
                pw[0] + bones[bi].offset[0],
                pw[1] + bones[bi].offset[1],
                pw[2] + bones[bi].offset[2],
            };
        }
    }

    // Per-bone vertex assignment lists
    for (0..bone_count) |bi| {
        const vc = try c.readU16();
        for (0..vc) |_| {
            const vidx = try c.readU16();
            if (vidx < vcount and bi < BONE_COUNT) {
                vertex_bone[vidx] = @intCast(bi);
            }
        }
    }

    // Recompute smooth bind-pose vertex normals (matching FUN_0042fd30 + FUN_0043d300)
    const bind_world = try allocator.alloc([3]f32, vcount);
    defer allocator.free(bind_world);

    var min_y: f32 = 1e9;
    var max_y: f32 = -1e9;
    for (0..vcount) |i| {
        const wb = bones[vertex_bone[i]].world_bind;
        const p = [3]f32{
            wb[0] + local_positions[i][0],
            wb[1] + local_positions[i][1],
            wb[2] + local_positions[i][2],
        };
        bind_world[i] = p;
        if (p[1] < min_y) min_y = p[1];
        if (p[1] > max_y) max_y = p[1];
        bind_normals[i] = .{ 0, 0, 0 };
    }
    if (vcount == 0) {
        min_y = 0;
        max_y = 1600;
    }

    // Accumulate face normals per vertex
    for (materials) |m| {
        var t: usize = 0;
        while (t + 2 < m.indices.len) : (t += 3) {
            const idx0 = m.indices[t];
            const idx1 = m.indices[t + 1];
            const idx2 = m.indices[t + 2];
            if (idx0 >= vcount or idx1 >= vcount or idx2 >= vcount) continue;
            const p0 = bind_world[idx0];
            const p1 = bind_world[idx1];
            const p2 = bind_world[idx2];
            const e1 = [3]f32{ p1[0] - p0[0], p1[1] - p0[1], p1[2] - p0[2] };
            const e2 = [3]f32{ p2[0] - p0[0], p2[1] - p0[1], p2[2] - p0[2] };
            const nx = e1[1] * e2[2] - e1[2] * e2[1];
            const ny = e1[2] * e2[0] - e1[0] * e2[2];
            const nz = e1[0] * e2[1] - e1[1] * e2[0];
            const len = @sqrt(nx * nx + ny * ny + nz * nz);
            if (len > 1e-6) {
                const fnx = nx / len;
                const fny = ny / len;
                const fnz = nz / len;
                for ([_]u16{ idx0, idx1, idx2 }) |vi| {
                    bind_normals[vi][0] += fnx;
                    bind_normals[vi][1] += fny;
                    bind_normals[vi][2] += fnz;
                }
            }
        }
    }

    // Normalize accumulated normals
    for (0..vcount) |i| {
        const n = bind_normals[i];
        const len = @sqrt(n[0] * n[0] + n[1] * n[1] + n[2] * n[2]);
        if (len > 1e-6) {
            bind_normals[i] = .{ n[0] / len, n[1] / len, n[2] / len };
        } else {
            bind_normals[i] = .{ 0, 1, 0 };
        }
    }

    return .{
        .allocator = allocator,
        .version = ver,
        .vertex_count = vcount,
        .local_positions = local_positions,
        .bind_normals = bind_normals,
        .vertex_bone = vertex_bone,
        .slerp_weights = slerp_weights,
        .uvs = uvs,
        .bones = bones,
        .materials = materials,
        .min_bind_y = min_y,
        .bind_height = @max(max_y - min_y, 1.0),
    };
}
