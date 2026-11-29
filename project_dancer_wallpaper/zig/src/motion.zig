const std = @import("std");
const container = @import("container.zig");
const dcz = @import("dcz.zig");
const Cursor = container.Cursor;
const ReadError = container.ReadError;
const BONE_COUNT = dcz.BONE_COUNT;

pub const MotionClip = struct {
    entry_idx: u16,
    beat_span: u8,
    frame_count: u16,
    /// Standing reference root position (frame 0) for proportional retargeting
    ref_root: [3]f32,
    /// Root translation per frame (original units)
    root_translations: [][3]f32,
    /// 19 local bone quaternions (x, y, z, w) per frame, flat length = frame_count * 19
    bone_quats: [][4]f32,
};

pub const MotionPool = struct {
    allocator: std.mem.Allocator,
    pool_id: u32,
    clips: []MotionClip,

    pub fn deinit(self: *MotionPool) void {
        for (self.clips) |clip| {
            self.allocator.free(clip.root_translations);
            self.allocator.free(clip.bone_quats);
        }
        self.allocator.free(self.clips);
    }
};

pub const PoolRef = extern struct {
    pool_id: u32,
    entry_idx: u16,
    _pad: u16 = 0,
};

pub const SeqSegment = extern struct {
    start_slot: u16,
    slot_len: u16,
    ref_idx: u16,
    _pad: u16 = 0,
};

pub const DanceSequence = struct {
    allocator: std.mem.Allocator,
    version: u8,
    total_slots: u16,
    sound_file: []u8,
    motion_refs: []PoolRef,
    segments: []SeqSegment,

    pub fn deinit(self: *DanceSequence) void {
        self.allocator.free(self.sound_file);
        self.allocator.free(self.motion_refs);
        self.allocator.free(self.segments);
    }
};

fn parseMmPayload(allocator: std.mem.Allocator, entry_idx: u16, dec: []const u8) !MotionClip {
    var c = Cursor{ .data = dec };
    const beat_span = try c.readU8();
    const frame_count = try c.readU16();
    const f_usize: usize = frame_count;

    const roots = try allocator.alloc([3]f32, f_usize);
    errdefer allocator.free(roots);

    const quats = try allocator.alloc([4]f32, f_usize * BONE_COUNT);
    errdefer allocator.free(quats);

    for (0..f_usize) |f| {
        const rx = try c.readI16();
        const ry = try c.readI16();
        const rz = try c.readI16();
        roots[f] = .{ @floatFromInt(rx), @floatFromInt(ry), @floatFromInt(rz) };
    }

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

    // Compute reference root position: frame 0 Y (standing pelvis height, typically ~2450),
    // and average X/Z so stage-walking choreography stays centered inside the desktop window.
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

/// Parse a .dmp Motion Pool file (FUN_0042ce80 + FUN_00427f50).
pub fn parseDmp(allocator: std.mem.Allocator, raw_file: []const u8) !MotionPool {
    var c = Cursor{ .data = raw_file };
    const magic = try c.readBytes(2);
    if (!std.mem.eql(u8, magic, "MP")) return ReadError.InvalidMagic;

    const ver = try c.readU8();
    if (ver != 1) return ReadError.UnsupportedVersion;

    const pool_id = try c.readU32();
    const count = try c.readU16();

    // Skip entry size table (count * u32)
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

/// Parse a .dsq Dance Sequence file (FUN_00413440 + FUN_00433b80).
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
            const s = try c.readStrU8();
            allocator.free(sound_file);
            sound_file = try allocator.dupe(u8, s);
        } else if (std.mem.eql(u8, tag, "MS") or std.mem.eql(u8, tag, "MU") or std.mem.eql(u8, tag, "M0")) {
            _ = try c.readU8(); // mver
            const slots = try c.readU16();
            _ = try c.readU8(); // mode

            const ref_base: u16 = @intCast(refs.items.len);
            const arr1 = try allocator.alloc(u16, slots);
            defer allocator.free(arr1);
            const arr2 = try allocator.alloc(u16, slots);
            defer allocator.free(arr2);
            for (0..slots) |s| arr1[s] = try c.readU16();
            for (0..slots) |s| arr2[s] = try c.readU16();

            // Compact slots into contiguous choreography segments (only keep first main dancer track if multiple MS chunks exist)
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

            const rcnt = try c.readU16();
            for (0..rcnt) |_| {
                const pid = try c.readU32();
                const eidx = try c.readU16();
                try refs.append(allocator, .{ .pool_id = pid, .entry_idx = eidx });
            }
        } else if (std.mem.eql(u8, tag, "CS")) {
            _ = try c.readU8();
            const slots = try c.readU16();
            try c.skip(@as(usize, slots) * 6);
            const rcnt = try c.readU16();
            try c.skip(@as(usize, rcnt) * 6);
        } else if (std.mem.eql(u8, tag, "BS")) {
            _ = try c.readU8();
            _ = try c.readU16();
            const bcnt = try c.readU16();
            for (0..bcnt) |_| {
                const n = try c.readU8();
                try c.skip(@as(usize, n) * 2);
            }
        } else if (std.mem.eql(u8, tag, "SS")) {
            // marker
        } else if (std.mem.eql(u8, tag, "SE")) {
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
