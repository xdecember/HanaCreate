const Admission = enum(c_int) {
    denied = 0,
    admitted = 1,
};

export fn hanacreate_preload_memory_admitted(available_bytes: u64, threshold_bytes: u64) c_int {
    if (threshold_bytes == 0) return @backingInt(Admission.denied);
    return @backingInt(if (available_bytes / threshold_bytes >= 2) Admission.admitted else Admission.denied);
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
