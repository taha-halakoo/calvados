//! The macOS host: Windows and UCRT functions the title imports, implemented
//! on macOS. Every function is `extern "win64"` (the Microsoft x64 calling
//! convention the title's code uses), so title code calls it directly.

use std::collections::HashMap;
use std::sync::OnceLock;

pub mod d3d12x;
pub mod dstorage;
pub mod files;
pub mod gameinput;
pub mod local_storage;
pub mod low;
pub mod display;
pub mod kernel;
pub mod vendor;
pub mod memory;
pub mod mf;
pub mod misc;
pub mod mnk;
pub mod net;
pub mod printf;
pub mod runtime;
pub mod spatial;
pub mod speech;
pub mod strings;
pub mod sync;
pub mod title;
pub mod ucrt;
pub mod unwind;
pub mod wasapi;
pub mod xasync;
pub mod xbox;
pub mod acphal;
pub mod chad;
pub mod xapu;
pub mod xaudio2;
pub mod xg;
pub mod xgamesave;
pub mod xgame;
pub mod xpackage;
pub mod xnetworking;
pub mod xstore;
pub mod xsystem;
pub mod xuser;

/// One host function: its import name and its address.
pub type Export = (&'static str, usize);

/// `exports![f, g]` lists functions under their own names.
#[macro_export]
macro_rules! exports {
    ($($f:ident),* $(,)?) => { vec![$((stringify!($f), $f as *const () as usize)),*] };
}

/// Debug logging of ported larp code: dropped.
#[macro_export]
macro_rules! quiet {
    ($($t:tt)*) => {};
}

/// Warnings of ported larp code: printed as written.
#[macro_export]
macro_rules! warn {
    ($($t:tt)*) => {
        eprintln!("calvados: runtime: {}", stringify!($($t)*))
    };
}

static TABLE: OnceLock<HashMap<&'static str, usize>> = OnceLock::new();

fn table() -> &'static HashMap<&'static str, usize> {
    TABLE.get_or_init(|| {
        let mut t = HashMap::new();
        for e in kernel::exports()
            .into_iter()
            .chain(memory::exports())
            .chain(strings::exports())
            .chain(sync::exports())
            .chain(ucrt::exports())
            .chain(printf::exports())
            .chain(files::exports())
            .chain(misc::exports())
            .chain(unwind::exports())
            .chain(xbox::exports())
            .chain(xsystem::exports())
            .chain(runtime::exports())
            .chain(net::exports())
            .chain(gameinput::exports())
            .chain(dstorage::exports())
            .chain(d3d12x::exports())
            .chain(xg::exports())
            .chain(acphal::exports())
            .chain(xapu::exports())
            .chain(chad::exports())
            .chain(xaudio2::exports())
            .chain(mf::exports())
            .chain(vendor::exports())
        {
            t.insert(e.0, e.1);
        }
        t
    })
}

/// The host function implementing import `name`, if there is one.
pub fn lookup(name: &str) -> Option<usize> {
    table().get(name).copied()
}

/// How many functions the host implements.
pub fn implemented() -> usize {
    table().len()
}

// ---- small helpers shared by the host modules ----

pub type Bool = i32;
pub const TRUE: Bool = 1;
pub const FALSE: Bool = 0;
pub type Handle = usize;

/// A NUL-terminated UTF-16 string as Rust text (lossy).
///
/// # Safety
/// `p` is null or points at a NUL-terminated UTF-16 string.
pub unsafe fn wstr(p: *const u16) -> String {
    if p.is_null() {
        return String::new();
    }
    // SAFETY: the caller hands a NUL-terminated string.
    unsafe {
        let n = wlen(p);
        String::from_utf16_lossy(std::slice::from_raw_parts(p, n))
    }
}

/// Length of a NUL-terminated UTF-16 string.
///
/// # Safety
/// `p` points at a NUL-terminated UTF-16 string.
pub unsafe fn wlen(p: *const u16) -> usize {
    let mut n = 0;
    // SAFETY: walks to the terminator the caller promises.
    while unsafe { *p.add(n) } != 0 {
        n += 1;
    }
    n
}

/// A NUL-terminated byte string as Rust text (lossy).
///
/// # Safety
/// `p` is null or points at a NUL-terminated string.
pub unsafe fn cstr(p: *const u8) -> String {
    if p.is_null() {
        return String::new();
    }
    // SAFETY: the caller hands a NUL-terminated string.
    unsafe { std::ffi::CStr::from_ptr(p.cast()).to_string_lossy().into_owned() }
}

/// A leaked NUL-terminated byte string.
pub fn leak_cstr(s: &str) -> *const u8 {
    let mut v = s.as_bytes().to_vec();
    v.push(0);
    Box::leak(v.into_boxed_slice()).as_ptr()
}

/// A leaked NUL-terminated UTF-16 string.
pub fn leak_wstr(s: &str) -> *const u16 {
    let mut v: Vec<u16> = s.encode_utf16().collect();
    v.push(0);
    Box::leak(v.into_boxed_slice()).as_ptr()
}

/// Windows FILETIME (100 ns since 1601) for now.
pub fn filetime_now() -> u64 {
    let d = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
    unix_to_filetime(d.as_secs() as i64, d.subsec_nanos())
}

pub fn unix_to_filetime(secs: i64, nanos: u32) -> u64 {
    ((secs + 11_644_473_600) as u64) * 10_000_000 + u64::from(nanos / 100)
}

/// Maps a Windows or Xbox path to a host path: the title's drive (`G:`, or a
/// path inside the title folder) to the title folder, `T:` (temp) and the
/// persistent drives to `~/Games/calvados/<drive>`, `\` to `/`.
pub fn host_path(win: &str) -> std::path::PathBuf {
    let p = win.replace('\\', "/");
    let bytes = p.as_bytes();
    if bytes.len() >= 2 && bytes[1] == b':' {
        let drive = (bytes[0] as char).to_ascii_uppercase();
        let rest = p[2..].trim_start_matches('/');
        return match drive {
            'G' => crate::mods::resolve_game_file(rest).unwrap_or_else(|| crate::modules::title_dir().join(rest)),
            d => drives_root().join(d.to_string()).join(rest),
        };
    }
    if p.starts_with('/') {
        return p.into();
    }
    crate::mods::resolve_game_file(&p).unwrap_or_else(|| crate::modules::title_dir().join(p))
}

/// `GetCurrentProcess()` / `GetCurrentThread()` pseudo handles.
pub fn kernel_pseudo(h: Handle) -> bool {
    h == kernel::CURRENT_PROCESS || h == kernel::CURRENT_THREAD
}

/// `~/Games/calvados/drives`: where the title's non-title drives (`T:` temp, save data...) live.
pub fn drives_root() -> std::path::PathBuf {
    let home = std::env::var("HOME").unwrap_or_else(|_| "/tmp".into());
    std::path::Path::new(&home).join("Games/calvados/drives")
}
