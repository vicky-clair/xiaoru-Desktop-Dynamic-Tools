//! `.dmp` 骨骼动作库与 `.dsq` 整曲编舞序列解析器。
//! - `.dmp`（Motion Pool）按 `pool_id` 索引多段 `"MM"` 骨骼关键帧片段；
//! - `.dsq`（Dance Sequence）描述整首歌的节拍槽位、关联音轨名以及多段动作引用表。

const std = @import("std");
const container = @import("container.zig");
const dcz = @import("dcz.zig");
const Cursor = container.Cursor;
const ReadError = container.ReadError;
const BONE_COUNT = dcz.BONE_COUNT;

/// 单段骨骼舞蹈动作片段（来自 `.dmp` 中的 `"MM"` 载荷）。
pub const MotionClip = struct {
    /// 动作在所属池中的逻辑条目编号（供 `.dsq` 按 `(pool_id, entry_idx)` 精准定位）
    entry_idx: u16,
    /// 动作跨度节拍数
    beat_span: u8,
    /// 总帧数
    frame_count: u16,
    /// 参考根节点坐标：Y 取第 0 帧站立骨盆高度，X/Z 取全片段均值用于桌面居中重定向
    ref_root: [3]f32,
    /// 逐帧根节点位移（原始坐标单位）
    root_translations: [][3]f32,
    /// 逐帧 19 根骨骼局部单位四元数 `(x, y, z, w)`，扁平长度 = `frame_count * 19`
    bone_quats: [][4]f32,
};

/// 动作库文件（`.dmp`）解析结果。
pub const MotionPool = struct {
    allocator: std.mem.Allocator,
    /// 动作库全局唯一标识（32 位无符号整型）
    pool_id: u32,
    /// 动作库包含的全部动作片段
    clips: []MotionClip,

    pub fn deinit(self: *MotionPool) void {
        for (self.clips) |clip| {
            self.allocator.free(clip.root_translations);
            self.allocator.free(clip.bone_quats);
        }
        self.allocator.free(self.clips);
    }
};

/// `.dsq` 中对某个动作片段的外部引用（与 Rust FFI ABI 对齐）。
pub const PoolRef = extern struct {
    pool_id: u32,
    entry_idx: u16,
    _pad: u16 = 0,
};

/// 压缩后的连续编舞段落：表示在 `[start_slot, start_slot + slot_len)` 节拍区间内播放 `refs[ref_idx]`。
pub const SeqSegment = extern struct {
    start_slot: u16,
    slot_len: u16,
    ref_idx: u16,
    _pad: u16 = 0,
};

/// 整曲舞蹈序列文件（`.dsq`）解析结果。
pub const DanceSequence = struct {
    allocator: std.mem.Allocator,
    /// 序列版本号
    version: u8,
    /// 整曲总节拍槽位数
    total_slots: u16,
    /// 关联配乐文件名（来自 `"SF"` 块，如 `Aiya.mp3` 或 `HeyComeOn.emp`）
    sound_file: []u8,
    /// 本曲引用的全部 `(pool_id, entry_idx)` 列表
    motion_refs: []PoolRef,
    /// 按主舞者动作轨压缩得到的连续编舞段落表
    segments: []SeqSegment,

    pub fn deinit(self: *DanceSequence) void {
        self.allocator.free(self.sound_file);
        self.allocator.free(self.motion_refs);
        self.allocator.free(self.segments);
    }
};

/// 解析单条解压后的 `"MM"` 动作载荷。
fn parseMmPayload(allocator: std.mem.Allocator, entry_idx: u16, dec: []const u8) !MotionClip {
    var c = Cursor{ .data = dec };
    const beat_span = try c.readU8();
    const frame_count = try c.readU16();
    const f_usize: usize = frame_count;

    const roots = try allocator.alloc([3]f32, f_usize);
    errdefer allocator.free(roots);

    const quats = try allocator.alloc([4]f32, f_usize * BONE_COUNT);
    errdefer allocator.free(quats);

    // 读取逐帧根节点位置（每帧 3 个 i16）
    for (0..f_usize) |f| {
        const rx = try c.readI16();
        const ry = try c.readI16();
        const rz = try c.readI16();
        roots[f] = .{ @floatFromInt(rx), @floatFromInt(ry), @floatFromInt(rz) };
    }

    // 读取逐帧 19 根骨骼四元数（量化因子 0.0001），并归一化为单位四元数
    for (0..f_usize) |f| {
        for (0..BONE_COUNT) |b| {
            const qx = @as(f32, @floatFromInt(try c.readI16())) * 0.0001;
            const qy = @as(f32, @floatFromInt(try c.readI16())) * 0.0001;
            const qz = @as(f32, @floatFromInt(try c.readI16())) * 0.0001;
            const qw = @as(f32, @floatFromInt(try c.readI16())) * 0.0001;
            const len = @sqrt(qx * qx + qy * qy + qz * qz + qw * qw);
            if (len > 1e-5) {
                quats[f * BONE_COUNT + b] = .{ qx / len, qy / len, qz / len, qw / len };
            } else {
                quats[f * BONE_COUNT + b] = .{ 0, 0, 0, 1 };
            }
        }
    }

    // 计算重定向基准坐标：Y 取第 0 帧站立高度（典型约 2450），
    // X/Z 取全动作均值以抵消大舞台走位偏移，确保桌面浮窗中人物始终居中
    var ref_root: [3]f32 = .{ 0.0, 0.0, 0.0 };
    if (f_usize > 0) {
        var sum_x: f64 = 0.0;
        var sum_z: f64 = 0.0;
        for (roots) |r| {
            sum_x += r[0];
            sum_z += r[2];
        }
        ref_root = .{
            @floatCast(sum_x / @as(f64, @floatFromInt(f_usize))),
            roots[0][1],
            @floatCast(sum_z / @as(f64, @floatFromInt(f_usize))),
        };
    }

    return .{
        .entry_idx = entry_idx,
        .beat_span = beat_span,
        .frame_count = frame_count,
        .ref_root = ref_root,
        .root_translations = roots,
        .bone_quats = quats,
    };
}

/// 解析 `.dmp` 动作库二进制文件。
/// 外层为未压缩 `"MP"` 头 + 条目长度表，内部每条 `"MM"` 动作独立执行反混淆与 zlib 解压。
pub fn parseDmp(allocator: std.mem.Allocator, raw_file: []const u8) !MotionPool {
    var c = Cursor{ .data = raw_file };
    const magic = try c.readBytes(2);
    if (!std.mem.eql(u8, magic, "MP")) return ReadError.InvalidMagic;

    const ver = try c.readU8();
    if (ver != 1) return ReadError.UnsupportedVersion;

    const pool_id = try c.readU32();
    const count = try c.readU16();

    // 跳过条目压缩大小索引表（count * u32）
    try c.skip(@as(usize, count) * 4);

    const clips = try allocator.alloc(MotionClip, count);
    var loaded: usize = 0;
    errdefer {
        for (clips[0..loaded]) |clip| {
            allocator.free(clip.root_translations);
            allocator.free(clip.bone_quats);
        }
        allocator.free(clips);
    }

    for (0..count) |i| {
        const eidx = try c.readU16();
        const tag = try c.readBytes(2);
        if (!std.mem.eql(u8, tag, "MM")) return ReadError.InvalidMagic;
        const clen = try c.readU32();
        const comp = try c.readBytes(clen);
        const dec = try container.deobfuscateAndInflate(allocator, comp);
        defer allocator.free(dec);

        clips[i] = try parseMmPayload(allocator, eidx, dec);
        loaded += 1;

        // 读取可选附加信息标记 `"AI"` 及必需的条目结束标记 `"EM"`
        var end_tag = try c.readBytes(2);
        if (std.mem.eql(u8, end_tag, "AI")) {
            _ = try c.readU16();
            end_tag = try c.readBytes(2);
        }
        if (!std.mem.eql(u8, end_tag, "EM")) return ReadError.InvalidMagic;
    }

    return .{
        .allocator = allocator,
        .pool_id = pool_id,
        .clips = clips,
    };
}

/// 解析 `.dsq` 整曲舞蹈序列文件。
/// 按双字节区块标记遍历 `"SF"`（音频文件名）、`"MS"/"MU"/"M0"`（动作轨）、
/// `"CS"`（镜头轨）、`"BS"`（节拍辅助轨）直至 `"SE"` 结束。
pub fn parseDsq(allocator: std.mem.Allocator, raw_file: []const u8) !DanceSequence {
    const stripped = container.stripTrailer(raw_file);
    const dec = try container.deobfuscateAndInflate(allocator, stripped);
    defer allocator.free(dec);

    var c = Cursor{ .data = dec };
    const magic = try c.readBytes(2);
    if (!std.mem.eql(u8, magic, "SQ")) return ReadError.InvalidMagic;

    const ver = try c.readU8();
    if (ver > 1) {
        try container.skipRestrictionMeta(&c);
        const arr_cnt = try c.readU32();
        try c.skip(@as(usize, arr_cnt) * 4);
        _ = try c.readStrU16();
        _ = try c.readStrU16();
    }
    const total_slots = try c.readU16();

    var sound_file: []u8 = try allocator.alloc(u8, 0);
    errdefer allocator.free(sound_file);

    var refs: std.ArrayList(PoolRef) = .empty;
    errdefer refs.deinit(allocator);

    var segments: std.ArrayList(SeqSegment) = .empty;
    errdefer segments.deinit(allocator);

    while (c.remaining() >= 2) {
        const tag = try c.readBytes(2);
        if (std.mem.eql(u8, tag, "SF")) {
            // 关联音频文件名
            const s = try c.readStrU8();
            allocator.free(sound_file);
            sound_file = try allocator.dupe(u8, s);
        } else if (std.mem.eql(u8, tag, "MS") or std.mem.eql(u8, tag, "MU") or std.mem.eql(u8, tag, "M0")) {
            _ = try c.readU8(); // 轨道子版本
            const slots = try c.readU16();
            _ = try c.readU8(); // 播放模式标志

            const ref_base: u16 = @intCast(refs.items.len);
            // arr1[s] = 本槽位使用的局部动作引用序号，arr2[s] = 当前动作内部的节拍偏移（归零表示新动作开始）
            const arr1 = try allocator.alloc(u16, slots);
            defer allocator.free(arr1);
            const arr2 = try allocator.alloc(u16, slots);
            defer allocator.free(arr2);
            for (0..slots) |s| arr1[s] = try c.readU16();
            for (0..slots) |s| arr2[s] = try c.readU16();

            // 将逐槽位数组压缩为连续编舞段落（多人编队文件仅取第一条主舞者轨道）
            if (segments.items.len == 0 and slots > 0) {
                var s: usize = 0;
                while (s < slots) {
                    const cur_ref = arr1[s];
                    const start_s = s;
                    s += 1;
                    while (s < slots and arr1[s] == cur_ref and arr2[s] != 0) : (s += 1) {}
                    try segments.append(allocator, .{
                        .start_slot = @intCast(start_s),
                        .slot_len = @intCast(s - start_s),
                        .ref_idx = cur_ref + ref_base,
                    });
                }
            }

            // 读取动作库引用表：(pool_id, entry_idx)
            const rcnt = try c.readU16();
            for (0..rcnt) |_| {
                const pid = try c.readU32();
                const eidx = try c.readU16();
                try refs.append(allocator, .{ .pool_id = pid, .entry_idx = eidx });
            }
        } else if (std.mem.eql(u8, tag, "CS")) {
            // 镜头轨（桌面人偶模式使用固定平视视角，直接跳过）
            _ = try c.readU8();
            const slots = try c.readU16();
            try c.skip(@as(usize, slots) * 6);
            const rcnt = try c.readU16();
            try c.skip(@as(usize, rcnt) * 6);
        } else if (std.mem.eql(u8, tag, "BS")) {
            // 节拍事件辅助轨，跳过
            _ = try c.readU8();
            _ = try c.readU16();
            const bcnt = try c.readU16();
            for (0..bcnt) |_| {
                const n = try c.readU8();
                try c.skip(@as(usize, n) * 2);
            }
        } else if (std.mem.eql(u8, tag, "SS")) {
            // 段分隔标记，无载荷
        } else if (std.mem.eql(u8, tag, "SE")) {
            // 序列正常结束标记
            break;
        } else {
            break;
        }
    }

    return .{
        .allocator = allocator,
        .version = ver,
        .total_slots = total_slots,
        .sound_file = sound_file,
        .motion_refs = try refs.toOwnedSlice(allocator),
        .segments = try segments.toOwnedSlice(allocator),
    };
}
