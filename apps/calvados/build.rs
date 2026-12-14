//! Links calvados with a 64 KiB `__PAGEZERO` (instead of x86-64 macOS's 4 GiB), so
//! the title's 32-bit memory (XMem `ADDRESS_32BIT`) can live below 4 GiB, as on the console,
//! and builds the AppKit side (`src/gpu/appkit.m`) into a static library.

use std::path::PathBuf;
use std::process::Command;

fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("macos") {
        return;
    }
    println!("cargo:rustc-link-arg-bins=-Wl,-pagezero_size,0x10000");

    println!("cargo:rerun-if-changed=src/gpu/appkit.m");
    let out = PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR"));
    let arch = match std::env::var("CARGO_CFG_TARGET_ARCH").as_deref() {
        Ok("aarch64") => "arm64",
        _ => "x86_64",
    };
    println!("cargo:rerun-if-changed=src/gpu/overlay.m");
    println!("cargo:rerun-if-changed=src/gpu/settings_ui.m");
    let mut objs = Vec::new();
    for src in ["appkit", "overlay", "settings_ui"] {
        let obj = out.join(format!("{src}.o"));
        let status = Command::new("clang")
            .args(["-arch", arch, "-fno-objc-arc", "-O2", "-Wall", "-c", &format!("src/gpu/{src}.m"), "-o"])
            .arg(&obj)
            .status()
            .expect("clang (Xcode command line tools) is needed to build calvados");
        assert!(status.success(), "compiling src/gpu/{src}.m failed");
        objs.push(obj);
    }
    let lib = out.join("libcalvados_appkit.a");
    let _ = std::fs::remove_file(&lib);
    let status = Command::new("ar").arg("crs").arg(&lib).args(&objs).status().expect("ar");
    assert!(status.success(), "archiving appkit.o failed");
    println!("cargo:rustc-link-search=native={}", out.display());
    println!("cargo:rustc-link-lib=static=calvados_appkit");
    for f in ["AppKit", "QuartzCore", "Metal", "CoreGraphics", "CoreText", "CoreHaptics", "Foundation", "GameController", "AudioToolbox", "IOKit"] {
        println!("cargo:rustc-link-lib=framework={f}");
    }
}
