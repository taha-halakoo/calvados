//! Code pages, comparison, case mapping, character classes and locale
//! queries. The title sees an `en-US` system whose ANSI code page decodes as
//! UTF-8 (falling back to Latin-1 for bytes that are not UTF-8).
#![allow(non_snake_case)]

use super::{Bool, TRUE};
use crate::exports;

pub fn exports() -> Vec<super::Export> {
    exports![
        MultiByteToWideChar, WideCharToMultiByte, lstrcmpW, CompareStringEx, LCMapStringEx, GetStringTypeW,
        GetCPInfo, GetLocaleInfoEx, GetUserDefaultLocaleName, LocaleNameToLCID, GetUserDefaultGeoName,
        FormatMessageA,
    ]
}

/// Bytes to text: UTF-8 where valid, Latin-1 otherwise.
pub fn decode_bytes(b: &[u8]) -> String {
    match std::str::from_utf8(b) {
        Ok(s) => s.to_owned(),
        Err(_) => b.iter().map(|&c| c as char).collect(),
    }
}

/// Copies `out` into a caller's buffer of `cap` units, or reports the size needed (`cap == 0`).
fn emit<T: Copy>(out: &[T], dst: *mut T, cap: i32) -> i32 {
    if cap == 0 {
        return out.len() as i32;
    }
    if out.len() > cap as usize {
        crate::thread::set_last_error(122); // ERROR_INSUFFICIENT_BUFFER
        return 0;
    }
    // SAFETY: `out` fits in the caller's buffer of `cap` units.
    unsafe { std::ptr::copy_nonoverlapping(out.as_ptr(), dst, out.len()) };
    out.len() as i32
}

extern "win64" fn MultiByteToWideChar(_cp: u32, _flags: u32, src: *const u8, n: i32, dst: *mut u16, cap: i32) -> i32 {
    // SAFETY: `n` bytes of the caller's string, or a NUL-terminated one when n == -1 (NUL included).
    let bytes = unsafe {
        if n < 0 {
            std::ffi::CStr::from_ptr(src.cast()).to_bytes_with_nul()
        } else {
            std::slice::from_raw_parts(src, n as usize)
        }
    };
    let out: Vec<u16> = decode_bytes(bytes).encode_utf16().collect();
    emit(&out, dst, cap)
}

extern "win64" fn WideCharToMultiByte(
    _cp: u32,
    _flags: u32,
    src: *const u16,
    n: i32,
    dst: *mut u8,
    cap: i32,
    _default: *const u8,
    used_default: *mut Bool,
) -> i32 {
    // SAFETY: `n` units of the caller's string, or a NUL-terminated one when n == -1 (NUL included).
    let units = unsafe {
        let len = if n < 0 { super::wlen(src) + 1 } else { n as usize };
        std::slice::from_raw_parts(src, len)
    };
    if !used_default.is_null() {
        // SAFETY: the caller's optional out pointer.
        unsafe { used_default.write_unaligned(0) };
    }
    let out = String::from_utf16_lossy(units).into_bytes();
    emit(&out, dst, cap)
}

fn units<'a>(p: *const u16, n: i32) -> &'a [u16] {
    // SAFETY: `n` units, or NUL-terminated when negative.
    unsafe {
        let len = if n < 0 { super::wlen(p) } else { n as usize };
        std::slice::from_raw_parts(p, len)
    }
}

fn lower(s: &[u16]) -> Vec<u16> {
    String::from_utf16_lossy(s).to_lowercase().encode_utf16().collect()
}

fn upper(s: &[u16]) -> Vec<u16> {
    String::from_utf16_lossy(s).to_uppercase().encode_utf16().collect()
}

extern "win64" fn lstrcmpW(a: *const u16, b: *const u16) -> i32 {
    match units(a, -1).cmp(units(b, -1)) {
        std::cmp::Ordering::Less => -1,
        std::cmp::Ordering::Equal => 0,
        std::cmp::Ordering::Greater => 1,
    }
}

extern "win64" fn CompareStringEx(
    _locale: *const u16,
    flags: u32,
    a: *const u16,
    na: i32,
    b: *const u16,
    nb: i32,
    _v: usize,
    _r: usize,
    _h: usize,
) -> i32 {
    const NORM_IGNORECASE: u32 = 0x1;
    const LINGUISTIC_IGNORECASE: u32 = 0x10;
    let (a, b) = (units(a, na), units(b, nb));
    let ord = if flags & (NORM_IGNORECASE | LINGUISTIC_IGNORECASE) != 0 { lower(a).cmp(&lower(b)) } else { a.cmp(b) };
    match ord {
        std::cmp::Ordering::Less => 1,
        std::cmp::Ordering::Equal => 2,
        std::cmp::Ordering::Greater => 3,
    }
}

extern "win64" fn LCMapStringEx(
    _locale: *const u16,
    flags: u32,
    src: *const u16,
    n: i32,
    dst: *mut u16,
    cap: i32,
    _v: usize,
    _r: usize,
    _h: usize,
) -> i32 {
    const LCMAP_LOWERCASE: u32 = 0x100;
    const LCMAP_UPPERCASE: u32 = 0x200;
    const LCMAP_SORTKEY: u32 = 0x400;
    let s = units(src, n);
    let mut out = if flags & LCMAP_LOWERCASE != 0 {
        lower(s)
    } else if flags & LCMAP_UPPERCASE != 0 {
        upper(s)
    } else {
        s.to_vec()
    };
    if n < 0 {
        out.push(0);
    }
    if flags & LCMAP_SORTKEY != 0 {
        // A byte sort key: the code units, big-endian, so bytewise order is code-unit order.
        let bytes: Vec<u8> = out.iter().filter(|&&u| u != 0).flat_map(|u| u.to_be_bytes()).chain([0]).collect();
        return emit(&bytes, dst.cast::<u8>(), cap);
    }
    emit(&out, dst, cap)
}

extern "win64" fn GetStringTypeW(kind: u32, src: *const u16, n: i32, out: *mut u16) -> Bool {
    const CT_CTYPE1: u32 = 1;
    let s = units(src, n);
    for (i, &u) in s.iter().enumerate() {
        let c = char::from_u32(u32::from(u)).unwrap_or('\u{fffd}');
        let mut t = 0x200u16; // C1_DEFINED
        if kind == CT_CTYPE1 {
            if c.is_uppercase() {
                t |= 0x1;
            }
            if c.is_lowercase() {
                t |= 0x2;
            }
            if c.is_ascii_digit() {
                t |= 0x4;
            }
            if c.is_whitespace() {
                t |= 0x8;
            }
            if c.is_ascii_punctuation() {
                t |= 0x10;
            }
            if c.is_control() {
                t |= 0x20;
            }
            if c == ' ' || c == '\t' {
                t |= 0x40;
            }
            if c.is_ascii_hexdigit() {
                t |= 0x80;
            }
            if c.is_alphabetic() {
                t |= 0x100;
            }
        }
        // SAFETY: the caller's array of `n` WORDs.
        unsafe { out.add(i).write_unaligned(t) };
    }
    TRUE
}

extern "win64" fn GetCPInfo(cp: u32, info: *mut u8) -> Bool {
    // CPINFO: MaxCharSize u32, DefaultChar[2], LeadByte[12].
    // SAFETY: the caller's 18-byte CPINFO.
    unsafe {
        std::ptr::write_bytes(info, 0, 18);
        (info as *mut u32).write_unaligned(if cp == 65001 { 4 } else { 1 });
        info.add(4).write(b'?');
    }
    TRUE
}

fn locale_value(kind: u32) -> &'static str {
    match kind & 0x0fff_ffff {
        0x0e => ".",            // LOCALE_SDECIMAL
        0x0f => ",",            // LOCALE_STHOUSAND
        0x10 => "3;0",          // LOCALE_SGROUPING
        0x14 => "$",            // LOCALE_SCURRENCY
        0x1004 => "1252",       // LOCALE_IDEFAULTANSICODEPAGE
        0x0b => "437",          // LOCALE_IDEFAULTCODEPAGE
        0x5c => "en-US",        // LOCALE_SNAME
        0x59 => "en",           // LOCALE_SISO639LANGNAME
        0x5a => "US",           // LOCALE_SISO3166CTRYNAME
        0x1001 => "English",    // LOCALE_SENGLISHLANGUAGENAME
        0x1002 => "United States", // LOCALE_SENGLISHCOUNTRYNAME
        0x1f => "M/d/yyyy",     // LOCALE_SSHORTDATE
        0x20 => "dddd, MMMM d, yyyy", // LOCALE_SLONGDATE
        0x1003 => "h:mm:ss tt", // LOCALE_STIMEFORMAT
        0x28 => "AM",
        0x29 => "PM",
        0x0c => "0",            // LOCALE_IMEASURE (metric 0)
        _ => "",
    }
}

extern "win64" fn GetLocaleInfoEx(_name: *const u16, kind: u32, data: *mut u16, cap: i32) -> i32 {
    const LOCALE_RETURN_NUMBER: u32 = 0x2000_0000;
    if kind & LOCALE_RETURN_NUMBER != 0 {
        let v: u32 = locale_value(kind).parse().unwrap_or(0);
        if cap >= 2 {
            // SAFETY: the caller's buffer holds a DWORD (2 units).
            unsafe { (data as *mut u32).write_unaligned(v) };
        }
        return 2;
    }
    let mut out: Vec<u16> = locale_value(kind).encode_utf16().collect();
    out.push(0);
    emit(&out, data, cap)
}

pub extern "win64" fn GetUserDefaultLocaleName(buf: *mut u16, cap: i32) -> i32 {
    let out: Vec<u16> = "en-US\0".encode_utf16().collect();
    emit(&out, buf, cap)
}

extern "win64" fn LocaleNameToLCID(_name: *const u16, _flags: u32) -> u32 {
    0x409
}

extern "win64" fn GetUserDefaultGeoName(buf: *mut u16, cap: i32) -> i32 {
    let out: Vec<u16> = "US\0".encode_utf16().collect();
    emit(&out, buf, cap)
}

extern "win64" fn FormatMessageA(flags: u32, _src: usize, id: u32, _lang: u32, buf: *mut u8, size: u32, _args: usize) -> u32 {
    const ALLOCATE_BUFFER: u32 = 0x100;
    let text = format!("Windows error {id}\r\n");
    let n = text.len();
    // SAFETY: either a malloc'd buffer handed back through `buf`, or the caller's buffer of `size` bytes.
    unsafe {
        if flags & ALLOCATE_BUFFER != 0 {
            let p = libc::malloc(n + 1) as *mut u8;
            std::ptr::copy_nonoverlapping(text.as_ptr(), p, n);
            p.add(n).write(0);
            (buf as *mut *mut u8).write_unaligned(p);
        } else {
            if (size as usize) <= n {
                return 0;
            }
            std::ptr::copy_nonoverlapping(text.as_ptr(), buf, n);
            buf.add(n).write(0);
        }
    }
    n as u32
}
