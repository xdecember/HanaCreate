#![allow(unsafe_code)]

//! Startup-only cache admission. This never limits document or layer capacity.

#[cfg(target_os = "android")]
#[allow(unsafe_code)]
#[link(name = "hanacreate_preload_policy", kind = "static")]
unsafe extern "C" {
    fn hanacreate_preload_memory_admitted(available_bytes: u64, threshold_bytes: u64) -> i32;
    fn hanacreate_preload_budget_bytes(available_bytes: u64, threshold_bytes: u64, requested_bytes: u64) -> u64;
}

#[uniffi::export]
pub fn startup_preload_memory_admitted(available_bytes: u64, threshold_bytes: u64) -> bool {
    #[cfg(target_os = "android")]
    #[allow(unsafe_code)]
    {
        // Android uses the Zig implementation; host builds use the identical reference logic below
        // so UniFFI bindings and non-Android tests can be generated without an Android toolchain.
        unsafe { hanacreate_preload_memory_admitted(available_bytes, threshold_bytes) == 1 }
    }
    #[cfg(not(target_os = "android"))]
    {
        threshold_bytes != 0 && available_bytes / threshold_bytes >= 2
    }
}

/// Optional startup preload bytes after preserving twice Android's low-memory threshold.
/// This is an opportunistic cache budget, not a document or layer-count limit.
#[uniffi::export]
pub fn startup_preload_budget_bytes(available_bytes: u64, threshold_bytes: u64, requested_bytes: u64) -> u64 {
    #[cfg(target_os = "android")]
    #[allow(unsafe_code)]
    {
        unsafe { hanacreate_preload_budget_bytes(available_bytes, threshold_bytes, requested_bytes) }
    }
    #[cfg(not(target_os = "android"))]
    {
        if threshold_bytes == 0 || available_bytes / threshold_bytes < 2 {
            return 0;
        }
        requested_bytes.min(available_bytes - threshold_bytes * 2)
    }
}

#[cfg(test)]
mod tests {
    use super::{startup_preload_budget_bytes, startup_preload_memory_admitted};

    #[test]
    fn admission_requires_two_thresholds_and_rejects_zero() {
        assert!(!startup_preload_memory_admitted(100, 0));
        assert!(!startup_preload_memory_admitted(199, 100));
        assert!(startup_preload_memory_admitted(200, 100));
        assert!(startup_preload_memory_admitted(201, 100));
    }

    #[test]
    fn preload_budget_is_bounded_and_overflow_safe() {
        assert_eq!(startup_preload_budget_bytes(199, 100, 1000), 0);
        assert_eq!(startup_preload_budget_bytes(250, 100, 1000), 50);
        assert_eq!(startup_preload_budget_bytes(250, 100, 40), 40);
        assert_eq!(startup_preload_budget_bytes(u64::MAX, u64::MAX, u64::MAX), 0);
        assert_eq!(startup_preload_budget_bytes(u64::MAX, 1, u64::MAX), u64::MAX - 2);
    }
}
