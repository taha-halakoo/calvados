//! The UCRT's formatted I/O (`__stdio_common_v*printf*`, `__stdio_common_v*scanf`):
//! MSVC printf/scanf semantics over a Windows x64 `va_list` (a pointer to
//! 8-byte argument slots). Text is handled as units: bytes for the narrow
//! functions, UTF-16 code units for the wide ones.
#![allow(non_snake_case)]

use crate::exports;

pub fn exports() -> Vec<super::Export> {
    exports![
        __stdio_common_vsprintf, __stdio_common_vsprintf_s, __stdio_common_vswprintf, __stdio_common_vswprintf_s,
        __stdio_common_vsnwprintf_s, __stdio_common_vsnprintf_s, __stdio_common_vfprintf, __stdio_common_vfwprintf,
        __stdio_common_vsscanf, __stdio_common_vswscanf,
    ]
}

const LEGACY_WIDE_SPECIFIERS: u64 = 4;
const STANDARD_SNPRINTF_BEHAVIOR: u64 = 2;
const SCANF_SECURECRT: u64 = 1;

/// A Windows x64 `va_list`: consecutive 8-byte slots.
pub struct Va(*const u64);

impl Va {
    fn next(&mut self) -> u64 {
        // SAFETY: the caller's va_list holds one slot per conversion.
        let v = unsafe { self.0.read_unaligned() };
        // SAFETY: advancing within the argument area.
        self.0 = unsafe { self.0.add(1) };
        v
    }
}

fn read_narrow(p: u64) -> Vec<u32> {
    if p == 0 {
        return "(null)".bytes().map(u32::from).collect();
    }
    // SAFETY: a NUL-terminated narrow string argument.
    unsafe { std::ffi::CStr::from_ptr(p as *const libc::c_char).to_bytes().iter().map(|&b| u32::from(b)).collect() }
}

fn read_wide(p: u64) -> Vec<u16> {
    if p == 0 {
        return "(null)".encode_utf16().collect();
    }
    // SAFETY: a NUL-terminated UTF-16 string argument.
    unsafe {
        let p = p as *const u16;
        std::slice::from_raw_parts(p, super::wlen(p)).to_vec()
    }
}

/// Text in the output's units: bytes (UTF-8) for narrow output, UTF-16 for wide.
fn text_units(s: &str, wide: bool) -> Vec<u32> {
    if wide { s.encode_utf16().map(u32::from).collect() } else { s.bytes().map(u32::from).collect() }
}

fn narrow_to(units: Vec<u32>, wide: bool) -> Vec<u32> {
    if !wide {
        return units;
    }
    let bytes: Vec<u8> = units.iter().map(|&u| u as u8).collect();
    text_units(&super::strings::decode_bytes(&bytes), true)
}

fn wide_to(units: Vec<u16>, wide: bool) -> Vec<u32> {
    if wide { units.into_iter().map(u32::from).collect() } else { text_units(&String::from_utf16_lossy(&units), false) }
}

#[derive(Default)]
struct Spec {
    left: bool,
    plus: bool,
    space: bool,
    alt: bool,
    zero: bool,
    width: usize,
    precision: Option<usize>,
    size: Size,
}

#[derive(Default, Clone, Copy, PartialEq)]
enum Size {
    #[default]
    Default,
    Char,
    Short,
    Long, // 32-bit on Windows, also "wide" for c/s
    LongLong,
    Ptr, // I, z, t, j, I64
    Wide,
}

fn pad(out: &mut Vec<u32>, body: Vec<u32>, s: &Spec, zero_ok: bool, sign_prefix_len: usize) {
    let len = body.len();
    if len >= s.width {
        out.extend(body);
        return;
    }
    let fill = s.width - len;
    if s.left {
        out.extend(body);
        out.extend(std::iter::repeat_n(u32::from(b' '), fill));
    } else if s.zero && zero_ok {
        out.extend(body[..sign_prefix_len].iter().copied());
        out.extend(std::iter::repeat_n(u32::from(b'0'), fill));
        out.extend(body[sign_prefix_len..].iter().copied());
    } else {
        out.extend(std::iter::repeat_n(u32::from(b' '), fill));
        out.extend(body);
    }
}

fn int_value(v: u64, size: Size, signed: bool) -> (bool, u64) {
    let (neg, mag) = match (size, signed) {
        (Size::Char, true) => ((v as i8) < 0, (v as i8).unsigned_abs() as u64),
        (Size::Short, true) => ((v as i16) < 0, (v as i16).unsigned_abs() as u64),
        (Size::Default | Size::Long | Size::Wide, true) => ((v as i32) < 0, (v as i32).unsigned_abs() as u64),
        (_, true) => ((v as i64) < 0, (v as i64).unsigned_abs()),
        (Size::Char, false) => (false, u64::from(v as u8)),
        (Size::Short, false) => (false, u64::from(v as u16)),
        (Size::Default | Size::Long | Size::Wide, false) => (false, u64::from(v as u32)),
        (_, false) => (false, v),
    };
    (neg, mag)
}

fn fmt_exp(v: f64, prec: usize, upper: bool, three_digits: bool) -> String {
    let s = format!("{v:.prec$e}");
    let (mant, exp) = s.split_once('e').unwrap_or((&s, "0"));
    let e: i32 = exp.parse().unwrap_or(0);
    let digits = if three_digits { 3 } else { 2 };
    let r = format!("{mant}e{}{:0digits$}", if e < 0 { '-' } else { '+' }, e.abs());
    if upper { r.to_uppercase() } else { r }
}

fn strip_zeros(s: String) -> String {
    if !s.contains('.') {
        return s;
    }
    let (num, exp) = match s.find(['e', 'E']) {
        Some(i) => (s[..i].to_owned(), s[i..].to_owned()),
        None => (s.clone(), String::new()),
    };
    let num = num.trim_end_matches('0').trim_end_matches('.').to_owned();
    num + &exp
}

fn fmt_float(v: f64, conv: u8, s: &Spec, three_digits: bool) -> (String, usize) {
    let upper = conv.is_ascii_uppercase();
    let sign = if v.is_sign_negative() && !(v == 0.0 && !v.is_sign_negative()) {
        "-"
    } else if s.plus {
        "+"
    } else if s.space {
        " "
    } else {
        ""
    };
    let a = v.abs();
    let body = if a.is_nan() {
        "nan".to_owned()
    } else if a.is_infinite() {
        "inf".to_owned()
    } else {
        let prec = s.precision.unwrap_or(6);
        match conv.to_ascii_lowercase() {
            b'f' => format!("{a:.prec$}"),
            b'e' => fmt_exp(a, prec, upper, three_digits),
            b'a' => fmt_exp(a, prec, upper, three_digits),
            _ => {
                let p = if prec == 0 { 1 } else { prec };
                let x = if a == 0.0 { 0 } else { a.log10().floor() as i32 };
                let r = if (x as i64) < p as i64 && x >= -4 {
                    format!("{a:.*}", (p as i64 - 1 - x as i64).max(0) as usize)
                } else {
                    fmt_exp(a, p - 1, upper, three_digits)
                };
                if s.alt { r } else { strip_zeros(r) }
            }
        }
    };
    let body = if upper { body.to_uppercase() } else { body };
    (format!("{sign}{body}"), sign.len())
}

/// Formats `fmt` with `va`. `wide` selects UTF-16 output and wide-function specifier rules.
pub fn format(fmt: &[u32], va: &mut Va, wide: bool, options: u64) -> Vec<u32> {
    let legacy_wide = options & LEGACY_WIDE_SPECIFIERS != 0;
    let three_digits = options & 16 != 0;
    let mut out = Vec::with_capacity(fmt.len() + 16);
    let mut i = 0;
    let at = |i: usize| fmt.get(i).copied().unwrap_or(0);
    while i < fmt.len() {
        let c = fmt[i];
        if c != u32::from(b'%') {
            out.push(c);
            i += 1;
            continue;
        }
        i += 1;
        let mut s = Spec::default();
        loop {
            match at(i) as u8 {
                b'-' => s.left = true,
                b'+' => s.plus = true,
                b' ' => s.space = true,
                b'#' => s.alt = true,
                b'0' => s.zero = true,
                _ => break,
            }
            i += 1;
        }
        if at(i) == u32::from(b'*') {
            let w = va.next() as i32;
            if w < 0 {
                s.left = true;
            }
            s.width = w.unsigned_abs() as usize;
            i += 1;
        } else {
            while (at(i) as u8).is_ascii_digit() && at(i) < 128 {
                s.width = s.width * 10 + (at(i) - u32::from(b'0')) as usize;
                i += 1;
            }
        }
        if at(i) == u32::from(b'.') {
            i += 1;
            let mut p = 0usize;
            if at(i) == u32::from(b'*') {
                let v = va.next() as i32;
                s.precision = (v >= 0).then_some(v as usize);
                i += 1;
            } else {
                while (at(i) as u8).is_ascii_digit() && at(i) < 128 {
                    p = p * 10 + (at(i) - u32::from(b'0')) as usize;
                    i += 1;
                }
                s.precision = Some(p);
            }
        }
        let ch = |i: usize| -> u8 { if at(i) < 128 { at(i) as u8 } else { 0 } };
        match ch(i) {
            b'h' if ch(i + 1) == b'h' => {
                s.size = Size::Char;
                i += 2;
            }
            b'h' => {
                s.size = Size::Short;
                i += 1;
            }
            b'l' if ch(i + 1) == b'l' => {
                s.size = Size::LongLong;
                i += 2;
            }
            b'l' => {
                s.size = Size::Long;
                i += 1;
            }
            b'w' => {
                s.size = Size::Wide;
                i += 1;
            }
            b'L' => i += 1,
            b'I' if ch(i + 1) == b'6' && ch(i + 2) == b'4' => {
                s.size = Size::Ptr;
                i += 3;
            }
            b'I' if ch(i + 1) == b'3' && ch(i + 2) == b'2' => {
                s.size = Size::Default;
                i += 3;
            }
            b'I' | b'z' | b't' | b'j' => {
                s.size = Size::Ptr;
                i += 1;
            }
            _ => {}
        }
        let conv = ch(i);
        i += 1;
        match conv {
            b'%' => out.push(u32::from(b'%')),
            b'd' | b'i' | b'u' | b'x' | b'X' | b'o' | b'p' => {
                let size = if conv == b'p' { Size::Ptr } else { s.size };
                let (neg, mag) = int_value(va.next(), size, matches!(conv, b'd' | b'i'));
                let mut digits = match conv {
                    b'x' => format!("{mag:x}"),
                    b'X' => format!("{mag:X}"),
                    b'p' => format!("{mag:016X}"),
                    b'o' => format!("{mag:o}"),
                    _ => mag.to_string(),
                };
                if let Some(p) = s.precision {
                    if p == 0 && mag == 0 {
                        digits.clear();
                    } else if digits.len() < p {
                        digits = "0".repeat(p - digits.len()) + &digits;
                    }
                }
                let prefix = if neg {
                    "-"
                } else if s.plus && matches!(conv, b'd' | b'i') {
                    "+"
                } else if s.space && matches!(conv, b'd' | b'i') {
                    " "
                } else if s.alt && mag != 0 && conv == b'x' {
                    "0x"
                } else if s.alt && mag != 0 && conv == b'X' {
                    "0X"
                } else if s.alt && conv == b'o' && !digits.starts_with('0') {
                    "0"
                } else {
                    ""
                };
                let body = text_units(&format!("{prefix}{digits}"), wide);
                pad(&mut out, body, &s, s.precision.is_none(), prefix.len());
            }
            b'f' | b'F' | b'e' | b'E' | b'g' | b'G' | b'a' | b'A' => {
                let v = f64::from_bits(va.next());
                let (t, sign_len) = fmt_float(v, conv, &s, three_digits);
                let finite = v.is_finite();
                pad(&mut out, text_units(&t, wide), &s, finite, sign_len);
            }
            b'c' | b'C' => {
                let v = va.next();
                let own = wide && legacy_wide;
                let wide_arg = match s.size {
                    Size::Long | Size::Wide => true,
                    Size::Short => false,
                    _ if conv == b'c' => own,
                    _ => !own,
                };
                let body = if wide_arg { wide_to(vec![v as u16], wide) } else { narrow_to(vec![u32::from(v as u8)], wide) };
                pad(&mut out, body, &s, false, 0);
            }
            b's' | b'S' => {
                let p = va.next();
                // %s is the function's own width in legacy (MSVC) mode, narrow in ISO mode;
                // %S is the other width; h / l (w) force narrow / wide.
                let own = wide && legacy_wide;
                let wide_arg = match s.size {
                    Size::Long | Size::Wide => true,
                    Size::Short => false,
                    _ if conv == b's' => own,
                    _ => !own,
                };
                let mut body = if wide_arg { wide_to(read_wide(p), wide) } else { narrow_to(read_narrow(p), wide) };
                if let Some(pr) = s.precision {
                    body.truncate(pr);
                }
                pad(&mut out, body, &s, false, 0);
            }
            b'n' => {
                va.next(); // %n is disabled in the UCRT: the pointer is skipped
            }
            0 => break,
            other => {
                out.push(u32::from(b'%'));
                out.push(u32::from(other));
            }
        }
    }
    out
}

fn fmt_units_narrow(p: *const u8) -> Vec<u32> {
    // SAFETY: a NUL-terminated format string.
    unsafe { std::ffi::CStr::from_ptr(p.cast()).to_bytes().iter().map(|&b| u32::from(b)).collect() }
}

fn fmt_units_wide(p: *const u16) -> Vec<u32> {
    // SAFETY: a NUL-terminated UTF-16 format string.
    unsafe { std::slice::from_raw_parts(p, super::wlen(p)).iter().map(|&u| u32::from(u)).collect() }
}

/// Writes `out` into a buffer of `count` units with snprintf/_vsnprintf rules.
fn store<T: Copy + Default + TryFrom<u32>>(out: &[u32], buf: *mut T, count: usize, standard: bool) -> i32 {
    let len = out.len();
    if buf.is_null() || count == 0 {
        return len as i32;
    }
    let conv = |u: u32| T::try_from(u).unwrap_or_default();
    // SAFETY: writes at most `count` units into the caller's buffer.
    unsafe {
        if len < count {
            for (i, &u) in out.iter().enumerate() {
                buf.add(i).write(conv(u));
            }
            buf.add(len).write(T::default());
            len as i32
        } else if standard {
            for (i, &u) in out.iter().take(count - 1).enumerate() {
                buf.add(i).write(conv(u));
            }
            buf.add(count - 1).write(T::default());
            len as i32
        } else {
            for (i, &u) in out.iter().take(count).enumerate() {
                buf.add(i).write(conv(u));
            }
            -1
        }
    }
}

extern "win64" fn __stdio_common_vsprintf(o: u64, buf: *mut u8, count: usize, fmt: *const u8, _l: usize, va: *const u64) -> i32 {
    let out = format(&fmt_units_narrow(fmt), &mut Va(va), false, o);
    store(&out, buf, count, o & STANDARD_SNPRINTF_BEHAVIOR != 0)
}

extern "win64" fn __stdio_common_vsprintf_s(o: u64, buf: *mut u8, count: usize, fmt: *const u8, _l: usize, va: *const u64) -> i32 {
    let out = format(&fmt_units_narrow(fmt), &mut Va(va), false, o);
    if out.len() >= count {
        if !buf.is_null() && count > 0 {
            // SAFETY: the caller's buffer has at least one unit.
            unsafe { buf.write(0) };
        }
        return -1;
    }
    store(&out, buf, count, true)
}

extern "win64" fn __stdio_common_vswprintf(o: u64, buf: *mut u16, count: usize, fmt: *const u16, _l: usize, va: *const u64) -> i32 {
    let out = format(&fmt_units_wide(fmt), &mut Va(va), true, o);
    store(&out, buf, count, o & STANDARD_SNPRINTF_BEHAVIOR != 0)
}

extern "win64" fn __stdio_common_vswprintf_s(o: u64, buf: *mut u16, count: usize, fmt: *const u16, _l: usize, va: *const u64) -> i32 {
    let out = format(&fmt_units_wide(fmt), &mut Va(va), true, o);
    if out.len() >= count {
        if !buf.is_null() && count > 0 {
            // SAFETY: the caller's buffer has at least one unit.
            unsafe { buf.write(0) };
        }
        return -1;
    }
    store(&out, buf, count, true)
}

extern "win64" fn __stdio_common_vsnwprintf_s(
    o: u64,
    buf: *mut u16,
    count: usize,
    max: usize,
    fmt: *const u16,
    _l: usize,
    va: *const u64,
) -> i32 {
    let mut out = format(&fmt_units_wide(fmt), &mut Va(va), true, o);
    let room = count.saturating_sub(1).min(max);
    let truncated = out.len() > room;
    out.truncate(room);
    store(&out, buf, count, true);
    if truncated { -1 } else { out.len() as i32 }
}

extern "win64" fn __stdio_common_vsnprintf_s(
    o: u64,
    buf: *mut u8,
    count: usize,
    max: usize,
    fmt: *const u8,
    _l: usize,
    va: *const u64,
) -> i32 {
    let mut out = format(&fmt_units_narrow(fmt), &mut Va(va), false, o);
    let room = count.saturating_sub(1).min(max);
    let truncated = out.len() > room;
    out.truncate(room);
    store(&out, buf, count, true);
    if truncated { -1 } else { out.len() as i32 }
}

extern "win64" fn __stdio_common_vfprintf(o: u64, file: usize, fmt: *const u8, _l: usize, va: *const u64) -> i32 {
    let out = format(&fmt_units_narrow(fmt), &mut Va(va), false, o);
    let bytes: Vec<u8> = out.iter().map(|&u| u as u8).collect();
    super::ucrt::file_write(file, &bytes);
    bytes.len() as i32
}

extern "win64" fn __stdio_common_vfwprintf(o: u64, file: usize, fmt: *const u16, _l: usize, va: *const u64) -> i32 {
    let out = format(&fmt_units_wide(fmt), &mut Va(va), true, o);
    let units: Vec<u16> = out.iter().map(|&u| u as u16).collect();
    super::ucrt::file_write(file, String::from_utf16_lossy(&units).as_bytes());
    units.len() as i32
}

// ---- scanf ----

fn is_space(u: u32) -> bool {
    matches!(u, 0x20 | 0x09..=0x0d)
}

/// Scans `input` with `fmt`; `wide` selects UTF-16 storage rules. Returns the assignment count or -1.
fn scan(input: &[u32], fmt: &[u32], va: &mut Va, wide: bool, options: u64) -> i32 {
    let secure = options & SCANF_SECURECRT != 0;
    let mut i = 0usize; // input position
    let mut f = 0usize;
    let mut assigned = 0;
    let fc = |f: usize| fmt.get(f).copied().unwrap_or(0);
    let peek = |i: usize| input.get(i).copied();
    while f < fmt.len() {
        let c = fmt[f];
        if is_space(c) {
            while peek(i).is_some_and(is_space) {
                i += 1;
            }
            f += 1;
            continue;
        }
        if c != u32::from(b'%') {
            if peek(i) != Some(c) {
                break;
            }
            i += 1;
            f += 1;
            continue;
        }
        f += 1;
        if fc(f) == u32::from(b'%') {
            while peek(i).is_some_and(is_space) {
                i += 1;
            }
            if peek(i) != Some(u32::from(b'%')) {
                break;
            }
            i += 1;
            f += 1;
            continue;
        }
        let suppress = fc(f) == u32::from(b'*');
        if suppress {
            f += 1;
        }
        let mut width = 0usize;
        while (fc(f) as u8).is_ascii_digit() && fc(f) < 128 {
            width = width * 10 + (fc(f) - u32::from(b'0')) as usize;
            f += 1;
        }
        let mut size = Size::Default;
        let ch = |f: usize| -> u8 { if fc(f) < 128 { fc(f) as u8 } else { 0 } };
        match ch(f) {
            b'h' if ch(f + 1) == b'h' => {
                size = Size::Char;
                f += 2;
            }
            b'h' => {
                size = Size::Short;
                f += 1;
            }
            b'l' if ch(f + 1) == b'l' => {
                size = Size::LongLong;
                f += 2;
            }
            b'l' | b'L' => {
                size = Size::Long;
                f += 1;
            }
            b'w' => {
                size = Size::Wide;
                f += 1;
            }
            b'I' if ch(f + 1) == b'6' && ch(f + 2) == b'4' => {
                size = Size::Ptr;
                f += 3;
            }
            b'z' | b'j' | b't' => {
                size = Size::Ptr;
                f += 1;
            }
            _ => {}
        }
        let conv = ch(f);
        f += 1;
        if conv == b'n' {
            if !suppress {
                // SAFETY: an int* argument.
                unsafe { (va.next() as *mut i32).write_unaligned(i as i32) };
            }
            continue;
        }
        if !matches!(conv, b'c' | b'[') {
            while peek(i).is_some_and(is_space) {
                i += 1;
            }
        }
        if peek(i).is_none() {
            return if assigned == 0 { -1 } else { assigned };
        }
        let limit = if width == 0 { usize::MAX } else { width };
        match conv {
            b'd' | b'i' | b'u' | b'x' | b'X' | b'o' | b'p' => {
                let start = i;
                let mut text = String::new();
                while let Some(u) = peek(i) {
                    if i - start >= limit {
                        break;
                    }
                    let c = char::from_u32(u).unwrap_or('\0');
                    let ok = c.is_ascii_hexdigit() || c == '-' || c == '+' || c == 'x' || c == 'X';
                    if !ok || ((c == '-' || c == '+') && i != start) {
                        break;
                    }
                    text.push(c);
                    i += 1;
                }
                let (neg, body) = match text.strip_prefix('-') {
                    Some(b) => (true, b),
                    None => (false, text.strip_prefix('+').unwrap_or(&text)),
                };
                let (radix, digits) = match conv {
                    b'x' | b'X' | b'p' => (16, body.trim_start_matches("0x").trim_start_matches("0X")),
                    b'o' => (8, body),
                    b'i' if body.starts_with("0x") || body.starts_with("0X") => (16, &body[2..]),
                    b'i' if body.len() > 1 && body.starts_with('0') => (8, &body[1..]),
                    _ => (10, body),
                };
                let digits: String = digits.chars().take_while(|c| c.is_digit(radix)).collect();
                if digits.is_empty() {
                    break;
                }
                let v = u64::from_str_radix(&digits, radix).unwrap_or(u64::MAX);
                let v = if neg { v.wrapping_neg() } else { v };
                if !suppress {
                    let p = va.next();
                    // SAFETY: an integer pointer argument of the size the conversion names.
                    unsafe {
                        match (conv, size) {
                            (b'p', _) | (_, Size::LongLong | Size::Ptr) => (p as *mut u64).write_unaligned(v),
                            (_, Size::Short) => (p as *mut u16).write_unaligned(v as u16),
                            (_, Size::Char) => (p as *mut u8).write(v as u8),
                            _ => (p as *mut u32).write_unaligned(v as u32),
                        }
                    }
                    assigned += 1;
                }
            }
            b'e' | b'E' | b'f' | b'F' | b'g' | b'G' | b'a' | b'A' => {
                let start = i;
                let mut text = String::new();
                while let Some(u) = peek(i) {
                    if i - start >= limit {
                        break;
                    }
                    let c = char::from_u32(u).unwrap_or('\0');
                    if !(c.is_ascii_digit() || matches!(c, '-' | '+' | '.' | 'e' | 'E' | 'i' | 'n' | 'f' | 'a' | 'I' | 'N' | 'F' | 'A')) {
                        break;
                    }
                    text.push(c);
                    i += 1;
                }
                let Ok(v) = text.parse::<f64>() else { break };
                if !suppress {
                    let p = va.next();
                    // SAFETY: a float* or double* argument.
                    unsafe {
                        if matches!(size, Size::Long | Size::LongLong) {
                            (p as *mut f64).write_unaligned(v);
                        } else {
                            (p as *mut f32).write_unaligned(v as f32);
                        }
                    }
                    assigned += 1;
                }
            }
            b's' | b'c' | b'[' => {
                let mut set: Vec<(u32, u32)> = Vec::new();
                let mut negate = false;
                if conv == b'[' {
                    if fc(f) == u32::from(b'^') {
                        negate = true;
                        f += 1;
                    }
                    let first = f;
                    while f < fmt.len() && (fc(f) != u32::from(b']') || f == first) {
                        if fc(f + 1) == u32::from(b'-') && f + 2 < fmt.len() && fc(f + 2) != u32::from(b']') {
                            set.push((fc(f), fc(f + 2)));
                            f += 3;
                        } else {
                            set.push((fc(f), fc(f)));
                            f += 1;
                        }
                    }
                    f += 1; // ']'
                }
                let count_limit = if conv == b'c' && width == 0 { 1 } else { limit };
                let start = i;
                let mut got = Vec::new();
                while let Some(u) = peek(i) {
                    if i - start >= count_limit {
                        break;
                    }
                    let take = match conv {
                        b's' => !is_space(u),
                        b'c' => true,
                        _ => set.iter().any(|&(a, b)| u >= a && u <= b) != negate,
                    };
                    if !take {
                        break;
                    }
                    got.push(u);
                    i += 1;
                }
                if got.is_empty() {
                    break;
                }
                if !suppress {
                    let p = va.next();
                    if secure {
                        va.next(); // buffer size (trusted here)
                    }
                    let wide_dst = matches!(size, Size::Long | Size::Wide) || (wide && size != Size::Short);
                    // SAFETY: a destination buffer large enough for the conversion (the title's contract).
                    unsafe {
                        if wide_dst {
                            let d = p as *mut u16;
                            for (k, &u) in got.iter().enumerate() {
                                d.add(k).write_unaligned(u as u16);
                            }
                            if conv != b'c' {
                                d.add(got.len()).write_unaligned(0);
                            }
                        } else {
                            let d = p as *mut u8;
                            for (k, &u) in got.iter().enumerate() {
                                d.add(k).write(u as u8);
                            }
                            if conv != b'c' {
                                d.add(got.len()).write(0);
                            }
                        }
                    }
                    assigned += 1;
                }
            }
            _ => break,
        }
    }
    assigned
}

extern "win64" fn __stdio_common_vsscanf(o: u64, buf: *const u8, count: usize, fmt: *const u8, _l: usize, va: *const u64) -> i32 {
    // SAFETY: `count` bytes of input, or a NUL-terminated string when count is SIZE_MAX.
    let input: Vec<u32> = unsafe {
        let bytes = if count == usize::MAX {
            std::ffi::CStr::from_ptr(buf.cast()).to_bytes()
        } else {
            let s = std::slice::from_raw_parts(buf, count);
            &s[..s.iter().position(|&b| b == 0).unwrap_or(s.len())]
        };
        bytes.iter().map(|&b| u32::from(b)).collect()
    };
    scan(&input, &fmt_units_narrow(fmt), &mut Va(va), false, o)
}

extern "win64" fn __stdio_common_vswscanf(o: u64, buf: *const u16, count: usize, fmt: *const u16, _l: usize, va: *const u64) -> i32 {
    // SAFETY: `count` units of input, or a NUL-terminated string when count is SIZE_MAX.
    let input: Vec<u32> = unsafe {
        let n = if count == usize::MAX { super::wlen(buf) } else { count };
        let s = std::slice::from_raw_parts(buf, n);
        s[..s.iter().position(|&u| u == 0).unwrap_or(s.len())].iter().map(|&u| u32::from(u)).collect()
    };
    scan(&input, &fmt_units_wide(fmt), &mut Va(va), true, o)
}
