//! Smaller Windows services: processor topology, affinity, ETW, COM, the
//! registry, date/time formatting, thread-pool timers, named pipes,
//! exception reporting and a placeholder window until the Metal window
//! (milestone 5) exists.
#![allow(non_snake_case)]

use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

use super::{Bool, FALSE, Handle, TRUE, cstr, wstr};
use crate::exports;
use crate::thread::set_last_error;

pub fn exports() -> Vec<super::Export> {
    exports![
        GetCurrentThread, LoadLibraryA, OutputDebugStringW, GlobalFree, DisableThreadLibraryCalls,
        GetLogicalProcessorInformation, SetThreadAffinityMask, SetThreadIdealProcessorEx,
        EventRegister, EventUnregister, EventSetInformation, EventWriteTransfer,
        CoCreateInstance, PropVariantClear, StringFromGUID2,
        RegOpenKeyW, RegOpenKeyExW, RegQueryValueExW, RegCloseKey,
        GetDateFormatEx, GetTimeFormatEx, CallbackMayRunLong, DisassociateCurrentThreadFromCallback,
        CreateThreadpoolTimer, SetThreadpoolTimer, CloseThreadpoolTimer, WaitForThreadpoolTimerCallbacks,
        WaitForThreadpoolWorkCallbacks, SetNamedPipeHandleState, WaitNamedPipeW,
        AddVectoredExceptionHandler, RemoveVectoredExceptionHandler, RaiseException,
        RegisterClassExA, CreateWindowExA, DefWindowProcA, ShowWindow, PeekMessageA, DispatchMessageA,
        TranslateMessage,
    ]
}

extern "win64" fn GetCurrentThread() -> Handle {
    super::kernel::CURRENT_THREAD
}

extern "win64" fn LoadLibraryA(name: *const u8) -> Handle {
    // SAFETY: a NUL-terminated name.
    super::kernel::load_library_by_name(unsafe { cstr(name) })
}

extern "win64" fn OutputDebugStringW(s: *const u16) {
    // SAFETY: a NUL-terminated UTF-16 string.
    let text = unsafe { wstr(s) };
    eprintln!("[title] {}", text.trim_end());
}

extern "win64" fn GlobalFree(p: usize) -> usize {
    if p != 0 {
        // SAFETY: host-made global blocks are malloc'd.
        unsafe { libc::free(p as *mut libc::c_void) };
    }
    0
}

extern "win64" fn DisableThreadLibraryCalls(_m: Handle) -> Bool {
    TRUE
}

extern "win64" fn GetLogicalProcessorInformation(buf: *mut u8, len: *mut u32) -> Bool {
    // One SYSTEM_LOGICAL_PROCESSOR_INFORMATION (32 bytes) per logical processor, as a core of its own.
    let n = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(8).min(64);
    let need = (n * 32) as u32;
    // SAFETY: the caller's length.
    let have = unsafe { len.read_unaligned() };
    // SAFETY: the caller's length.
    unsafe { len.write_unaligned(need) };
    if buf.is_null() || have < need {
        set_last_error(122);
        return FALSE;
    }
    for i in 0..n {
        // SAFETY: entry `i` of the caller's buffer.
        unsafe {
            let e = buf.add(i * 32);
            std::ptr::write_bytes(e, 0, 32);
            (e as *mut u64).write_unaligned(1u64 << i);
            (e.add(8) as *mut u32).write_unaligned(0); // RelationProcessorCore
        }
    }
    TRUE
}

extern "win64" fn SetThreadAffinityMask(_h: Handle, _mask: usize) -> usize {
    usize::MAX >> (64 - std::thread::available_parallelism().map(|n| n.get()).unwrap_or(8).min(63))
}

extern "win64" fn SetThreadIdealProcessorEx(_h: Handle, _ideal: usize, _prev: usize) -> Bool {
    TRUE
}

// ETW tracing: registered and ignored.
extern "win64" fn EventRegister(_guid: usize, _cb: usize, _ctx: usize, out: *mut u64) -> u32 {
    if !out.is_null() {
        // SAFETY: the caller's REGHANDLE out pointer.
        unsafe { out.write_unaligned(1) };
    }
    0
}

extern "win64" fn EventUnregister(_h: u64) -> u32 {
    0
}

extern "win64" fn EventSetInformation(_h: u64, _class: u32, _info: usize, _len: u32) -> u32 {
    0
}

extern "win64" fn EventWriteTransfer(_h: u64, _desc: usize, _a: usize, _r: usize, _n: u32, _data: usize) -> u32 {
    0
}

// COM: no classes are registered.
extern "win64" fn CoCreateInstance(_clsid: usize, _outer: usize, _ctx: u32, _iid: usize, out: *mut usize) -> i32 {
    if !out.is_null() {
        // SAFETY: the caller's out pointer.
        unsafe { out.write_unaligned(0) };
    }
    0x8004_0154u32 as i32 // REGDB_E_CLASSNOTREG
}

extern "win64" fn PropVariantClear(v: *mut u8) -> i32 {
    // SAFETY: the caller's 24-byte PROPVARIANT.
    unsafe { std::ptr::write_bytes(v, 0, 24) };
    0
}

extern "win64" fn StringFromGUID2(g: *const u8, buf: *mut u16, cch: i32) -> i32 {
    // SAFETY: the caller's 16-byte GUID.
    let b = unsafe { std::slice::from_raw_parts(g, 16) };
    let s = format!(
        "{{{:08X}-{:04X}-{:04X}-{:02X}{:02X}-{:02X}{:02X}{:02X}{:02X}{:02X}{:02X}}}",
        u32::from_le_bytes([b[0], b[1], b[2], b[3]]),
        u16::from_le_bytes([b[4], b[5]]),
        u16::from_le_bytes([b[6], b[7]]),
        b[8], b[9], b[10], b[11], b[12], b[13], b[14], b[15]
    );
    let mut u: Vec<u16> = s.encode_utf16().collect();
    u.push(0);
    if (cch as usize) < u.len() {
        return 0;
    }
    // SAFETY: the caller's buffer of `cch` units.
    unsafe { std::ptr::copy_nonoverlapping(u.as_ptr(), buf, u.len()) };
    u.len() as i32
}

// The registry: empty (the console has none).
const ERROR_FILE_NOT_FOUND: i32 = 2;

extern "win64" fn RegOpenKeyW(_k: usize, _sub: *const u16, out: *mut usize) -> i32 {
    // SAFETY: the caller's out pointer.
    unsafe { out.write_unaligned(0) };
    ERROR_FILE_NOT_FOUND
}

extern "win64" fn RegOpenKeyExW(_k: usize, _sub: *const u16, _o: u32, _s: u32, out: *mut usize) -> i32 {
    // SAFETY: the caller's out pointer.
    unsafe { out.write_unaligned(0) };
    ERROR_FILE_NOT_FOUND
}

extern "win64" fn RegQueryValueExW(_k: usize, _v: *const u16, _r: usize, _t: usize, _d: usize, _n: usize) -> i32 {
    ERROR_FILE_NOT_FOUND
}

extern "win64" fn RegCloseKey(_k: usize) -> i32 {
    0
}

fn now_parts() -> (u16, u16, u16, u16, u16, u16) {
    // SAFETY: plain local time query.
    unsafe {
        let t = libc::time(std::ptr::null_mut());
        let mut tm: libc::tm = std::mem::zeroed();
        libc::localtime_r(&t, &mut tm);
        (
            (tm.tm_year + 1900) as u16,
            (tm.tm_mon + 1) as u16,
            tm.tm_mday as u16,
            tm.tm_hour as u16,
            tm.tm_min as u16,
            tm.tm_sec as u16,
        )
    }
}

fn st_parts(st: *const u16) -> (u16, u16, u16, u16, u16, u16) {
    if st.is_null() {
        return now_parts();
    }
    // SAFETY: the caller's SYSTEMTIME (8 WORDs).
    unsafe { (st.read_unaligned(), st.add(1).read_unaligned(), st.add(3).read_unaligned(), st.add(4).read_unaligned(), st.add(5).read_unaligned(), st.add(6).read_unaligned()) }
}

fn emit_w(s: &str, buf: *mut u16, cch: i32) -> i32 {
    let mut u: Vec<u16> = s.encode_utf16().collect();
    u.push(0);
    if cch == 0 {
        return u.len() as i32;
    }
    if (cch as usize) < u.len() {
        set_last_error(122);
        return 0;
    }
    // SAFETY: the caller's buffer of `cch` units.
    unsafe { std::ptr::copy_nonoverlapping(u.as_ptr(), buf, u.len()) };
    u.len() as i32
}

extern "win64" fn GetDateFormatEx(_l: usize, _f: u32, st: *const u16, _fmt: usize, buf: *mut u16, cch: i32, _cal: usize) -> i32 {
    let (y, m, d, ..) = st_parts(st);
    emit_w(&format!("{m}/{d}/{y}"), buf, cch)
}

extern "win64" fn GetTimeFormatEx(_l: usize, _f: u32, st: *const u16, _fmt: usize, buf: *mut u16, cch: i32) -> i32 {
    let (.., h, mi, s) = st_parts(st);
    let (h12, ampm) = match h {
        0 => (12, "AM"),
        1..=11 => (h, "AM"),
        12 => (12, "PM"),
        _ => (h - 12, "PM"),
    };
    emit_w(&format!("{h12}:{mi:02}:{s:02} {ampm}"), buf, cch)
}

extern "win64" fn CallbackMayRunLong(_inst: usize) -> Bool {
    TRUE
}

extern "win64" fn DisassociateCurrentThreadFromCallback(_inst: usize) {}

// ---- thread-pool timers: a title thread per armed timer ----

struct Timer {
    callback: usize,
    context: usize,
    generation: AtomicU64,
}

struct Arm {
    timer: usize,
    generation: u64,
    due_ms: u64,
    period_ms: u32,
}

extern "win64" fn CreateThreadpoolTimer(callback: usize, context: usize, _env: usize) -> usize {
    Box::into_raw(Box::new(Timer { callback, context, generation: AtomicU64::new(0) })) as usize
}

extern "win64" fn timer_main(arm: usize) -> u32 {
    // SAFETY: the Arm boxed by SetThreadpoolTimer.
    let a = unsafe { Box::from_raw(arm as *mut Arm) };
    // SAFETY: a Timer alive until CloseThreadpoolTimer (never freed).
    let t = unsafe { &*(a.timer as *const Timer) };
    std::thread::sleep(std::time::Duration::from_millis(a.due_ms));
    // SAFETY: the title's PTP_TIMER_CALLBACK(instance, context, timer).
    let f: extern "win64" fn(usize, usize, usize) = unsafe { std::mem::transmute(t.callback) };
    loop {
        if t.generation.load(Ordering::Acquire) != a.generation {
            return 0;
        }
        f(0, t.context, a.timer);
        if a.period_ms == 0 {
            return 0;
        }
        std::thread::sleep(std::time::Duration::from_millis(u64::from(a.period_ms)));
    }
}

extern "win64" fn SetThreadpoolTimer(timer: usize, due: *const i64, period_ms: u32, _window: u32) {
    // SAFETY: a Timer made by CreateThreadpoolTimer.
    let t = unsafe { &*(timer as *const Timer) };
    let generation = t.generation.fetch_add(1, Ordering::AcqRel) + 1;
    if due.is_null() {
        return; // cancelled
    }
    // SAFETY: the caller's FILETIME: negative is relative (100 ns), positive absolute.
    let d = unsafe { due.read_unaligned() };
    let due_ms = if d < 0 { (-d / 10_000) as u64 } else { (d as u64).saturating_sub(super::filetime_now()) / 10_000 };
    let arm = Box::into_raw(Box::new(Arm { timer, generation, due_ms, period_ms })) as usize;
    let (h, _) = super::sync::spawn(timer_main as *const () as usize, arm, 0, false);
    super::sync::close(h);
}

extern "win64" fn CloseThreadpoolTimer(timer: usize) {
    // SAFETY: a Timer made by CreateThreadpoolTimer; cancelled, kept alive for running callbacks.
    unsafe { (*(timer as *const Timer)).generation.fetch_add(1, Ordering::AcqRel) };
}

extern "win64" fn WaitForThreadpoolTimerCallbacks(timer: usize, cancel: Bool) {
    if cancel != 0 {
        CloseThreadpoolTimer(timer);
    }
}

extern "win64" fn WaitForThreadpoolWorkCallbacks(_work: usize, _cancel: Bool) {}

extern "win64" fn SetNamedPipeHandleState(_h: Handle, _m: usize, _c: usize, _t: usize) -> Bool {
    FALSE
}

extern "win64" fn WaitNamedPipeW(_name: *const u16, _ms: u32) -> Bool {
    set_last_error(2);
    FALSE
}

// ---- exceptions: handlers are recorded for milestone 3's dispatcher ----

static VECTORED: Mutex<Vec<(usize, usize)>> = Mutex::new(Vec::new());
static NEXT_VEH: AtomicUsize = AtomicUsize::new(0x7e00_0000);

/// The vectored exception handlers, first to run first.
pub fn vectored_handlers() -> Vec<usize> {
    VECTORED.lock().map(|v| v.iter().map(|&(_, f)| f).collect()).unwrap_or_default()
}

extern "win64" fn AddVectoredExceptionHandler(first: u32, handler: usize) -> usize {
    let id = NEXT_VEH.fetch_add(16, Ordering::Relaxed);
    let mut v = VECTORED.lock().unwrap_or_else(|e| e.into_inner());
    if first != 0 { v.insert(0, (id, handler)) } else { v.push((id, handler)) }
    id
}

extern "win64" fn RemoveVectoredExceptionHandler(id: usize) -> u32 {
    let mut v = VECTORED.lock().unwrap_or_else(|e| e.into_inner());
    let before = v.len();
    v.retain(|&(i, _)| i != id);
    u32::from(v.len() != before)
}

/// MSVC's "set thread name" exception: a debugger names the thread; without one, the
/// title's `__try`/`__except` around the raise swallows it and goes on after the call.
const MS_VC_THREAD_NAME: u32 = 0x406D_1388;

extern "win64" fn RaiseException(code: u32, flags: u32, n: u32, args: *const usize) {
    if code == MS_VC_THREAD_NAME && n >= 3 && !args.is_null() {
        // THREADNAME_INFO: type (0x1000), the name, the thread id (-1: the caller), flags.
        // SAFETY: the caller's arguments, `n` words.
        let (kind, name, thread) = unsafe { (*args, *args.add(1), *args.add(2) as u32) };
        if kind == 0x1000 && name != 0 && (thread == u32::MAX || thread == crate::thread::current_thread_id()) {
            // SAFETY: a NUL-terminated name; macOS names only the calling thread.
            let name = unsafe { super::cstr(name as *const u8) };
            if let Ok(c) = std::ffi::CString::new(name.chars().take(63).collect::<String>()) {
                // SAFETY: a NUL-terminated name for the calling thread.
                unsafe { libc::pthread_setname_np(c.as_ptr()) };
            }
        }
        return;
    }
    raise_fatal(code, flags, n, args)
}

/// Any other exception: frame-based dispatch (SEH unwinding) is milestone 3, so it stops.
fn raise_fatal(code: u32, _flags: u32, n: u32, args: *const usize) -> ! {
    super::ucrt::flush_all();
    eprintln!();
    if code == 0xE06D_7363 && n >= 3 && !args.is_null() {
        // An MSVC C++ throw: args[1] is the thrown object, args[2] its ThrowInfo.
        eprintln!("calvados: the title threw a C++ exception (code 0xE06D7363)");
    } else {
        eprintln!("calvados: the title raised exception {code:#010x}");
    }
    eprintln!("           exception dispatch (SEH unwinding) is milestone 3; stopping here.");
    crate::progress::panel(&format!("exception {code:#010x} (no dispatcher yet)"));
    std::process::exit(6)
}

// ---- window: a placeholder until the Metal window (milestone 5) ----

extern "win64" fn RegisterClassExA(_wc: usize) -> u16 {
    0xc001
}

static WINDOW: AtomicUsize = AtomicUsize::new(0x0001_0000);

extern "win64" fn CreateWindowExA(
    _ex: u32,
    _class: usize,
    name: *const u8,
    _style: u32,
    _x: i32,
    _y: i32,
    w: i32,
    h: i32,
    _parent: usize,
    _menu: usize,
    _inst: usize,
    _param: usize,
) -> Handle {
    // SAFETY: an optional NUL-terminated window name.
    let title = if name.is_null() { String::new() } else { unsafe { cstr(name) } };
    let hwnd = WINDOW.fetch_add(0x10, Ordering::Relaxed);
    crate::gpu::create_window(hwnd, w, h);
    eprintln!(
        "calvados: the title made its window \"{title}\" ({w}x{h}): opened as \"{}\"",
        crate::gpu::WINDOW_TITLE
    );
    hwnd
}

extern "win64" fn DefWindowProcA(_h: Handle, _m: u32, _w: usize, _l: isize) -> isize {
    0
}

extern "win64" fn ShowWindow(_h: Handle, _cmd: i32) -> Bool {
    TRUE
}

extern "win64" fn PeekMessageA(_msg: usize, _h: Handle, _min: u32, _max: u32, _remove: u32) -> Bool {
    FALSE
}

extern "win64" fn DispatchMessageA(_msg: usize) -> isize {
    0
}

extern "win64" fn TranslateMessage(_msg: usize) -> Bool {
    FALSE
}
