//! Links vodka-mac with a 64 KiB `__PAGEZERO` (instead of x86-64 macOS's 4 GiB), so
//! the title's 32-bit memory (XMem `ADDRESS_32BIT`) can live below 4 GiB, as on the console.

fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        println!("cargo:rustc-link-arg-bins=-Wl,-pagezero_size,0x10000");
    }
}
