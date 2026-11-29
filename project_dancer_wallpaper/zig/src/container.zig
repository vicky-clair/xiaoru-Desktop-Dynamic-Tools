const std = @import("std");

pub const ReadError = error{
    UnexpectedEof,
    InvalidMagic,
    UnsupportedVersion,
    DecompressFailed,
    OutOfMemory,
};

/// Strip optional trailing CPID / DPID metadata footer (FUN_00414650 / FUN_00413440).
pub fn stripTrailer(raw: []const u8) []const u8 {
    if (raw.len >= 0x24) {
        const tag = raw[raw.len - 0x24 .. raw.len - 0x20];
        if (std.mem.eql(u8, tag, "DPID")) {
            return raw[0 .. raw.len - 0x24];
        }
        if (std.mem.eql(u8, tag, "CPID") and raw.len >= 0x28) {
            const len_slice = raw[raw.len - 0x28 .. raw.len - 0x24];
            var dlen: usize = 0;
            for (len_slice) |ch| {
                if (ch >= '0' and ch <= '9') {
                    dlen = dlen * 10 + (ch - '0');
                }
            }
            if (dlen > 0 and raw.len >= 0x28 + dlen) {
                return raw[0 .. raw.len - 0x28 - dlen];
            }
            return raw[0 .. raw.len - 0x28];
        }
    }
    return raw;
}

/// Apply FUN_0046bcb0 byte-swap deobfuscation and RFC-1950 zlib inflation.
pub fn deobfuscateAndInflate(allocator: std.mem.Allocator, payload: []const u8) ![]u8 {
    if (payload.len < 2) return ReadError.DecompressFailed;

    const work = try allocator.dupe(u8, payload);
    defer allocator.free(work);

    const n = work.len;
    if (n > 0x1FE) {
        const k: usize = work[n - 1];
        if (k != 0 and k * 2 < n) {
            for (0..k) |i| {
                const j = n - 2 - i;
                std.mem.swap(u8, &work[i], &work[j]);
            }
        }
    }

    var in_reader = std.Io.Reader.fixed(work);
    const window = try allocator.alloc(u8, std.compress.flate.max_window_len);
    defer allocator.free(window);

    var decomp = std.compress.flate.Decompress.init(&in_reader, .zlib, window);
    var out_writer: std.Io.Writer.Allocating = .init(allocator);
    errdefer out_writer.deinit();

    _ = decomp.reader.streamRemaining(&out_writer.writer) catch return ReadError.DecompressFailed;
    return try out_writer.toOwnedSlice();
}

/// Safe little-endian binary reader over an in-memory byte slice.
pub const Cursor = struct {
    data: []const u8,
    pos: usize = 0,

    pub fn remaining(self: *const Cursor) usize {
        return self.data.len - self.pos;
    }

    pub fn readBytes(self: *Cursor, n: usize) ReadError![]const u8 {
        if (n > self.remaining()) return ReadError.UnexpectedEof;
        const slice = self.data[self.pos .. self.pos + n];
        self.pos += n;
        return slice;
    }

    pub fn skip(self: *Cursor, n: usize) ReadError!void {
        _ = try self.readBytes(n);
    }

    pub fn readU8(self: *Cursor) ReadError!u8 {
        const b = try self.readBytes(1);
        return b[0];
    }

    pub fn readI8(self: *Cursor) ReadError!i8 {
        return @bitCast(try self.readU8());
    }

    pub fn readU16(self: *Cursor) ReadError!u16 {
        const b = try self.readBytes(2);
        return std.mem.readInt(u16, b[0..2], .little);
    }

    pub fn readI16(self: *Cursor) ReadError!i16 {
        const b = try self.readBytes(2);
        return std.mem.readInt(i16, b[0..2], .little);
    }

    pub fn readU32(self: *Cursor) ReadError!u32 {
        const b = try self.readBytes(4);
        return std.mem.readInt(u32, b[0..4], .little);
    }

    pub fn readF32(self: *Cursor) ReadError!f32 {
        const bits = try self.readU32();
        return @bitCast(bits);
    }

    pub fn readStrU16(self: *Cursor) ReadError![]const u8 {
        const len = try self.readU16();
        return try self.readBytes(len);
    }

    pub fn readStrU8(self: *Cursor) ReadError![]const u8 {
        const len = try self.readU8();
        return try self.readBytes(len);
    }
};

/// Skip FUN_004328a0 4x restriction metadata entries.
pub fn skipRestrictionMeta(c: *Cursor) ReadError!void {
    for (0..4) |_| {
        _ = try c.readStrU16();
        _ = try c.readStrU16();
        try c.skip(3);
    }
}

/// In-memory legacy .emp stream transform (FUN_00417840 / FUN_004177e0) for playback inside the app.
pub fn decodeEmpInPlace(buf: []u8) void {
    var key: u8 = 0xB9;
    var prev: u8 = 0;
    for (buf) |*b| {
        key = key +% prev;
        prev = b.* ^ key;
        b.* = prev;
    }
    const n = buf.len;
    if (n > 0x1FFFE) {
        for (0..0xFFFF) |i| {
            const j = n - 1 - i;
            std.mem.swap(u8, &buf[i], &buf[j]);
        }
    }
}

