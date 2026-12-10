#![allow(unsafe_code)]

#[link(name = "hanacreate_preload_policy", kind = "static")]
unsafe extern "C" {
    fn hanacreate_preload_memory_admitted(available_bytes: u64, threshold_bytes: u64) -> i32;
}

#[uniffi::export]
pub fn startup_preload_memory_admitted(available_bytes: u64, threshold_bytes: u64) -> bool {
    unsafe { hanacreate_preload_memory_admitted(available_bytes, threshold_bytes) == 1 }
}
