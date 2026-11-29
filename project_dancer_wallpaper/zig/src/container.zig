//! 通用二进制容器工具：尾部元数据剥离、首尾字节交换反混淆、RFC-1950 zlib 解压、
//! 小端安全读取游标，以及 `.emp` 加密音频流内存原地解码。

const std = @import("std");

/// 二进制资产解析统一错误集。
pub const ReadError = error{
    /// 数据流意外到达末尾（截断或长度越界）
    UnexpectedEof,
    /// 文件魔数或区块标识不匹配
    InvalidMagic,
    /// 不支持的格式版本号
    UnsupportedVersion,
    /// zlib 解压失败或压缩载荷损坏
    DecompressFailed,
    /// 内存分配失败
    OutOfMemory,
};

/// 剥离文件末尾可选的 `DPID` / `CPID` 扩展元信息尾块。
/// - `DPID` 尾块固定占末尾 `0x24` 字节；
/// - `CPID` 尾块在 `0x24` 前额外携带 4 字节 ASCII 数字长度字段及对应长度的附加载荷。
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

/// 对混淆压缩载荷执行首尾镜像字节交换反混淆，随后进行 RFC-1950 zlib 解压。
/// 规则：当载荷长度 `n > 0x1FE` 时，取末字节 `k = work[n - 1]`，
/// 若 `0 < k * 2 < n`，则将前 `k` 字节与倒数第 2 字节起向前 `k` 字节逐一互换。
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

/// 带边界检查的小端序内存二进制读取游标。
pub const Cursor = struct {
    data: []const u8,
    pos: usize = 0,

    /// 返回当前未读剩余字节数。
    pub fn remaining(self: *const Cursor) usize {
        return self.data.len - self.pos;
    }

    /// 读取连续 `n` 字节切片，越界则返回 `UnexpectedEof`。
    pub fn readBytes(self: *Cursor, n: usize) ReadError![]const u8 {
        if (n > self.remaining()) return ReadError.UnexpectedEof;
        const slice = self.data[self.pos .. self.pos + n];
        self.pos += n;
        return slice;
    }

    /// 跳过 `n` 字节。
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

    /// 读取 16 位无符号长度前缀字符串。
    pub fn readStrU16(self: *Cursor) ReadError![]const u8 {
        const len = try self.readU16();
        return try self.readBytes(len);
    }

    /// 读取 8 位无符号长度前缀字符串。
    pub fn readStrU8(self: *Cursor) ReadError![]const u8 {
        const len = try self.readU8();
        return try self.readBytes(len);
    }
};

/// 跳过高版本角色/序列文件头中的 4 组扩展限制元数据条目。
pub fn skipRestrictionMeta(c: *Cursor) ReadError!void {
    for (0..4) |_| {
        _ = try c.readStrU16();
        _ = try c.readStrU16();
        try c.skip(3);
    }
}

/// 对 `.emp` 封装音频流执行内存原地解码，还原为标准 MP3 字节流供音频引擎直接解码播放。
/// 算法分两步：
/// 1. 递推流异或：`key` 初值为 `0xB9`，每字节累加前一个明文字节后与密文异或；
/// 2. 当文件长度大于 `0x1FFFE`（131,070 字节）时，将前 `0xFFFF`（65,535）字节与末尾镜像互换。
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
