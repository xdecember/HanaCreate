//! The key the big pictures of our shapes and grains are kept on disk under (see
//! `src/big_pictures.rs`), given to the code as PROCRAFT_DRAWING_KEY: FNV-1a of the code that
//! draws them and the tables it draws from, so that a build that draws them differently makes them
//! again rather than reading another's.

/// The files whose code or tables the pictures are drawn by.
const DRAWING: [&str; 3] = ["../engine/src/textures.rs", "../engine/src/stock_tones.rs", "src/stand_ins.rs"];

fn main() {
    build_android_preload_policy();
    let mut key = 0xcbf2_9ce4_8422_2325u64;
    for path in DRAWING {
        println!("cargo:rerun-if-changed={path}");
        let text = std::fs::read(path).unwrap_or_default();
        // (the same for a checkout with Windows line ends)
        for byte in path.bytes().chain(text.into_iter().filter(|&b| b != b'\r')) {
            key = (key ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3);
        }
    }
    println!("cargo:rustc-env=PROCRAFT_DRAWING_KEY={key:016x}");
}

fn build_android_preload_policy() {
    println!("cargo:rerun-if-env-changed=ZIG");
    println!("cargo:rerun-if-changed=zig/preload_policy.zig");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("android") {
        return;
    }
    let arch = match std::env::var("CARGO_CFG_TARGET_ARCH").as_deref() {
        Ok("aarch64") => "aarch64",
        Ok("x86_64") => "x86_64",
        other => panic!("unsupported Android architecture for Zig preload policy: {other:?}"),
    };
    let zig = std::env::var_os("ZIG").unwrap_or_else(|| "zig".into());
    let output = std::path::PathBuf::from(std::env::var_os("OUT_DIR").expect("Cargo sets OUT_DIR"))
        .join("libhanacreate_preload_policy.a");
    let target = format!("{arch}-linux-android.26");
    let emit = format!("-femit-bin={}", output.display());
    let status = std::process::Command::new(zig)
        .args(["build-lib", "-static", "-O", "ReleaseSafe", "-target", &target, &emit])
        .arg("zig/preload_policy.zig")
        .status()
        .expect("Zig is required to build HanaCreate's Android preload policy");
    assert!(status.success(), "Zig failed to build the Android preload policy");
    println!("cargo:rustc-link-search=native={}", output.parent().expect("the Zig archive has a parent").display());
    println!("cargo:rustc-link-lib=static=hanacreate_preload_policy");
}
