//! The Universal CRT (`api-ms-win-crt-*`): startup and exit, errno, heap,
//! strings, ctype, locale, math, sorting, time and stdio, on libc. The
//! title's MSVC runtime DLLs (vcruntime140, msvcp140) are its own and run as
//! shipped; this is the part of the C runtime the console's OS provides.
#![allow(non_snake_case, non_upper_case_globals, clippy::missing_safety_doc)]

use std::cell::Cell;
use std::ffi::c_void;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use libc::{c_char, c_int};

use super::{cstr, host_path, leak_cstr, wstr};
use crate::exports;

pub fn exports() -> Vec<super::Export> {
    let mut v = exports![
        // startup and exit
        _initterm, _initterm_e, _set_app_type, _seh_filter_exe, _seh_filter_dll, _configure_narrow_argv,
        _initialize_narrow_environment, _get_initial_narrow_environment, __p___argc, __p___argv, __p__commode,
        __p__environ, __p__fmode, signal,
        _set_fmode, _configthreadlocale, _set_new_mode, __setusermatherr, _initialize_onexit_table,
        _register_onexit_function, _execute_onexit_table, _crt_atexit, _register_thread_local_exe_atexit_callback,
        _cexit, _c_exit, exit, _exit, abort, terminate, _invalid_parameter_noinfo, _invalid_parameter_noinfo_noreturn,
        _set_invalid_parameter_handler, _callnewh, _set_new_handler, _get_narrow_winmain_command_line,
        _beginthreadex, _endthreadex,
        // errno and heap
        _errno, _get_errno, _set_errno, malloc, calloc, realloc, free,
        // narrow strings
        memcpy, memmove, memset, memcmp, strlen, strcmp, strncmp, strcpy, strcat, strncat, strncpy, strcspn, strpbrk, strtok, strtok_s,
        strcpy_s, strcat_s, strncpy_s, _stricmp, _strnicmp, __strncnt, _itoa, atoi, atol, atoll, atof,
        strtol, strtoul, strtoll, strtoull, _strtoi64, _strtoui64, strtod, strtof,
        tolower, toupper, isalnum, isalpha, isdigit, islower, isspace, isupper, isxdigit, btowc,
        // wide strings
        wcslen, wcsnlen, wcscmp, wcscpy_s, wcscat_s, wcsncpy, _wcsdup, _wcsnicmp, _wcsicoll, wcscoll,
        iswalnum, iswdigit, iswspace, iswxdigit,
        // locale
        __pctype_func, ___mb_cur_max_func, ___lc_codepage_func, ___lc_collate_cp_func, ___lc_locale_name_func,
        setlocale, localeconv, _lock_locales, _unlock_locales,
        // math
        acos, acosf, asin, asinf, atan, atan2, atan2f, atanf, cbrtf, ceilf, cos, cosf, erff, exp, exp2, exp2f,
        expf, fmax, fmaxf, fmin, fminf, fmod, fmodf, frexp, ldexp, log, log10f, log2, log2f, logf, lroundf, modf, modff, nextafterf,
        nexttowardf, pow, powf, remainderf, sin, sinf, sinhf, tan, tanf, _dtest, _fdtest, _fdsign,
        // random, sorting
        rand, srand, rand_s, qsort, bsearch,
        // time
        _time64, _difftime64, _gmtime64, _gmtime64_s, _localtime64_s, _mktime64, _mkgmtime64, _ftime64, strftime,
        // stdio and files
        _get_stream_buffer_pointers, _ftelli64, ferror, fgetwc, fputwc, ungetwc,
        strerror, _isnan, _wtoi, wcstok_s, wcstombs, wcstoull, _crt_at_quick_exit, _invoke_watson, _wassert,
        _Getdays, _Getmonths, _W_Getdays, _W_Getmonths, _Gettnames, _W_Gettnames, _Strftime, _Wcsftime,
        __acrt_iob_func, fopen, _fsopen, _wfopen, _wfsopen, fclose, fflush, fread, fwrite, fputs, fputc, fgetc, fgets, fgetws, puts, putchar,
        ungetc, fseek, _fseeki64, ftell, rewind, fgetpos, fsetpos, setvbuf, _lock_file, _unlock_file,
        remove, _wremove, _wrename, _wrmdir, _wchdir, _wgetcwd, _wstat64,
    ];
    v.shrink_to_fit();
    v
}


type Win0 = extern "win64" fn();
type WinInt0 = extern "win64" fn() -> c_int;

// ---- startup and exit ----

fn in_title(p: *const usize) -> bool {
    crate::modules::module_at(p as usize).is_some_and(|m| !m.is_dll())
}

extern "win64" fn _initterm(mut p: *const usize, end: *const usize) {
    let title = in_title(p);
    if title {
        crate::progress::stage(crate::progress::CRT);
    }
    while p < end {
        // SAFETY: a table of function pointers (or nulls) the title's CRT laid out.
        let f = unsafe { p.read() };
        if f != 0 {
            // SAFETY: a static initializer of the title.
            let f: Win0 = unsafe { std::mem::transmute(f) };
            f();
        }
        // SAFETY: walking the table.
        p = unsafe { p.add(1) };
    }
    if title {
        crate::progress::stage(crate::progress::GAME);
    }
}

extern "win64" fn _initterm_e(mut p: *const usize, end: *const usize) -> c_int {
    if in_title(p) {
        crate::progress::stage(crate::progress::CRT);
    }
    while p < end {
        // SAFETY: as in _initterm.
        let f = unsafe { p.read() };
        if f != 0 {
            // SAFETY: a static initializer returning an error code.
            let f: WinInt0 = unsafe { std::mem::transmute(f) };
            let r = f();
            if r != 0 {
                return r;
            }
        }
        // SAFETY: walking the table.
        p = unsafe { p.add(1) };
    }
    0
}

extern "win64" fn _set_app_type(_t: c_int) {}

extern "win64" fn _seh_filter_exe(_code: u32, _info: usize) -> c_int {
    0
}

extern "win64" fn _seh_filter_dll(_code: u32, _info: usize) -> c_int {
    0
}

static ARGC: AtomicUsize = AtomicUsize::new(0);
static mut ARGC_INT: c_int = 0;
static mut ARGV: *mut *mut c_char = std::ptr::null_mut();
static mut ENVP: *mut *mut c_char = std::ptr::null_mut();
static mut COMMODE: c_int = 0;

extern "win64" fn _configure_narrow_argv(_mode: c_int) -> c_int {
    if ARGC.swap(1, Ordering::AcqRel) == 0 {
        let exe = leak_cstr("game.exe") as *mut c_char;
        let argv = Box::leak(Box::new([exe, std::ptr::null_mut()]));
        // SAFETY: set once, before the title reads them.
        unsafe {
            ARGC_INT = 1;
            ARGV = argv.as_mut_ptr();
        }
    }
    0
}

extern "win64" fn _initialize_narrow_environment() -> c_int {
    // SAFETY: set once, before the title reads it.
    unsafe {
        if ENVP.is_null() {
            ENVP = Box::leak(Box::new([std::ptr::null_mut::<c_char>()])).as_mut_ptr();
        }
    }
    0
}

extern "win64" fn _get_initial_narrow_environment() -> *mut *mut c_char {
    _initialize_narrow_environment();
    // SAFETY: initialised just above.
    unsafe { ENVP }
}

extern "win64" fn __p___argc() -> *mut c_int {
    &raw mut ARGC_INT
}

extern "win64" fn __p___argv() -> *mut *mut *mut c_char {
    &raw mut ARGV
}

extern "win64" fn __p__commode() -> *mut c_int {
    &raw mut COMMODE
}

static mut FMODE: c_int = 0x4000; // _O_TEXT

extern "win64" fn __p__environ() -> *mut *mut *mut c_char {
    _initialize_narrow_environment();
    &raw mut ENVP
}

extern "win64" fn __p__fmode() -> *mut c_int {
    &raw mut FMODE
}

/// `signal`: handlers are not delivered (yet); reports SIG_DFL as the previous one.
extern "win64" fn signal(_sig: c_int, _handler: usize) -> usize {
    0
}

extern "win64" fn _set_fmode(_m: c_int) -> c_int {
    0
}

extern "win64" fn _configthreadlocale(_f: c_int) -> c_int {
    2 // _DISABLE_PER_THREAD_LOCALE
}

extern "win64" fn _set_new_mode(_m: c_int) -> c_int {
    0
}

extern "win64" fn __setusermatherr(_f: usize) {}

/// `_onexit_table_t`: first, last, end.
#[repr(C)]
struct OnExitTable {
    first: *mut usize,
    last: *mut usize,
    end: *mut usize,
}

extern "win64" fn _initialize_onexit_table(t: *mut OnExitTable) -> c_int {
    // SAFETY: the caller's table.
    unsafe {
        (*t).first = std::ptr::null_mut();
        (*t).last = std::ptr::null_mut();
        (*t).end = std::ptr::null_mut();
    }
    0
}

extern "win64" fn _register_onexit_function(t: *mut OnExitTable, f: usize) -> c_int {
    // SAFETY: the caller's table, grown with realloc.
    unsafe {
        let t = &mut *t;
        if t.last == t.end {
            let used = if t.first.is_null() { 0 } else { t.last.offset_from(t.first) as usize };
            let cap = (used * 2).max(16);
            let p = libc::realloc(t.first.cast(), cap * 8) as *mut usize;
            if p.is_null() {
                return -1;
            }
            t.first = p;
            t.last = p.add(used);
            t.end = p.add(cap);
        }
        t.last.write(f);
        t.last = t.last.add(1);
    }
    0
}

extern "win64" fn _execute_onexit_table(t: *mut OnExitTable) -> c_int {
    // SAFETY: the caller's table; functions run last-registered first.
    unsafe {
        let t = &mut *t;
        let (first, mut last) = (t.first, t.last);
        t.first = std::ptr::null_mut();
        t.last = std::ptr::null_mut();
        t.end = std::ptr::null_mut();
        while !first.is_null() && last > first {
            last = last.sub(1);
            let f = last.read();
            if f != 0 {
                let f: Win0 = std::mem::transmute(f);
                f();
            }
        }
        libc::free(first.cast());
    }
    0
}

static ATEXIT: Mutex<Vec<usize>> = Mutex::new(Vec::new());

extern "win64" fn _crt_atexit(f: usize) -> c_int {
    ATEXIT.lock().unwrap_or_else(|e| e.into_inner()).push(f);
    0
}

extern "win64" fn _register_thread_local_exe_atexit_callback(_f: usize) {}

fn run_atexit() {
    let list = std::mem::take(&mut *ATEXIT.lock().unwrap_or_else(|e| e.into_inner()));
    for f in list.into_iter().rev() {
        // SAFETY: an atexit function of the title.
        let f: Win0 = unsafe { std::mem::transmute(f) };
        f();
    }
}

extern "win64" fn _cexit() {
    run_atexit();
}

extern "win64" fn _c_exit() {}

extern "win64" fn exit(code: c_int) -> ! {
    run_atexit();
    flush_all();
    eprintln!("calvados: the title exited (code {code})");
    crate::progress::panel(&format!("the title exiting (code {code})"));
    std::process::exit(code)
}

extern "win64" fn _exit(code: c_int) -> ! {
    flush_all();
    eprintln!("calvados: the title exited (code {code})");
    std::process::exit(code)
}

fn fail(what: &str) -> ! {
    flush_all();
    eprintln!("calvados: the title called {what}");
    crate::progress::panel(what);
    std::process::exit(5)
}

extern "win64" fn abort() -> ! {
    fail("abort()")
}

extern "win64" fn terminate() -> ! {
    fail("terminate() (an unhandled C++ exception or a noexcept violation)")
}

extern "win64" fn _invalid_parameter_noinfo() {
    eprintln!("calvados: the CRT reported an invalid parameter (continuing)");
}

extern "win64" fn _invalid_parameter_noinfo_noreturn() -> ! {
    fail("_invalid_parameter_noinfo_noreturn (a CRT parameter check failed)")
}

extern "win64" fn _set_invalid_parameter_handler(_h: usize) -> usize {
    0
}

extern "win64" fn _callnewh(_size: usize) -> c_int {
    0
}

extern "win64" fn _set_new_handler(_h: usize) -> usize {
    0
}

extern "win64" fn _get_narrow_winmain_command_line() -> *const u8 {
    b"\0".as_ptr()
}

extern "win64" fn _beginthreadex(_sa: usize, stack: u32, start: usize, arg: usize, flags: u32, id: *mut u32) -> usize {
    let (h, tid) = super::sync::spawn(start, arg, stack as usize, flags & 4 != 0);
    if !id.is_null() {
        // SAFETY: the caller's optional id out pointer.
        unsafe { id.write_unaligned(tid) };
    }
    h
}

extern "win64" fn _endthreadex(code: u32) -> ! {
    super::sync::exit_current(code)
}

// ---- errno and heap ----

thread_local! {
    static ERRNO: Cell<c_int> = const { Cell::new(0) };
}

extern "win64" fn _errno() -> *mut c_int {
    ERRNO.with(Cell::as_ptr)
}

extern "win64" fn _get_errno(out: *mut c_int) -> c_int {
    // SAFETY: the caller's out pointer.
    unsafe { out.write_unaligned(ERRNO.with(Cell::get)) };
    0
}

extern "win64" fn _set_errno(v: c_int) -> c_int {
    ERRNO.with(|e| e.set(v));
    0
}

fn set_errno(v: c_int) {
    ERRNO.with(|e| e.set(v));
}

extern "win64" fn malloc(n: usize) -> *mut c_void {
    // SAFETY: plain allocation (macOS malloc is 16-byte aligned, like the UCRT's on x64).
    unsafe { libc::malloc(n.max(1)) }
}

extern "win64" fn calloc(n: usize, size: usize) -> *mut c_void {
    // SAFETY: plain zeroed allocation.
    unsafe { libc::calloc(n.max(1), size.max(1)) }
}

extern "win64" fn realloc(p: *mut c_void, n: usize) -> *mut c_void {
    // SAFETY: a block from malloc/calloc/realloc (or null).
    unsafe { libc::realloc(p, n) }
}

extern "win64" fn free(p: *mut c_void) {
    // SAFETY: a block from malloc/calloc/realloc (or null).
    unsafe { libc::free(p) }
}

// ---- narrow strings (libc semantics match the "C" locale) ----

macro_rules! fwd {
    ($($name:ident($($a:ident: $t:ty),*) -> $r:ty;)*) => {$(
        extern "win64" fn $name($($a: $t),*) -> $r {
            // SAFETY: the same contract as the C function of this name.
            unsafe { libc::$name($($a),*) }
        }
    )*};
}

fwd! {
    memcpy(d: *mut c_void, s: *const c_void, n: usize) -> *mut c_void;
    memmove(d: *mut c_void, s: *const c_void, n: usize) -> *mut c_void;
    memset(d: *mut c_void, c: c_int, n: usize) -> *mut c_void;
    memcmp(a: *const c_void, b: *const c_void, n: usize) -> c_int;
    strlen(s: *const c_char) -> usize;
    strcmp(a: *const c_char, b: *const c_char) -> c_int;
    strncmp(a: *const c_char, b: *const c_char, n: usize) -> c_int;
    strcpy(d: *mut c_char, s: *const c_char) -> *mut c_char;
    strcat(d: *mut c_char, s: *const c_char) -> *mut c_char;
    strncat(d: *mut c_char, s: *const c_char, n: usize) -> *mut c_char;
    strncpy(d: *mut c_char, s: *const c_char, n: usize) -> *mut c_char;
    strcspn(s: *const c_char, r: *const c_char) -> usize;
    strpbrk(s: *const c_char, a: *const c_char) -> *mut c_char;
    strtok(s: *mut c_char, d: *const c_char) -> *mut c_char;
    atoi(s: *const c_char) -> c_int;
    atof(s: *const c_char) -> f64;
    strtod(s: *const c_char, e: *mut *mut c_char) -> f64;
    tolower(c: c_int) -> c_int;
    toupper(c: c_int) -> c_int;
    isalnum(c: c_int) -> c_int;
    isalpha(c: c_int) -> c_int;
    isdigit(c: c_int) -> c_int;
    islower(c: c_int) -> c_int;
    isspace(c: c_int) -> c_int;
    isupper(c: c_int) -> c_int;
    isxdigit(c: c_int) -> c_int;
}

extern "win64" fn strtok_s(s: *mut c_char, d: *const c_char, ctx: *mut *mut c_char) -> *mut c_char {
    // SAFETY: strtok_r has strtok_s's contract.
    unsafe { libc::strtok_r(s, d, ctx) }
}

/// Windows `long` is 32-bit.
extern "win64" fn atol(s: *const c_char) -> i32 {
    // SAFETY: a NUL-terminated string.
    unsafe { libc::atol(s) as i32 }
}

extern "win64" fn atoll(s: *const c_char) -> i64 {
    // SAFETY: a NUL-terminated string.
    unsafe { libc::atoll(s) }
}

extern "win64" fn strtol(s: *const c_char, e: *mut *mut c_char, base: c_int) -> i32 {
    // SAFETY: a NUL-terminated string; clamped to Windows' 32-bit long.
    unsafe { libc::strtol(s, e, base).clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32 }
}

extern "win64" fn strtoul(s: *const c_char, e: *mut *mut c_char, base: c_int) -> u32 {
    // SAFETY: a NUL-terminated string; clamped to Windows' 32-bit unsigned long.
    unsafe { libc::strtoul(s, e, base).min(u64::from(u32::MAX)) as u32 }
}

extern "win64" fn strtoll(s: *const c_char, e: *mut *mut c_char, base: c_int) -> i64 {
    // SAFETY: a NUL-terminated string.
    unsafe { libc::strtoll(s, e, base) }
}

extern "win64" fn strtoull(s: *const c_char, e: *mut *mut c_char, base: c_int) -> u64 {
    // SAFETY: a NUL-terminated string.
    unsafe { libc::strtoull(s, e, base) }
}

extern "win64" fn _strtoi64(s: *const c_char, e: *mut *mut c_char, base: c_int) -> i64 {
    strtoll(s, e, base)
}

extern "win64" fn _strtoui64(s: *const c_char, e: *mut *mut c_char, base: c_int) -> u64 {
    strtoull(s, e, base)
}

extern "win64" fn strtof(s: *const c_char, e: *mut *mut c_char) -> f32 {
    unsafe extern "C" {
        #[link_name = "strtof"]
        fn c(s: *const c_char, end: *mut *mut c_char) -> f32;
    }
    // SAFETY: a NUL-terminated string.
    unsafe { c(s, e) }
}

extern "win64" fn _stricmp(a: *const c_char, b: *const c_char) -> c_int {
    // SAFETY: NUL-terminated strings.
    unsafe { libc::strcasecmp(a, b) }
}

extern "win64" fn _strnicmp(a: *const c_char, b: *const c_char, n: usize) -> c_int {
    // SAFETY: NUL-terminated strings.
    unsafe { libc::strncasecmp(a, b, n) }
}

extern "win64" fn __strncnt(s: *const c_char, n: usize) -> usize {
    // SAFETY: at most `n` bytes of the string.
    unsafe { libc::strnlen(s, n) }
}

const EINVAL: c_int = 22;
const ERANGE: c_int = 34;

extern "win64" fn strcpy_s(d: *mut c_char, size: usize, s: *const c_char) -> c_int {
    // SAFETY: a destination of `size` bytes and a NUL-terminated source.
    unsafe {
        let n = libc::strlen(s);
        if d.is_null() || n >= size {
            if !d.is_null() && size > 0 {
                d.write(0);
            }
            return ERANGE;
        }
        std::ptr::copy_nonoverlapping(s, d, n + 1);
    }
    0
}

extern "win64" fn strcat_s(d: *mut c_char, size: usize, s: *const c_char) -> c_int {
    // SAFETY: a NUL-terminated destination in `size` bytes and a NUL-terminated source.
    unsafe {
        let have = libc::strnlen(d, size);
        if have == size {
            return EINVAL;
        }
        strcpy_s(d.add(have), size - have, s)
    }
}

extern "win64" fn strncpy_s(d: *mut c_char, size: usize, s: *const c_char, count: usize) -> c_int {
    const TRUNCATE: usize = usize::MAX;
    // SAFETY: a destination of `size` bytes and a source of at least `count` bytes or NUL-terminated.
    unsafe {
        if d.is_null() || size == 0 {
            return EINVAL;
        }
        let n = libc::strnlen(s, count);
        if n >= size {
            if count == TRUNCATE {
                std::ptr::copy_nonoverlapping(s, d, size - 1);
                d.add(size - 1).write(0);
                return 80; // STRUNCATE
            }
            d.write(0);
            return ERANGE;
        }
        std::ptr::copy_nonoverlapping(s, d, n);
        d.add(n).write(0);
    }
    0
}

extern "win64" fn _itoa(v: c_int, buf: *mut c_char, radix: c_int) -> *mut c_char {
    let s = match radix {
        16 => format!("{:x}", v as u32),
        8 => format!("{:o}", v as u32),
        2 => format!("{:b}", v as u32),
        _ => v.to_string(),
    };
    // SAFETY: the caller's buffer (at most 33 bytes for any radix).
    unsafe {
        std::ptr::copy_nonoverlapping(s.as_ptr().cast(), buf, s.len());
        buf.add(s.len()).write(0);
    }
    buf
}

extern "win64" fn btowc(c: c_int) -> u16 {
    if (0..128).contains(&c) { c as u16 } else { 0xffff }
}

// ---- wide strings (UTF-16) ----

fn wslice<'a>(p: *const u16) -> &'a [u16] {
    // SAFETY: a NUL-terminated UTF-16 string.
    unsafe { std::slice::from_raw_parts(p, super::wlen(p)) }
}

extern "win64" fn wcslen(p: *const u16) -> usize {
    // SAFETY: a NUL-terminated UTF-16 string.
    unsafe { super::wlen(p) }
}

extern "win64" fn wcsnlen(p: *const u16, max: usize) -> usize {
    let mut n = 0;
    // SAFETY: at most `max` units of the string.
    while n < max && unsafe { *p.add(n) } != 0 {
        n += 1;
    }
    n
}

fn ord(o: std::cmp::Ordering) -> c_int {
    o as c_int
}

extern "win64" fn wcscmp(a: *const u16, b: *const u16) -> c_int {
    ord(wslice(a).cmp(wslice(b)))
}

fn wlower(s: &[u16]) -> Vec<u16> {
    s.iter().map(|&u| if (u16::from(b'A')..=u16::from(b'Z')).contains(&u) { u + 32 } else { u }).collect()
}

extern "win64" fn _wcsnicmp(a: *const u16, b: *const u16, n: usize) -> c_int {
    let a = wlower(&wslice(a)[..wcsnlen(a, n)]);
    let b = wlower(&wslice(b)[..wcsnlen(b, n)]);
    ord(a.cmp(&b))
}

extern "win64" fn _wcsicoll(a: *const u16, b: *const u16) -> c_int {
    ord(wlower(wslice(a)).cmp(&wlower(wslice(b))))
}

extern "win64" fn wcscoll(a: *const u16, b: *const u16) -> c_int {
    wcscmp(a, b)
}

extern "win64" fn wcscpy_s(d: *mut u16, size: usize, s: *const u16) -> c_int {
    let src = wslice(s);
    if d.is_null() || src.len() >= size {
        if !d.is_null() && size > 0 {
            // SAFETY: the destination has room for the terminator.
            unsafe { d.write(0) };
        }
        return ERANGE;
    }
    // SAFETY: `src` and its terminator fit in `size` units.
    unsafe {
        std::ptr::copy_nonoverlapping(src.as_ptr(), d, src.len());
        d.add(src.len()).write(0);
    }
    0
}

extern "win64" fn wcscat_s(d: *mut u16, size: usize, s: *const u16) -> c_int {
    let have = wcsnlen(d, size);
    if have == size {
        return EINVAL;
    }
    // SAFETY: appending within the destination's `size` units.
    wcscpy_s(unsafe { d.add(have) }, size - have, s)
}

extern "win64" fn wcsncpy(d: *mut u16, s: *const u16, n: usize) -> *mut u16 {
    let src = wslice(s);
    // SAFETY: the destination holds `n` units.
    unsafe {
        for i in 0..n {
            d.add(i).write(src.get(i).copied().unwrap_or(0));
        }
    }
    d
}

extern "win64" fn _wcsdup(s: *const u16) -> *mut u16 {
    let src = wslice(s);
    // SAFETY: a fresh block for the copy and its terminator.
    unsafe {
        let p = libc::malloc((src.len() + 1) * 2) as *mut u16;
        std::ptr::copy_nonoverlapping(src.as_ptr(), p, src.len());
        p.add(src.len()).write(0);
        p
    }
}

fn wch(c: u16) -> char {
    char::from_u32(u32::from(c)).unwrap_or('\0')
}

extern "win64" fn iswalnum(c: u16) -> c_int {
    c_int::from(wch(c).is_alphanumeric())
}

extern "win64" fn iswdigit(c: u16) -> c_int {
    c_int::from(wch(c).is_ascii_digit())
}

extern "win64" fn iswspace(c: u16) -> c_int {
    c_int::from(wch(c).is_whitespace())
}

extern "win64" fn iswxdigit(c: u16) -> c_int {
    c_int::from(wch(c).is_ascii_hexdigit())
}

// ---- locale: the "C" locale ----

static PCTYPE: std::sync::OnceLock<Box<[u16; 257]>> = std::sync::OnceLock::new();

extern "win64" fn __pctype_func() -> *const u16 {
    let t = PCTYPE.get_or_init(|| {
        let mut t = Box::new([0u16; 257]);
        for c in 0u8..=255 {
            let ch = c as char;
            let mut v = 0u16;
            if c.is_ascii_uppercase() {
                v |= 0x1 | 0x100;
            }
            if c.is_ascii_lowercase() {
                v |= 0x2 | 0x100;
            }
            if c.is_ascii_digit() {
                v |= 0x4;
            }
            if matches!(c, b' ' | b'\t'..=b'\r') {
                v |= 0x8;
            }
            if c.is_ascii_punctuation() {
                v |= 0x10;
            }
            if c.is_ascii_control() {
                v |= 0x20;
            }
            if c == b' ' {
                v |= 0x40;
            }
            if ch.is_ascii_hexdigit() {
                v |= 0x80;
            }
            t[usize::from(c) + 1] = v;
        }
        t
    });
    // index 0 is EOF (-1); the table the title indexes starts at 1
    t[1..].as_ptr()
}

extern "win64" fn ___mb_cur_max_func() -> c_int {
    1
}

extern "win64" fn ___lc_codepage_func() -> u32 {
    0
}

extern "win64" fn ___lc_collate_cp_func() -> u32 {
    0
}

static LOCALE_NAMES: [usize; 6] = [0; 6];

extern "win64" fn ___lc_locale_name_func() -> *const usize {
    LOCALE_NAMES.as_ptr()
}

extern "win64" fn setlocale(_cat: c_int, _locale: *const c_char) -> *const u8 {
    b"C\0".as_ptr()
}

/// The UCRT's `struct lconv` for the "C" locale (narrow fields, then wide ones).
#[repr(C)]
struct Lconv {
    narrow: [*const u8; 10],
    chars: [u8; 8],
    wide: [*const u16; 8],
}

// SAFETY: immutable static data, shared read-only.
unsafe impl Sync for Lconv {}
// SAFETY: as above.
unsafe impl Send for Lconv {}

static LCONV: std::sync::OnceLock<Lconv> = std::sync::OnceLock::new();

extern "win64" fn localeconv() -> *const Lconv {
    LCONV.get_or_init(|| {
        let e = b"\0".as_ptr();
        let we = super::leak_wstr("");
        Lconv {
            narrow: [b".\0".as_ptr(), e, e, e, e, e, e, e, e, e],
            chars: [127; 8],
            wide: [super::leak_wstr("."), we, we, we, we, we, we, we],
        }
    })
}

extern "win64" fn _lock_locales() {}

extern "win64" fn _unlock_locales() {}

// ---- math ----

macro_rules! math1 {
    ($($name:ident($t:ty) = $e:expr;)*) => {$(
        extern "win64" fn $name(x: $t) -> $t { let f: fn($t) -> $t = $e; f(x) }
    )*};
}

math1! {
    acos(f64) = f64::acos; acosf(f32) = f32::acos; asin(f64) = f64::asin; asinf(f32) = f32::asin;
    atan(f64) = f64::atan; atanf(f32) = f32::atan; cbrtf(f32) = f32::cbrt; ceilf(f32) = f32::ceil;
    cos(f64) = f64::cos; cosf(f32) = f32::cos; exp(f64) = f64::exp; exp2(f64) = f64::exp2;
    exp2f(f32) = f32::exp2; expf(f32) = f32::exp; log(f64) = f64::ln; log10f(f32) = f32::log10;
    log2(f64) = f64::log2; log2f(f32) = f32::log2; logf(f32) = f32::ln; sin(f64) = f64::sin;
    sinf(f32) = f32::sin; sinhf(f32) = f32::sinh; tan(f64) = f64::tan; tanf(f32) = f32::tan;
}

extern "win64" fn atan2(y: f64, x: f64) -> f64 {
    y.atan2(x)
}

extern "win64" fn atan2f(y: f32, x: f32) -> f32 {
    y.atan2(x)
}

// fmax and fmin: a NaN operand gives the other one, as Rust's max and min do.
extern "win64" fn fmax(x: f64, y: f64) -> f64 {
    x.max(y)
}

extern "win64" fn fmaxf(x: f32, y: f32) -> f32 {
    x.max(y)
}

extern "win64" fn fmin(x: f64, y: f64) -> f64 {
    x.min(y)
}

extern "win64" fn fminf(x: f32, y: f32) -> f32 {
    x.min(y)
}

extern "win64" fn fmod(x: f64, y: f64) -> f64 {
    x % y
}

extern "win64" fn fmodf(x: f32, y: f32) -> f32 {
    x % y
}

extern "win64" fn pow(x: f64, y: f64) -> f64 {
    x.powf(y)
}

extern "win64" fn powf(x: f32, y: f32) -> f32 {
    x.powf(y)
}

extern "win64" fn erff(x: f32) -> f32 {
    unsafe extern "C" {
        #[link_name = "erff"]
        fn c(x: f32) -> f32;
    }
    // SAFETY: libm.
    unsafe { c(x) }
}

extern "win64" fn nextafterf(x: f32, y: f32) -> f32 {
    unsafe extern "C" {
        #[link_name = "nextafterf"]
        fn c(x: f32, y: f32) -> f32;
    }
    // SAFETY: libm.
    unsafe { c(x, y) }
}

/// Windows `long double` is `double`.
extern "win64" fn nexttowardf(x: f32, y: f64) -> f32 {
    nextafterf(x, if y > f64::from(x) { f32::INFINITY } else if y < f64::from(x) { f32::NEG_INFINITY } else { x })
}

extern "win64" fn remainderf(x: f32, y: f32) -> f32 {
    unsafe extern "C" {
        #[link_name = "remainderf"]
        fn c(x: f32, y: f32) -> f32;
    }
    // SAFETY: libm.
    unsafe { c(x, y) }
}

extern "win64" fn lroundf(x: f32) -> i32 {
    x.round() as i32
}

extern "win64" fn frexp(x: f64, e: *mut c_int) -> f64 {
    unsafe extern "C" {
        #[link_name = "frexp"]
        fn c(x: f64, e: *mut c_int) -> f64;
    }
    // SAFETY: libm with the caller's out pointer.
    unsafe { c(x, e) }
}

extern "win64" fn ldexp(x: f64, e: c_int) -> f64 {
    x * 2f64.powi(e)
}

extern "win64" fn modf(x: f64, i: *mut f64) -> f64 {
    // SAFETY: the caller's out pointer.
    unsafe { i.write_unaligned(x.trunc()) };
    x - x.trunc()
}

extern "win64" fn modff(x: f32, i: *mut f32) -> f32 {
    // SAFETY: the caller's out pointer.
    unsafe { i.write_unaligned(x.trunc()) };
    x - x.trunc()
}

fn classify(c: std::num::FpCategory) -> i16 {
    use std::num::FpCategory::*;
    match c {
        Infinite => 1,
        Nan => 2,
        Normal => -1,
        Subnormal => -2,
        Zero => 0,
    }
}

extern "win64" fn _dtest(x: *const f64) -> i16 {
    // SAFETY: the caller's double.
    classify(unsafe { x.read_unaligned() }.classify())
}

extern "win64" fn _fdtest(x: *const f32) -> i16 {
    // SAFETY: the caller's float.
    classify(unsafe { x.read_unaligned() }.classify())
}

extern "win64" fn _fdsign(x: f32) -> c_int {
    if x.is_sign_negative() { 0x8000 } else { 0 }
}

// ---- random and sorting ----

thread_local! {
    static SEED: Cell<u32> = const { Cell::new(1) };
}

extern "win64" fn srand(s: u32) {
    SEED.with(|c| c.set(s));
}

extern "win64" fn rand() -> c_int {
    SEED.with(|c| {
        let n = c.get().wrapping_mul(214_013).wrapping_add(2_531_011);
        c.set(n);
        ((n >> 16) & 0x7fff) as c_int
    })
}

extern "win64" fn rand_s(out: *mut u32) -> c_int {
    // SAFETY: the caller's out pointer.
    unsafe { out.write_unaligned(libc::arc4random()) };
    0
}

type Cmp = extern "win64" fn(*const c_void, *const c_void) -> c_int;

extern "win64" fn qsort(base: *mut u8, n: usize, width: usize, cmp: Cmp) {
    // Heap sort in place with the title's comparator (any comparator, no allocation).
    let at = |i: usize| -> *mut u8 { unsafe { base.add(i * width) } };
    let swap = |a: usize, b: usize| {
        if a != b {
            // SAFETY: two distinct elements of the caller's array.
            unsafe { std::ptr::swap_nonoverlapping(at(a), at(b), width) };
        }
    };
    let less = |a: usize, b: usize| cmp(at(a).cast(), at(b).cast()) < 0;
    let sift = |mut root: usize, end: usize| loop {
        let mut child = 2 * root + 1;
        if child >= end {
            break;
        }
        if child + 1 < end && less(child, child + 1) {
            child += 1;
        }
        if !less(root, child) {
            break;
        }
        swap(root, child);
        root = child;
    };
    for i in (0..n / 2).rev() {
        sift(i, n);
    }
    for end in (1..n).rev() {
        swap(0, end);
        sift(0, end);
    }
}

extern "win64" fn bsearch(key: *const c_void, base: *const u8, n: usize, width: usize, cmp: Cmp) -> *const c_void {
    let (mut lo, mut hi) = (0usize, n);
    while lo < hi {
        let mid = (lo + hi) / 2;
        // SAFETY: an element of the caller's sorted array.
        let p = unsafe { base.add(mid * width) }.cast();
        match cmp(key, p) {
            0 => return p,
            c if c < 0 => hi = mid,
            _ => lo = mid + 1,
        }
    }
    std::ptr::null()
}

// ---- time (Windows `struct tm` is the 9 C fields) ----

#[repr(C)]
#[derive(Default, Clone, Copy)]
struct WinTm {
    sec: c_int,
    min: c_int,
    hour: c_int,
    mday: c_int,
    mon: c_int,
    year: c_int,
    wday: c_int,
    yday: c_int,
    isdst: c_int,
}

fn to_win(t: &libc::tm) -> WinTm {
    WinTm {
        sec: t.tm_sec,
        min: t.tm_min,
        hour: t.tm_hour,
        mday: t.tm_mday,
        mon: t.tm_mon,
        year: t.tm_year,
        wday: t.tm_wday,
        yday: t.tm_yday,
        isdst: t.tm_isdst,
    }
}

fn from_win(w: &WinTm) -> libc::tm {
    // SAFETY: a zeroed libc tm.
    let mut t: libc::tm = unsafe { std::mem::zeroed() };
    t.tm_sec = w.sec;
    t.tm_min = w.min;
    t.tm_hour = w.hour;
    t.tm_mday = w.mday;
    t.tm_mon = w.mon;
    t.tm_year = w.year;
    t.tm_wday = w.wday;
    t.tm_yday = w.yday;
    t.tm_isdst = w.isdst;
    t
}

extern "win64" fn _time64(out: *mut i64) -> i64 {
    // SAFETY: plain time query.
    let t = unsafe { libc::time(std::ptr::null_mut()) };
    if !out.is_null() {
        // SAFETY: the caller's optional out pointer.
        unsafe { out.write_unaligned(t) };
    }
    t
}

extern "win64" fn _difftime64(a: i64, b: i64) -> f64 {
    (a - b) as f64
}

fn convert(t: *const i64, local: bool) -> Option<WinTm> {
    // SAFETY: the caller's time value.
    let secs = unsafe { t.read_unaligned() };
    // SAFETY: plain conversion into a zeroed tm.
    unsafe {
        let mut tm: libc::tm = std::mem::zeroed();
        let r = if local { libc::localtime_r(&secs, &mut tm) } else { libc::gmtime_r(&secs, &mut tm) };
        (!r.is_null()).then(|| to_win(&tm))
    }
}

thread_local! {
    static GMTIME: Cell<WinTm> = Cell::new(WinTm::default());
}

extern "win64" fn _gmtime64(t: *const i64) -> *mut WinTm {
    match convert(t, false) {
        Some(w) => GMTIME.with(|c| {
            c.set(w);
            c.as_ptr()
        }),
        None => std::ptr::null_mut(),
    }
}

extern "win64" fn _gmtime64_s(out: *mut WinTm, t: *const i64) -> c_int {
    match convert(t, false) {
        // SAFETY: the caller's tm.
        Some(w) => unsafe {
            out.write_unaligned(w);
            0
        },
        None => EINVAL,
    }
}

extern "win64" fn _localtime64_s(out: *mut WinTm, t: *const i64) -> c_int {
    match convert(t, true) {
        // SAFETY: the caller's tm.
        Some(w) => unsafe {
            out.write_unaligned(w);
            0
        },
        None => EINVAL,
    }
}

extern "win64" fn _mktime64(w: *mut WinTm) -> i64 {
    // SAFETY: the caller's tm, normalised in place like mktime does.
    unsafe {
        let mut t = from_win(&*w);
        let r = libc::mktime(&mut t);
        *w = to_win(&t);
        r
    }
}

extern "win64" fn _mkgmtime64(w: *mut WinTm) -> i64 {
    // SAFETY: the caller's tm, normalised in place.
    unsafe {
        let mut t = from_win(&*w);
        let r = libc::timegm(&mut t);
        *w = to_win(&t);
        r
    }
}

extern "win64" fn _ftime64(out: *mut u8) {
    let d = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
    // struct __timeb64: time i64, millitm u16, timezone i16, dstflag i16.
    // SAFETY: the caller's 16-byte structure.
    unsafe {
        (out as *mut i64).write_unaligned(d.as_secs() as i64);
        (out.add(8) as *mut u16).write_unaligned(d.subsec_millis() as u16);
        (out.add(10) as *mut i16).write_unaligned(0);
        (out.add(12) as *mut i16).write_unaligned(0);
    }
}

extern "win64" fn strftime(buf: *mut c_char, max: usize, fmt: *const c_char, w: *const WinTm) -> usize {
    // SAFETY: the caller's buffer, format and tm.
    unsafe {
        let t = from_win(&*w);
        libc::strftime(buf, max, fmt, &t)
    }
}

// ---- stdio: the title's FILE* is our handle around a libc FILE ----

unsafe extern "C" {
    fn flockfile(f: *mut libc::FILE);
    fn funlockfile(f: *mut libc::FILE);
}

pub struct File {
    f: *mut libc::FILE,
    /// The buffer pointers `_get_stream_buffer_pointers` hands out: kept empty, so the
    /// C++ streams always call back into these stdio functions.
    base: *mut c_char,
    ptr: *mut c_char,
    cnt: c_int,
    error: bool,
}

fn new_file(f: *mut libc::FILE) -> usize {
    Box::into_raw(Box::new(File { f, base: std::ptr::null_mut(), ptr: std::ptr::null_mut(), cnt: 0, error: false })) as usize
}

static STD: std::sync::OnceLock<[usize; 3]> = std::sync::OnceLock::new();

fn std_files() -> &'static [usize; 3] {
    STD.get_or_init(|| {
        let mk = |fd: c_int, mode: &std::ffi::CStr| {
            // SAFETY: wraps the process's standard streams.
            new_file(unsafe { libc::fdopen(fd, mode.as_ptr()) })
        };
        [mk(0, c"r"), mk(1, c"w"), mk(2, c"w")]
    })
}

extern "win64" fn __acrt_iob_func(i: u32) -> usize {
    std_files()[(i as usize).min(2)]
}

fn raw(file: usize) -> *mut libc::FILE {
    if file == 0 {
        return std::ptr::null_mut();
    }
    // SAFETY: a File made by this module.
    unsafe { (*(file as *const File)).f }
}

/// Writes bytes to a title FILE (used by the printf family).
pub fn file_write(file: usize, bytes: &[u8]) {
    let f = raw(file);
    if !f.is_null() {
        // SAFETY: an open libc stream.
        unsafe { libc::fwrite(bytes.as_ptr().cast(), 1, bytes.len(), f) };
    }
}

fn open(path: &str, mode: &str) -> usize {
    let host = host_path(path);
    if mode.contains(['w', 'a']) {
        if let Some(dir) = host.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
    }
    let mode: String = mode.chars().filter(|c| matches!(c, 'r' | 'w' | 'a' | '+' | 'b')).collect();
    let (Ok(p), Ok(m)) = (std::ffi::CString::new(host.to_string_lossy().as_bytes()), std::ffi::CString::new(mode)) else {
        return 0;
    };
    // SAFETY: plain fopen of a host path.
    let f = unsafe { libc::fopen(p.as_ptr(), m.as_ptr()) };
    if f.is_null() {
        set_errno(2); // ENOENT
        return 0;
    }
    new_file(f)
}

extern "win64" fn fopen(path: *const u8, mode: *const u8) -> usize {
    // SAFETY: NUL-terminated strings.
    open(&unsafe { cstr(path) }, &unsafe { cstr(mode) })
}

extern "win64" fn _fsopen(path: *const u8, mode: *const u8, _share: c_int) -> usize {
    fopen(path, mode)
}

extern "win64" fn _wfopen(path: *const u16, mode: *const u16) -> usize {
    // SAFETY: NUL-terminated UTF-16 strings.
    open(&unsafe { wstr(path) }, &unsafe { wstr(mode) })
}

extern "win64" fn _wfsopen(path: *const u16, mode: *const u16, _share: c_int) -> usize {
    _wfopen(path, mode)
}

extern "win64" fn fclose(file: usize) -> c_int {
    if file == 0 || std_files().contains(&file) {
        return 0;
    }
    // SAFETY: a File made by `open`, closed once.
    unsafe {
        let b = Box::from_raw(file as *mut File);
        libc::fclose(b.f)
    }
}

extern "win64" fn fflush(file: usize) -> c_int {
    // SAFETY: an open stream (or null for all).
    unsafe { libc::fflush(raw(file)) }
}

extern "win64" fn fread(buf: *mut c_void, size: usize, n: usize, file: usize) -> usize {
    // SAFETY: the caller's buffer and an open stream.
    unsafe { libc::fread(buf, size, n, raw(file)) }
}

extern "win64" fn fwrite(buf: *const c_void, size: usize, n: usize, file: usize) -> usize {
    // SAFETY: the caller's buffer and an open stream.
    unsafe { libc::fwrite(buf, size, n, raw(file)) }
}

extern "win64" fn fputs(s: *const c_char, file: usize) -> c_int {
    // SAFETY: a NUL-terminated string and an open stream.
    unsafe { libc::fputs(s, raw(file)) }
}

extern "win64" fn fputc(c: c_int, file: usize) -> c_int {
    // SAFETY: an open stream.
    unsafe { libc::fputc(c, raw(file)) }
}

extern "win64" fn fgets(buf: *mut c_char, n: c_int, file: usize) -> *mut c_char {
    // SAFETY: the caller's buffer of `n` bytes and an open stream.
    unsafe { libc::fgets(buf, n, raw(file)) }
}

extern "win64" fn fgetws(buf: *mut u16, n: c_int, file: usize) -> *mut u16 {
    let mut line = vec![0u8; (n.max(1) as usize) * 4];
    // SAFETY: a scratch buffer and an open stream.
    if unsafe { libc::fgets(line.as_mut_ptr().cast(), line.len() as c_int, raw(file)) }.is_null() {
        return std::ptr::null_mut();
    }
    let end = line.iter().position(|&b| b == 0).unwrap_or(line.len());
    let u: Vec<u16> = String::from_utf8_lossy(&line[..end]).encode_utf16().take(n.max(1) as usize - 1).collect();
    // SAFETY: the caller's buffer of `n` units.
    unsafe {
        std::ptr::copy_nonoverlapping(u.as_ptr(), buf, u.len());
        buf.add(u.len()).write(0);
    }
    buf
}

/// Flushes the title's stdio streams (before the process ends).
pub fn flush_all() {
    // SAFETY: flushes every open libc stream.
    unsafe { libc::fflush(std::ptr::null_mut()) };
}

extern "win64" fn puts(s: *const c_char) -> c_int {
    let f = raw(std_files()[1]);
    // SAFETY: a NUL-terminated string to the title's stdout.
    unsafe {
        libc::fputs(s, f);
        libc::fputc(c_int::from(b'\n'), f)
    }
}

extern "win64" fn putchar(c: c_int) -> c_int {
    // SAFETY: the title's stdout.
    unsafe { libc::fputc(c, raw(std_files()[1])) }
}

extern "win64" fn fgetc(file: usize) -> c_int {
    // SAFETY: an open stream.
    unsafe { libc::fgetc(raw(file)) }
}

extern "win64" fn ungetc(c: c_int, file: usize) -> c_int {
    // SAFETY: an open stream.
    unsafe { libc::ungetc(c, raw(file)) }
}

extern "win64" fn fseek(file: usize, off: i32, whence: c_int) -> c_int {
    // SAFETY: an open stream.
    unsafe { libc::fseeko(raw(file), libc::off_t::from(off), whence) }
}

extern "win64" fn _fseeki64(file: usize, off: i64, whence: c_int) -> c_int {
    // SAFETY: an open stream.
    unsafe { libc::fseeko(raw(file), off, whence) }
}

extern "win64" fn ftell(file: usize) -> i32 {
    // SAFETY: an open stream.
    unsafe { libc::ftello(raw(file)) as i32 }
}

extern "win64" fn rewind(file: usize) {
    // SAFETY: an open stream.
    unsafe { libc::rewind(raw(file)) }
}

extern "win64" fn fgetpos(file: usize, pos: *mut i64) -> c_int {
    // SAFETY: an open stream; fpos_t is a 64-bit offset on Windows.
    unsafe {
        pos.write_unaligned(libc::ftello(raw(file)));
    }
    0
}

extern "win64" fn fsetpos(file: usize, pos: *const i64) -> c_int {
    // SAFETY: an open stream and the caller's position.
    unsafe { libc::fseeko(raw(file), pos.read_unaligned(), libc::SEEK_SET) }
}

extern "win64" fn setvbuf(file: usize, buf: *mut c_char, mode: c_int, size: usize) -> c_int {
    // Windows _IOFBF 0, _IOLBF 64, _IONBF 4.
    let m = match mode {
        4 => libc::_IONBF,
        64 => libc::_IOLBF,
        _ => libc::_IOFBF,
    };
    // SAFETY: an open stream and the caller's optional buffer.
    unsafe { libc::setvbuf(raw(file), buf, m, size) }
}

extern "win64" fn _lock_file(file: usize) {
    // SAFETY: an open stream.
    unsafe { flockfile(raw(file)) }
}

extern "win64" fn _unlock_file(file: usize) {
    // SAFETY: an open stream.
    unsafe { funlockfile(raw(file)) }
}

fn ok_or_errno(r: std::io::Result<()>) -> c_int {
    match r {
        Ok(()) => 0,
        Err(e) => {
            set_errno(e.raw_os_error().unwrap_or(2));
            -1
        }
    }
}

extern "win64" fn remove(p: *const u8) -> c_int {
    // SAFETY: a NUL-terminated path.
    ok_or_errno(std::fs::remove_file(host_path(&unsafe { cstr(p) })))
}

extern "win64" fn _wremove(p: *const u16) -> c_int {
    // SAFETY: a NUL-terminated UTF-16 path.
    ok_or_errno(std::fs::remove_file(host_path(&unsafe { wstr(p) })))
}

extern "win64" fn _wrename(a: *const u16, b: *const u16) -> c_int {
    // SAFETY: NUL-terminated UTF-16 paths.
    ok_or_errno(std::fs::rename(host_path(&unsafe { wstr(a) }), host_path(&unsafe { wstr(b) })))
}

extern "win64" fn _wrmdir(p: *const u16) -> c_int {
    // SAFETY: a NUL-terminated UTF-16 path.
    ok_or_errno(std::fs::remove_dir(host_path(&unsafe { wstr(p) })))
}

extern "win64" fn _wchdir(_p: *const u16) -> c_int {
    0
}

extern "win64" fn _wgetcwd(buf: *mut u16, n: c_int) -> *mut u16 {
    let s: Vec<u16> = "G:\\\0".encode_utf16().collect();
    let b = if buf.is_null() {
        // SAFETY: a fresh buffer the caller frees.
        unsafe { libc::malloc(s.len() * 2) as *mut u16 }
    } else if (n as usize) < s.len() {
        return std::ptr::null_mut();
    } else {
        buf
    };
    // SAFETY: `b` holds the path and terminator.
    unsafe { std::ptr::copy_nonoverlapping(s.as_ptr(), b, s.len()) };
    b
}

extern "win64" fn _wstat64(p: *const u16, out: *mut u8) -> c_int {
    // SAFETY: a NUL-terminated UTF-16 path.
    let path = host_path(&unsafe { wstr(p) });
    let Ok(md) = std::fs::metadata(&path) else {
        set_errno(2);
        return -1;
    };
    use std::os::unix::fs::MetadataExt;
    let mode: u16 = if md.is_dir() { 0x4000 | 0o755 } else { 0x8000 | 0o644 };
    // struct _stat64: dev u32, ino u16, mode u16, nlink i16, uid i16, gid i16, pad, rdev u32, pad,
    // size i64, atime i64, mtime i64, ctime i64 (56 bytes).
    // SAFETY: the caller's 56-byte structure.
    unsafe {
        std::ptr::write_bytes(out, 0, 56);
        (out.add(6) as *mut u16).write_unaligned(mode);
        (out.add(8) as *mut i16).write_unaligned(1);
        (out.add(24) as *mut i64).write_unaligned(md.len() as i64);
        (out.add(32) as *mut i64).write_unaligned(md.atime());
        (out.add(40) as *mut i64).write_unaligned(md.mtime());
        (out.add(48) as *mut i64).write_unaligned(md.ctime());
    }
    0
}

// ---- more stdio ----

extern "win64" fn _get_stream_buffer_pointers(file: usize, base: *mut *mut *mut c_char, ptr: *mut *mut *mut c_char, cnt: *mut *mut c_int) -> c_int {
    if file == 0 {
        return EINVAL;
    }
    // SAFETY: a File made by this module; the caller's optional out pointers.
    unsafe {
        let f = &mut *(file as *mut File);
        if !base.is_null() {
            base.write_unaligned(&raw mut f.base);
        }
        if !ptr.is_null() {
            ptr.write_unaligned(&raw mut f.ptr);
        }
        if !cnt.is_null() {
            cnt.write_unaligned(&raw mut f.cnt);
        }
    }
    0
}

extern "win64" fn _ftelli64(file: usize) -> i64 {
    // SAFETY: an open stream.
    unsafe { libc::ftello(raw(file)) }
}

extern "win64" fn ferror(file: usize) -> c_int {
    // SAFETY: an open stream.
    unsafe { libc::ferror(raw(file)) }
}

extern "win64" fn fgetwc(file: usize) -> u16 {
    // UTF-8 on the host side: one byte per call for ASCII text.
    // SAFETY: an open stream.
    let c = unsafe { libc::fgetc(raw(file)) };
    if c < 0 { 0xffff } else { c as u16 }
}

extern "win64" fn fputwc(c: u16, file: usize) -> u16 {
    let s = String::from_utf16_lossy(&[c]);
    file_write(file, s.as_bytes());
    c
}

extern "win64" fn ungetwc(c: u16, file: usize) -> u16 {
    if c < 128 {
        // SAFETY: an open stream.
        unsafe { libc::ungetc(c_int::from(c), raw(file)) };
    }
    c
}

extern "win64" fn strerror(e: c_int) -> *const c_char {
    // SAFETY: libc's message table (static strings).
    unsafe { libc::strerror(e) }
}

extern "win64" fn _isnan(x: f64) -> c_int {
    c_int::from(x.is_nan())
}

extern "win64" fn _wtoi(s: *const u16) -> c_int {
    let t = String::from_utf16_lossy(wslice(s));
    let t = t.trim_start();
    let end = t.char_indices().find(|&(i, c)| !(c.is_ascii_digit() || (i == 0 && (c == '-' || c == '+')))).map_or(t.len(), |(i, _)| i);
    t[..end].parse().unwrap_or(0)
}

extern "win64" fn wcstoull(s: *const u16, end: *mut *mut u16, base: c_int) -> u64 {
    let units = wslice(s);
    let text = String::from_utf16_lossy(units);
    let ws = text.len() - text.trim_start().len();
    let body = &text[ws..];
    let (radix, skip) = match base {
        0 if body.starts_with("0x") || body.starts_with("0X") => (16, 2),
        0 if body.starts_with('0') && body.len() > 1 => (8, 1),
        0 => (10, 0),
        16 if body.starts_with("0x") || body.starts_with("0X") => (16, 2),
        b => (b as u32, 0),
    };
    let digits: String = body[skip..].chars().take_while(|c| c.is_digit(radix)).collect();
    if !end.is_null() {
        let used = if digits.is_empty() { 0 } else { ws + skip + digits.len() };
        // SAFETY: the caller's optional end pointer, into the same string.
        unsafe { end.write_unaligned(s.add(used) as *mut u16) };
    }
    u64::from_str_radix(&digits, radix).unwrap_or(if digits.is_empty() { 0 } else { u64::MAX })
}

extern "win64" fn wcstok_s(s: *mut u16, delim: *const u16, ctx: *mut *mut u16) -> *mut u16 {
    let d = wslice(delim).to_vec();
    // SAFETY: the caller's string (or the saved context) and its context pointer.
    unsafe {
        let mut p = if s.is_null() { ctx.read_unaligned() } else { s };
        if p.is_null() {
            return std::ptr::null_mut();
        }
        while *p != 0 && d.contains(&*p) {
            p = p.add(1);
        }
        if *p == 0 {
            ctx.write_unaligned(p);
            return std::ptr::null_mut();
        }
        let start = p;
        while *p != 0 && !d.contains(&*p) {
            p = p.add(1);
        }
        if *p != 0 {
            *p = 0;
            p = p.add(1);
        }
        ctx.write_unaligned(p);
        start
    }
}

extern "win64" fn wcstombs(dst: *mut u8, src: *const u16, n: usize) -> usize {
    let s = String::from_utf16_lossy(wslice(src));
    let b = s.as_bytes();
    if dst.is_null() {
        return b.len();
    }
    let k = b.len().min(n);
    // SAFETY: at most `n` bytes into the caller's buffer.
    unsafe {
        std::ptr::copy_nonoverlapping(b.as_ptr(), dst, k);
        if k < n {
            dst.add(k).write(0);
        }
    }
    k
}

extern "win64" fn _crt_at_quick_exit(_f: usize) -> c_int {
    0
}

extern "win64" fn _invoke_watson(_e: usize, _f: usize, _file: usize, _line: u32, _r: usize) -> ! {
    fail("_invoke_watson (a fatal CRT check)")
}

extern "win64" fn _wassert(msg: *const u16, file: *const u16, line: u32) -> ! {
    // SAFETY: NUL-terminated UTF-16 strings.
    let (m, f) = unsafe { (wstr(msg), wstr(file)) };
    eprintln!("calvados: assertion failed in the title: {m} ({f}:{line})");
    std::process::exit(5)
}

// ---- locale time names (the "C" locale), for msvcp140's <locale> ----

const DAYS: [(&str, &str); 7] = [
    ("Sun", "Sunday"), ("Mon", "Monday"), ("Tue", "Tuesday"), ("Wed", "Wednesday"),
    ("Thu", "Thursday"), ("Fri", "Friday"), ("Sat", "Saturday"),
];
const MONTHS: [(&str, &str); 12] = [
    ("Jan", "January"), ("Feb", "February"), ("Mar", "March"), ("Apr", "April"), ("May", "May"),
    ("Jun", "June"), ("Jul", "July"), ("Aug", "August"), ("Sep", "September"), ("Oct", "October"),
    ("Nov", "November"), ("Dec", "December"),
];

fn names_string(list: &[(&str, &str)]) -> String {
    list.iter().map(|(a, f)| format!(":{a}:{f}")).collect()
}

fn malloc_cstr(s: &str) -> *mut c_char {
    // SAFETY: a fresh block the caller frees.
    unsafe {
        let p = libc::malloc(s.len() + 1) as *mut c_char;
        std::ptr::copy_nonoverlapping(s.as_ptr().cast(), p, s.len());
        p.add(s.len()).write(0);
        p
    }
}

fn malloc_wstr(s: &str) -> *mut u16 {
    let u: Vec<u16> = s.encode_utf16().collect();
    // SAFETY: a fresh block the caller frees.
    unsafe {
        let p = libc::malloc((u.len() + 1) * 2) as *mut u16;
        std::ptr::copy_nonoverlapping(u.as_ptr(), p, u.len());
        p.add(u.len()).write(0);
        p
    }
}

extern "win64" fn _Getdays() -> *mut c_char {
    malloc_cstr(&names_string(&DAYS))
}

extern "win64" fn _Getmonths() -> *mut c_char {
    malloc_cstr(&names_string(&MONTHS))
}

extern "win64" fn _W_Getdays() -> *mut u16 {
    malloc_wstr(&names_string(&DAYS))
}

extern "win64" fn _W_Getmonths() -> *mut u16 {
    malloc_wstr(&names_string(&MONTHS))
}

/// `__crt_lc_time_data` for the "C" locale (malloc'd; the caller frees it).
fn time_data() -> *mut u8 {
    let mut narrow: Vec<*mut c_char> = Vec::new();
    let mut wide: Vec<*mut u16> = Vec::new();
    let mut add = |s: &str| {
        narrow.push(malloc_cstr(s));
        wide.push(malloc_wstr(s));
    };
    for (a, _) in DAYS {
        add(a);
    }
    for (_, f) in DAYS {
        add(f);
    }
    for (a, _) in MONTHS {
        add(a);
    }
    for (_, f) in MONTHS {
        add(f);
    }
    for s in ["AM", "PM", "MM/dd/yy", "dddd, MMMM dd, yyyy", "HH:mm:ss"] {
        add(s);
    }
    // 43 narrow pointers, ww_caltype + refcount, 43 wide pointers, the locale name.
    let size = 43 * 8 + 8 + 43 * 8 + 8;
    // SAFETY: a fresh zeroed block laid out as above.
    unsafe {
        let p = libc::calloc(1, size) as *mut u8;
        for (i, s) in narrow.iter().enumerate() {
            (p.add(i * 8) as *mut *mut c_char).write_unaligned(*s);
        }
        (p.add(43 * 8) as *mut c_int).write_unaligned(1);
        (p.add(43 * 8 + 4) as *mut c_int).write_unaligned(1);
        for (i, s) in wide.iter().enumerate() {
            (p.add(43 * 8 + 8 + i * 8) as *mut *mut u16).write_unaligned(*s);
        }
        (p.add(43 * 16 + 8) as *mut *mut u16).write_unaligned(malloc_wstr(""));
        p
    }
}

extern "win64" fn _Gettnames() -> *mut u8 {
    time_data()
}

extern "win64" fn _W_Gettnames() -> *mut u8 {
    time_data()
}

extern "win64" fn _Strftime(buf: *mut c_char, max: usize, fmt: *const c_char, w: *const WinTm, _lc: usize) -> usize {
    strftime(buf, max, fmt, w)
}

extern "win64" fn _Wcsftime(buf: *mut u16, max: usize, fmt: *const u16, w: *const WinTm, _lc: usize) -> usize {
    let f = std::ffi::CString::new(String::from_utf16_lossy(wslice(fmt))).unwrap_or_default();
    let mut tmp = vec![0u8; max.max(1) * 4];
    let n = strftime(tmp.as_mut_ptr().cast(), tmp.len(), f.as_ptr(), w);
    let s = String::from_utf8_lossy(&tmp[..n]);
    let u: Vec<u16> = s.encode_utf16().collect();
    if u.len() >= max {
        return 0;
    }
    // SAFETY: the caller's buffer of `max` units.
    unsafe {
        std::ptr::copy_nonoverlapping(u.as_ptr(), buf, u.len());
        buf.add(u.len()).write(0);
    }
    u.len()
}
