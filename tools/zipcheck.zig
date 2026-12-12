//! Check the ZIP container of an APK or IPA. This reads the end-of-central-directory record,
//! the central directory and each local header. It reports duplicate names and data ranges that
//! fall outside the file. It does not decompress files or hash them; the Rust verifier does that.
//!
//! Both toolkits build this file into their own target name, for example:
//!   zig build-exe tools/zipcheck.zig -target aarch64-linux-musl -mcpu=generic \
//!     -O ReleaseSafe -lc -femit-bin=target/procreate-zipcheck

const std = @import("std");
const c = std.c;

fn u16le(bytes: []const u8, at: usize) u16 {
    return @as(u16, bytes[at]) | (@as(u16, bytes[at + 1]) << 8);
}

fn u32le(bytes: []const u8, at: usize) u32 {
    return @as(u32, bytes[at]) |
        (@as(u32, bytes[at + 1]) << 8) |
        (@as(u32, bytes[at + 2]) << 16) |
        (@as(u32, bytes[at + 3]) << 24);
}

fn fail(comptime format: []const u8, args: anytype) noreturn {
    std.debug.print(format ++ "\n", args);
    std.process.exit(2);
}

fn read_at(fd: c_int, offset: u64, buffer: []u8) bool {
    if (c.lseek(fd, @intCast(offset), 0) < 0) return false; // SEEK_SET
    var done: usize = 0;
    while (done < buffer.len) {
        const got = c.read(fd, buffer.ptr + done, buffer.len - done);
        if (got <= 0) return false;
        done += @intCast(got);
    }
    return true;
}

pub fn main(init: std.process.Init.Minimal) !void {
    const argv = init.args.vector;
    if (argv.len != 2) fail("usage: zipcheck <archive>", .{});
    const fd = c.open(argv[1], .{});
    if (fd < 0) fail("cannot open {s}", .{argv[1]});
    defer _ = c.close(fd);

    const end = c.lseek(fd, 0, 2); // SEEK_END
    if (end < 0) fail("cannot size {s}", .{argv[1]});
    const size: u64 = @intCast(end);
    const tail_len: usize = @intCast(@min(size, 65_557));
    if (tail_len < 22) fail("the archive is smaller than a ZIP end record", .{});

    const allocator = std.heap.page_allocator;
    const tail = try allocator.alloc(u8, tail_len);
    defer allocator.free(tail);
    if (!read_at(fd, size - tail_len, tail)) fail("cannot read the end of the archive", .{});

    var eocd: ?usize = null;
    var at: usize = tail_len - 4;
    while (true) : (at -= 1) {
        if (tail[at] == 0x50 and tail[at + 1] == 0x4b and tail[at + 2] == 0x05 and tail[at + 3] == 0x06) {
            eocd = at;
            break;
        }
        if (at == 0) break;
    }
    const record = eocd orelse fail("the archive has no end-of-central-directory record", .{});
    const entries = u16le(tail, record + 10);
    const directory_size = u32le(tail, record + 12);
    const directory_offset = u32le(tail, record + 16);
    if (entries == 0xffff or directory_size == 0xffff_ffff or directory_offset == 0xffff_ffff) {
        fail("the archive uses ZIP64; this checker does not read it", .{});
    }
    if (@as(u64, directory_offset) + directory_size > size) fail("the central directory is outside the file", .{});
    if (directory_size > 64 << 20) fail("the central directory is larger than 64 MiB", .{});

    const directory = try allocator.alloc(u8, directory_size);
    defer allocator.free(directory);
    if (!read_at(fd, directory_offset, directory)) fail("cannot read the central directory", .{});

    const seen = try allocator.alloc([]const u8, entries);
    defer allocator.free(seen);
    var seen_count: usize = 0;
    var stored: usize = 0;
    var deflated: usize = 0;
    var other: usize = 0;
    var duplicates: usize = 0;
    var bad_records: usize = 0;
    var bad_local: usize = 0;
    var out_of_bounds: usize = 0;

    var cursor: usize = 0;
    var index: usize = 0;
    while (index < entries) : (index += 1) {
        if (cursor + 46 > directory.len) {
            bad_records += 1;
            break;
        }
        if (u32le(directory, cursor) != 0x0201_4b50) {
            bad_records += 1;
            break;
        }
        const method = u16le(directory, cursor + 10);
        const compressed = u32le(directory, cursor + 20);
        const name_length = u16le(directory, cursor + 28);
        const extra_length = u16le(directory, cursor + 30);
        const comment_length = u16le(directory, cursor + 32);
        const local_offset = u32le(directory, cursor + 42);
        const name_start = cursor + 46;
        if (name_start + name_length > directory.len) {
            bad_records += 1;
            break;
        }
        const name = directory[name_start .. name_start + name_length];
        var duplicate = false;
        for (seen[0..seen_count]) |previous| {
            if (std.mem.eql(u8, previous, name)) {
                duplicate = true;
                break;
            }
        }
        if (duplicate) {
            duplicates += 1;
        } else {
            seen[seen_count] = name;
            seen_count += 1;
        }
        switch (method) {
            0 => stored += 1,
            8 => deflated += 1,
            else => other += 1,
        }

        var header: [30]u8 = undefined;
        if (!read_at(fd, local_offset, &header) or u32le(&header, 0) != 0x0403_4b50) {
            bad_local += 1;
        } else {
            const local_name = u16le(&header, 26);
            const local_extra = u16le(&header, 28);
            const data_at = @as(u64, local_offset) + 30 + local_name + local_extra;
            if (data_at + compressed > size) out_of_bounds += 1;
        }
        cursor = name_start + name_length + extra_length + comment_length;
    }

    const bad_total = bad_records + bad_local + out_of_bounds + duplicates;
    var buffer: [512]u8 = undefined;
    const json = try std.fmt.bufPrint(
        &buffer,
        "{{\"archive\":\"{s}\",\"bytes\":{d},\"entries\":{d},\"stored\":{d},\"deflated\":{d},\"other\":{d},\"duplicates\":{d},\"bad_records\":{d},\"bad_local_headers\":{d},\"out_of_bounds\":{d},\"ok\":{s}}}\n",
        .{ argv[1], size, entries, stored, deflated, other, duplicates, bad_records, bad_local, out_of_bounds, if (bad_total == 0) "true" else "false" },
    );
    _ = c.write(1, json.ptr, json.len);
    std.process.exit(if (bad_total == 0) 0 else 1);
}
