//! `.dcz` / `.dco` 3D 骨骼角色与道具网格解析器。
//! 负责读取顶点骨骼局部坐标、SLERP 权重、UV、多材质索引表、19 根骨骼层级结构，
//! 并自动在绑定姿态（Bind Pose）下重算平滑顶点法线。

const std = @import("std");
const container = @import("container.zig");
const Cursor = container.Cursor;
const ReadError = container.ReadError;

/// 标准人形骨架固定骨骼数量（0 号为骨盆根骨骼，其余按拓扑顺序排列）。
pub const BONE_COUNT: usize = 19;

/// 子网格材质与三角形索引列表。
pub const Material = struct {
    /// 材质渲染标志位（如双面渲染 / Alpha 测试等）
    flags: [2]u8,
    /// 贴图文件名（不含目录路径，通常对应同目录下的 `.bmp` / `.jpg` / `.tga` / `.png`）
    tex_name: []u8,
    /// 扩展材质参数
    mat_param: u32,
    /// 三角形顶点索引列表（每 3 个构成一个三角形）
    indices: []u16,
};

/// 单根骨骼的绑定姿态定义。
pub const Bone = struct {
    /// 相对父骨骼的绑定偏移（原始单位约毫米）
    offset: [3]f32,
    /// 父骨骼索引，`-1` 表示根骨骼（Bone 0）
    parent: i16,
    /// 沿拓扑链累加得到的绑定姿态世界坐标
    world_bind: [3]f32,
};

/// 解析完成后的 3D 角色网格数据结构。
pub const CharacterMesh = struct {
    allocator: std.mem.Allocator,
    /// 资产版本号（`0x80` ~ `0x85`）
    version: u8,
    /// 顶点总数
    vertex_count: usize,
    /// 顶点在所属骨骼局部空间下的坐标 `[x, y, z]`（原始单位约毫米）
    local_positions: [][3]f32,
    /// 绑定姿态下按面法线累加归一化的平滑顶点法线
    bind_normals: [][3]f32,
    /// 每个顶点归属的骨骼索引（`0..18`）
    vertex_bone: []u8,
    /// 每个顶点的关节球面插值权重，范围 `[0.0, 1.0]`
    slerp_weights: []f32,
    /// 每个顶点的主贴图纹理坐标 `[u, v]`
    uvs: [][2]f32,
    /// 19 根骨骼定义数组
    bones: [BONE_COUNT]Bone,
    /// 子网格材质列表
    materials: []Material,
    /// 绑定姿态下最低脚底 Y 坐标（用于将角色归一化接地）
    min_bind_y: f32,
    /// 绑定姿态下角色总身高（原始单位）
    bind_height: f32,

    /// 释放角色网格持有的全部堆内存。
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

/// 将量化有符号字节权重还原为 `[0.0, 1.0]` 浮点 SLERP 权重。
/// 负数按 `|b| / 128`，非负数按 `b / 127` 缩放。
fn decodeSlerpWeight(raw_b: i8) f32 {
    if (raw_b < 0) {
        return @as(f32, @floatFromInt(-@as(i32, raw_b))) * 0.0078125;
    } else {
        return @as(f32, @floatFromInt(@as(i32, raw_b))) * 0.007874016;
    }
}

/// 解析 `.dcz` / `.dco` 原始文件内容并构造 `CharacterMesh`。
pub fn parseDcz(allocator: std.mem.Allocator, raw_file: []const u8) !CharacterMesh {
    const stripped = container.stripTrailer(raw_file);
    const dec = try container.deobfuscateAndInflate(allocator, stripped);
    defer allocator.free(dec);

    var c = Cursor{ .data = dec };
    const ver = try c.readU8();
    if (ver < 0x80 or ver > 0x85) return ReadError.UnsupportedVersion;

    // 跳过高版本头部扩展元数据与附加块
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

    // 1. 读取顶点局部坐标（每个顶点为 3 个 i16 分量）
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

    // 2. 读取逐顶点 SLERP 权重
    const wcount = try c.readU32();
    for (0..wcount) |i| {
        const b = try c.readI8();
        if (i < vcount) {
            slerp_weights[i] = decodeSlerpWeight(b);
        }
    }

    // 3. 读取主贴图 UV 坐标（v0x80 为 u8 量化，v0x81+ 为 f32 浮点）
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

    // 跳过第二套辅助 UV 通道（先扩宽为 usize 避免 u32 乘法溢出）
    const uv2_count = try c.readU32();
    try c.skip(if (ver < 0x81) @as(usize, uv2_count) else @as(usize, uv2_count) * 4);

    // 4. 读取多材质子网格定义与三角形索引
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

    // 5. 读取 19 根骨骼局部偏移与父骨骼索引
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
            // 严格强制拓扑父子顺序（parent < bi），拒绝自引用或前向父骨骼索引以杜绝未初始化栈读取
            const p: i16 = if (parent_u16 == 0xFFFF or parent_u16 >= bi or parent_u16 >= BONE_COUNT) -1 else @intCast(parent_u16);
            bones[bi].offset = .{ @floatFromInt(ox), @floatFromInt(oy), @floatFromInt(oz) };
            bones[bi].parent = p;
        }
    }

    // 按拓扑顺序累加每根骨骼在绑定姿态下的世界原点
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

    // 6. 读取每根骨骼所辖顶点列表，写入逐顶点归属骨骼表
    for (0..bone_count) |bi| {
        const vc = try c.readU16();
        for (0..vc) |_| {
            const vidx = try c.readU16();
            if (vidx < vcount and bi < BONE_COUNT) {
                vertex_bone[vidx] = @intCast(bi);
            }
        }
    }

    // 7. 计算绑定姿态世界坐标、包围盒高度与平滑顶点法线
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

    // 遍历全部材质三角形，将单位面法线累加至 3 个顶点实现平滑着色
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

    // 归一化逐顶点法线，退化顶点回退为向上法线 (0, 1, 0)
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
