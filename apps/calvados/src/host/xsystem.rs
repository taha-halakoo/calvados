// Ported from larp-hle (crates/larp-hle/src/modules/xsystem.rs): extern "win64", macOS registry device type.
//! XSystem: the console's identity and sandbox, and how analytics describe
//! the device. Fixed values: one offline retail console, the model the user
//! chose ([`larp_gpu::console`]).
#![allow(clippy::not_unsafe_ptr_arg_deref)]

use super::runtime::{
    Guid, HRESULT, Interface, Methods, Object, add_ref, missing, put_string,
};

pub fn exports() -> Vec<super::Export> {
    device_type::exports()
}

pub const PROVIDER: Guid = Guid::new(
    0xe349_bd1a,
    0xfc20,
    0x4e40,
    [0xb9, 0x9c, 0x41, 0x78, 0xcc, 0x6b, 0x40, 0x9f],
);

/// The interface as Minecraft (2022) asks for it; an older table
/// ended before the device id.
pub const IID: Guid = Guid::new(
    0x6fd7_1f09,
    0x7513,
    0x49f0,
    [0x89, 0xbc, 0xbf, 0xaf, 0x5d, 0xf6, 0xf8, 0x52],
);

/// Analytics information; its interface id is the provider's.
pub const ANALYTICS: Guid = Guid::new(
    0xb884_675d,
    0xb738,
    0x4a9c,
    [0x81, 0x5d, 0x9a, 0x9a, 0x1e, 0x0c, 0x6c, 0x9b],
);

/// 38 characters (39 bytes with the NUL).
const CONSOLE_ID: &str = "00000000000000000000000000000000000001";
/// The retail sandbox.
const SANDBOX: &str = "RETAIL";
/// Base64 of 32 bytes: 44 characters (45 bytes with the NUL).
const DEVICE_ID: &str = "VkljdG9yeSBvZmZsaW5lIGRldmljZSBpZGVudGl0eSE=";

pub static OBJECT: Object = Object::new("system", &VTABLE);
pub static ANALYTICS_OBJECT: Object = Object::new("analytics", &ANALYTICS_VTABLE);

/// The interface as the title (2026) asks for it; it calls the
/// same three slots (0x18, 0x20, 0x28) with the same arguments.
pub const IID_2026: Guid = Guid::new(
    0x1861_cf2e,
    0xe18b,
    0x4834,
    [0xa9, 0xf5, 0xb4, 0xa4, 0xe6, 0xef, 0xb4, 0xcf],
);

pub const INTERFACES: &[Interface] = &[
    (PROVIDER, IID, &OBJECT),
    (PROVIDER, IID_2026, &OBJECT),
    (ANALYTICS, ANALYTICS, &ANALYTICS_OBJECT),
];

type This = *const Object;

extern "win64" fn console_id(_: This, size: usize, buffer: *mut u8, used: *mut usize) -> HRESULT {
    put_string(CONSOLE_ID, size, buffer, used)
}
extern "win64" fn sandbox_id(_: This, size: usize, buffer: *mut u8, used: *mut usize) -> HRESULT {
    put_string(SANDBOX, size, buffer, used)
}
/// The device id this title sees (titles see different ones).
extern "win64" fn device_id(_: This, size: usize, buffer: *mut u8, used: *mut usize) -> HRESULT {
    put_string(DEVICE_ID, size, buffer, used)
}

#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Version {
    pub major: u16,
    pub minor: u16,
    pub build: u16,
    pub revision: u16,
}

#[repr(C)]
pub struct AnalyticsInfo {
    pub os: Version,
    pub hosting_os: Version,
    /// NUL-terminated.
    pub family: [u8; 64],
    pub form: [u8; 64],
}

const OS: Version = Version {
    major: 10,
    minor: 0,
    build: 22000,
    revision: 0,
};

fn text(s: &str) -> [u8; 64] {
    let mut out = [0; 64];
    out[..s.len()].copy_from_slice(s.as_bytes());
    out
}

/// A struct this large comes back through the caller's buffer, whose
/// address is also the return value.
extern "win64" fn analytics_info(_: This, out: *mut AnalyticsInfo) -> *mut AnalyticsInfo {
    let info = AnalyticsInfo {
        os: OS,
        hosting_os: OS,
        family: text("Xbox"),
        form: text(larp_gpu::console::current().name()),
    };
    // SAFETY: the caller passes room for the struct.
    unsafe { out.write(info) };
    out
}

static VTABLE: Methods<6> = Methods([
    missing::<0> as *const (),
    add_ref as *const (),
    add_ref as *const (),
    console_id as *const (), // 0x18
    sandbox_id as *const (), // 0x20
    device_id as *const (),  // 0x28
]);

static ANALYTICS_VTABLE: Methods<4> = Methods([
    missing::<0> as *const (),
    add_ref as *const (),
    add_ref as *const (),
    analytics_info as *const (), // 0x18
]);

/// The device type is not a runtime call: code linked into the title reads
/// `ConsoleMode` from this key (`RegOpenKeyW`, `RegQueryValueExW`) and
/// takes a missing value for a PC. On macOS there is no Windows registry,
/// so every other key answers `ERROR_FILE_NOT_FOUND`.
mod device_type {
    #![allow(non_snake_case)]

    use std::ffi::c_void;

    use larp_gpu::console::{self, Console};

    use crate::exports;

    type Key = *mut c_void;
    const LOCAL_MACHINE: Key = 0xffff_ffff_8000_0002_u64 as Key;
    const KEY: &str = r"Software\Microsoft\Windows NT\CurrentVersion\OEM";
    const VALUE: &str = "ConsoleMode";
    const SUCCESS: u32 = 0;
    const FILE_NOT_FOUND: u32 = 2;
    const INVALID_PARAMETER: u32 = 87;
    const MORE_DATA: u32 = 234;
    const DWORD: u32 = 4;

    /// Stands for the key; never a host handle value.
    static OEM: u8 = 0;
    fn oem() -> Key {
        (&raw const OEM).cast_mut().cast()
    }

    /// What the title's code maps to each model's device type.
    fn console_mode(console: Console) -> u32 {
        match console {
            Console::SeriesX => 0x64,
            Console::SeriesS => 0x60,
        }
    }

    fn is(text: *const u16, expected: &str) -> bool {
        if text.is_null() {
            return false;
        }
        // SAFETY: the title passes a NUL-terminated UTF-16 string.
        let text = unsafe { super::super::wstr(text) };
        text.eq_ignore_ascii_case(expected)
    }

    /// Opens our OEM key for its path; the key has no subkeys, and no other
    /// registry key exists on the console.
    fn open(root: Key, sub: *const u16, out: *mut Key) -> u32 {
        if root == LOCAL_MACHINE && is(sub, KEY) && !out.is_null() {
            // SAFETY: checked non-null; the title passes room for a key.
            unsafe { out.write_unaligned(oem()) };
            return SUCCESS;
        }
        if !out.is_null() {
            // SAFETY: checked non-null.
            unsafe { out.write_unaligned(std::ptr::null_mut()) };
        }
        FILE_NOT_FOUND
    }

    pub extern "win64" fn RegOpenKeyW(root: Key, sub: *const u16, out: *mut Key) -> u32 {
        open(root, sub, out)
    }

    pub extern "win64" fn RegOpenKeyExW(
        root: Key,
        sub: *const u16,
        _options: u32,
        _access: u32,
        out: *mut Key,
    ) -> u32 {
        open(root, sub, out)
    }

    pub extern "win64" fn RegQueryValueExW(
        key: Key,
        name: *const u16,
        _reserved: *mut u32,
        kind: *mut u32,
        data: *mut u8,
        size: *mut u32,
    ) -> u32 {
        if key != oem() || !is(name, VALUE) {
            return FILE_NOT_FOUND;
        }
        if !data.is_null() && size.is_null() {
            return INVALID_PARAMETER;
        }
        // SAFETY: the title passes valid or null pointers, sized by `size`.
        unsafe {
            if !kind.is_null() {
                kind.write_unaligned(DWORD);
            }
            if size.is_null() {
                return SUCCESS;
            }
            let room = size.read_unaligned();
            size.write_unaligned(4);
            if data.is_null() {
                return SUCCESS;
            }
            if room < 4 {
                return MORE_DATA;
            }
            data.cast::<u32>()
                .write_unaligned(console_mode(console::current()));
        }
        tracing::debug!(console = console::current().name(), "device type: read");
        SUCCESS
    }

    pub extern "win64" fn RegCloseKey(_key: Key) -> u32 {
        SUCCESS
    }

    pub(super) fn exports() -> Vec<crate::host::Export> {
        exports![RegOpenKeyW, RegOpenKeyExW, RegQueryValueExW, RegCloseKey]
    }
}
