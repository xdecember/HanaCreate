const Admission = enum(c_int) {
    denied = 0,
    admitted = 1,
};

export fn hanacreate_preload_memory_admitted(available_bytes: u64, threshold_bytes: u64) c_int {
    if (threshold_bytes == 0) return @intFromEnum(Admission.denied);
    return @intFromEnum(if (available_bytes / threshold_bytes >= 2) Admission.admitted else Admission.denied);
}

/// Bytes available for optional startup preloading after preserving two low-memory thresholds.
/// The document and its layer graph are never subject to this preload-only budget.
export fn hanacreate_preload_budget_bytes(available_bytes: u64, threshold_bytes: u64, requested_bytes: u64) u64 {
    if (threshold_bytes == 0 or available_bytes / threshold_bytes < 2) return 0;
    const reserve_bytes = threshold_bytes * 2;
    return @min(requested_bytes, available_bytes - reserve_bytes);
}

test "zero threshold is never admitted" {
    try @import("std").testing.expectEqual(@as(c_int, 0), hanacreate_preload_memory_admitted(100, 0));
}

test "admission requires twice the Android low-memory threshold" {
    try @import("std").testing.expectEqual(@as(c_int, 0), hanacreate_preload_memory_admitted(199, 100));
    try @import("std").testing.expectEqual(@as(c_int, 1), hanacreate_preload_memory_admitted(200, 100));
    try @import("std").testing.expectEqual(@as(c_int, 1), hanacreate_preload_memory_admitted(201, 100));
}

test "division avoids overflow for extreme thresholds" {
    try @import("std").testing.expectEqual(@as(c_int, 0), hanacreate_preload_memory_admitted(@import("std").math.maxInt(u64), @import("std").math.maxInt(u64)));
}

test "preload budget preserves two low-memory thresholds" {
    try @import("std").testing.expectEqual(@as(u64, 0), hanacreate_preload_budget_bytes(199, 100, 1000));
    try @import("std").testing.expectEqual(@as(u64, 50), hanacreate_preload_budget_bytes(250, 100, 1000));
    try @import("std").testing.expectEqual(@as(u64, 40), hanacreate_preload_budget_bytes(250, 100, 40));
}

test "preload budget arithmetic remains bounded at u64 limits" {
    const max = @import("std").math.maxInt(u64);
    try @import("std").testing.expectEqual(@as(u64, 0), hanacreate_preload_budget_bytes(max, max, max));
    try @import("std").testing.expectEqual(@as(u64, max - 2), hanacreate_preload_budget_bytes(max, 1, max));
}
