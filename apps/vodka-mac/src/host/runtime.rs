//! `xgameruntime.dll`, the console's game runtime (XGame*, XUser*,
//! XTaskQueue*...), ported from larp-hle.
//!
//! A stub linked into the title loads the DLL with `LoadLibraryExW` (a pseudo
//! handle here), looks up the `*ApiImpl` functions with `GetProcAddress` and
//! initialises. Each runtime call then asks `QueryApiImpl` for a COM-style
//! object of its area (provider and interface GUIDs), calls one method and
//! releases it. Areas are added as titles need them; until then the query
//! fails with ERROR_NOT_SUPPORTED, which the title's stub returns to its
//! caller, and the area is logged once by name.
#![allow(non_snake_case)]

use std::sync::Mutex;

use crate::exports;

pub fn exports() -> Vec<super::Export> {
    exports![
        XGameRuntimeInitialize, XGameRuntimeUninitialize, InitializeApiImpl, InitializeApiImplEx,
        InitializeApiImplEx2, UninitializeApiImpl, QueryApiImpl, XErrorReport,
    ]
}

pub type HResult = i32;
pub const S_OK: HResult = 0;
/// `HRESULT_FROM_WIN32(ERROR_NOT_SUPPORTED)`.
pub const NOT_SUPPORTED: HResult = 0x8007_0032u32 as i32;

#[repr(C)]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Guid {
    pub data1: u32,
    pub data2: u16,
    pub data3: u16,
    pub data4: [u8; 8],
}

impl std::fmt::Display for Guid {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let d = self.data4;
        write!(
            f,
            "{:08x}-{:04x}-{:04x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
            self.data1, self.data2, self.data3, d[0], d[1], d[2], d[3], d[4], d[5], d[6], d[7]
        )
    }
}

/// A runtime object as title code calls it: its first word points at the method table.
/// Ours are static, so reference counting is a no-op.
#[repr(C)]
pub struct Object {
    pub vtable: *const usize,
    pub area: &'static str,
}

// SAFETY: a static table of function addresses.
unsafe impl Sync for Object {}

/// A (provider, interface id) pair a title may ask for, and our object.
pub type Interface = (Guid, Guid, &'static Object);

/// The areas implemented so far.
fn interfaces() -> Vec<Interface> {
    Vec::new()
}

/// Provider GUIDs (data1) to area names, for the log (from larp-hle).
const AREA_NAMES: &[(u32, &str)] = &[
    (0x073b7dcb, "XTaskQueue/XAsync (task queues)"),
    (0x01acd177, "XUser (users, sign-in)"),
    (0x7d824997, "XUser device association"),
    (0xe349bd1a, "XSystem (console info)"),
    (0x973a344e, "XGame (title id, features, invites, events)"),
    (0xf4faf4d4, "XPersistentLocalStorage"),
    (0x704c3f58, "XGameSave (saves)"),
    (0xaf406016, "XPackage (the installed package)"),
    (0x37e56907, "XNetworking"),
    (0x0dd112ac, "XStore"),
    (0xdfcd4649, "XGameUI (system dialogs)"),
    (0x3e241977, "XSpeechSynthesizer"),
    (0x03f0fe74, "XDisplay (HDR)"),
    (0xa4f1aee2, "XAppCapture (screenshots)"),
];

fn area_name(g: &Guid) -> &'static str {
    AREA_NAMES.iter().find(|(d, _)| *d == g.data1).map_or("unknown area", |(_, n)| n)
}

/// Areas the title asked for that are not implemented yet, in order.
pub static MISSING: Mutex<Vec<String>> = Mutex::new(Vec::new());

extern "win64" fn XGameRuntimeInitialize() -> HResult {
    S_OK
}

extern "win64" fn XGameRuntimeUninitialize() {}

extern "win64" fn InitializeApiImpl(_version: u64, _build: u64) -> HResult {
    S_OK
}

extern "win64" fn InitializeApiImplEx(_version: u64, _build: u64, _flags: u64) -> HResult {
    S_OK
}

extern "win64" fn InitializeApiImplEx2(_version: u64, _build: u64, _flags: u64, _options: usize) -> HResult {
    S_OK
}

extern "win64" fn UninitializeApiImpl() {}

extern "win64" fn QueryApiImpl(provider: *const Guid, iid: *const Guid, out: *mut usize) -> HResult {
    // SAFETY: the title passes pointers to GUIDs (null tolerated).
    let (Some(&provider), Some(&iid)) = (unsafe { provider.as_ref() }, unsafe { iid.as_ref() }) else {
        return NOT_SUPPORTED;
    };
    if let Some((_, _, object)) = interfaces().into_iter().find(|(p, i, _)| (*p, *i) == (provider, iid))
        && !out.is_null()
    {
        // SAFETY: the title passes room for a pointer.
        unsafe { out.write_unaligned(std::ptr::from_ref::<Object>(object) as usize) };
        return S_OK;
    }
    let key = format!("{} ({provider} / {iid})", area_name(&provider));
    let mut missing = MISSING.lock().unwrap_or_else(|e| e.into_inner());
    if !missing.contains(&key) {
        eprintln!("vodka-mac: the title asked the game runtime for {key}: not implemented yet");
        missing.push(key);
    }
    NOT_SUPPORTED
}

extern "win64" fn XErrorReport(hr: HResult, message: *const u8) {
    // SAFETY: an optional NUL-terminated message.
    let m = if message.is_null() { String::new() } else { unsafe { super::cstr(message) } };
    eprintln!("[title] XErrorReport {:#010x}: {m}", hr as u32);
}
