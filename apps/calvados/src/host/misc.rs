//! Smaller Windows services: processor topology, affinity, ETW, COM, the
//! registry, date/time formatting, thread-pool timers, named pipes,
//! exception reporting and a placeholder window until the Metal window
//! (milestone 5) exists.
#![allow(non_snake_case)]

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};

use super::{Bool, FALSE, Handle, TRUE, cstr, wstr};
use crate::exports;
use crate::thread::set_last_error;

pub fn exports() -> Vec<super::Export> {
    exports![
        GetCurrentThread, LoadLibraryA, OutputDebugStringW, GlobalFree, DisableThreadLibraryCalls,
        GetLogicalProcessorInformation, SetThreadAffinityMask, SetThreadIdealProcessorEx,
        EventRegister, EventUnregister, EventSetInformation, EventWriteTransfer,
        CoCreateInstance, PropVariantClear, StringFromGUID2,
        GetDateFormatEx, GetTimeFormatEx, CallbackMayRunLong, DisassociateCurrentThreadFromCallback,
        CreateThreadpoolTimer, SetThreadpoolTimer, CloseThreadpoolTimer, WaitForThreadpoolTimerCallbacks,
        WaitForThreadpoolWorkCallbacks, SetNamedPipeHandleState, WaitNamedPipeW,
        AddVectoredExceptionHandler, RemoveVectoredExceptionHandler,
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

// COM: WASAPI (`MMDeviceEnumerator`) is backed by CoreAudio; unknown classes return REGDB_E_CLASSNOTREG.
extern "win64" fn CoCreateInstance(clsid: *const u8, _outer: usize, _ctx: u32, iid: *const u8, out: *mut usize) -> i32 {
    if let Some(hr) = super::wasapi::co_create_instance(clsid, iid, out) {
        return hr;
    }
    if !out.is_null() {
        // SAFETY: the caller's out pointer.
        unsafe { out.write_unaligned(0) };
    }
    0x8004_0154u32 as i32 // REGDB_E_CLASSNOTREG
}

extern "win64" fn PropVariantClear(v: *mut u8) -> i32 {
    if v.is_null() {
        return 0;
    }
    // SAFETY: the caller's 24-byte PROPVARIANT:
    // vt at +0; VT_UNKNOWN=13 (IUnknown* at +8), VT_LPWSTR=31 (pwszVal at +8),
    // VT_CLSID=72 (puuid at +8), VT_BLOB=65 (pBlobData at +16), VT_VECTOR|VT_UI1=0x1011 (pElems at +16).
    unsafe {
        let vt = (v as *const u16).read_unaligned();
        match vt {
            13 => {
                let unk = (v.add(8) as *const usize).read_unaligned();
                if unk != 0 {
                    let vtbl = *(unk as *const *const usize);
                    let release: extern "win64" fn(usize) -> u32 = std::mem::transmute(*vtbl.add(2));
                    release(unk);
                }
            }
            31 | 72 => {
                let ptr = (v.add(8) as *const usize).read_unaligned();
                if ptr != 0 {
                    libc::free(ptr as *mut libc::c_void);
                }
            }
            65 | 0x1011 => {
                let ptr = (v.add(16) as *const usize).read_unaligned();
                if ptr != 0 {
                    libc::free(ptr as *mut libc::c_void);
                }
            }
            _ => {}
        }
        std::ptr::write_bytes(v, 0, 24);
    }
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

// Registry calls (`RegOpenKeyW`, `RegOpenKeyExW`, `RegQueryValueExW`, `RegCloseKey`) live in
// `super::xsystem`, which answers the OEM `ConsoleMode` key titles read for the device type.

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
static HAS_VECTORED: AtomicBool = AtomicBool::new(false);
static NEXT_VEH: AtomicUsize = AtomicUsize::new(0x7e00_0000);

/// Async-signal-safe check for whether any vectored exception handler is registered.
pub fn has_vectored_handlers() -> bool {
    HAS_VECTORED.load(Ordering::Acquire)
}

/// The vectored exception handlers, first to run first.
pub fn vectored_handlers() -> Vec<usize> {
    VECTORED.lock().map(|v| v.iter().map(|&(_, f)| f).collect()).unwrap_or_default()
}

extern "win64" fn AddVectoredExceptionHandler(first: u32, handler: usize) -> usize {
    let id = NEXT_VEH.fetch_add(16, Ordering::Relaxed);
    let mut v = VECTORED.lock().unwrap_or_else(|e| e.into_inner());
    if first != 0 { v.insert(0, (id, handler)) } else { v.push((id, handler)) }
    HAS_VECTORED.store(true, Ordering::Release);
    id
}

extern "win64" fn RemoveVectoredExceptionHandler(id: usize) -> u32 {
    let mut v = VECTORED.lock().unwrap_or_else(|e| e.into_inner());
    let before = v.len();
    v.retain(|&(i, _)| i != id);
    HAS_VECTORED.store(!v.is_empty(), Ordering::Release);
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
pub(crate) fn raise_fatal(code: u32, _flags: u32, n: u32, args: *const usize) -> ! {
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

// ---- window: the title's window classes, its window and its message queue ----
//
// The title's window is a Calvados window (`crate::gpu`). Its class's window procedure is
// kept; the queue holds what the system tells the window (its close, `WM_CLOSE`), and what
// `TranslateMessage` adds; `DispatchMessageA` calls the procedure. Keyboard and pads reach
// the title through GameInput, as on the console, not as window messages.

const WM_DESTROY: u32 = 0x0002;
const WM_CLOSE: u32 = 0x0010;
const WM_NCCREATE: u32 = 0x0081;
const WM_KEYDOWN: u32 = 0x0100;
const WM_CHAR: u32 = 0x0102;
const WM_SYSKEYDOWN: u32 = 0x0104;
const PM_REMOVE: u32 = 1;

#[derive(Clone, Copy)]
struct Msg {
    hwnd: usize,
    message: u32,
    wparam: usize,
    lparam: isize,
    time: u32,
}

/// Registered classes: (atom, name, window procedure).
static CLASSES: Mutex<Vec<(u16, String, usize)>> = Mutex::new(Vec::new());
/// Windows made: (window, its procedure).
static PROCS: Mutex<Vec<(Handle, usize)>> = Mutex::new(Vec::new());
static QUEUE: Mutex<std::collections::VecDeque<Msg>> = Mutex::new(std::collections::VecDeque::new());
static NEXT_ATOM: AtomicUsize = AtomicUsize::new(0xc001);
/// Whether the title reads its queue (it has called `PeekMessageA`).
static PUMPED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn tick() -> u32 {
    static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    START.get_or_init(std::time::Instant::now).elapsed().as_millis() as u32
}

fn post(hwnd: Handle, message: u32, wparam: usize, lparam: isize) {
    QUEUE.lock().unwrap_or_else(|e| e.into_inner()).push_back(Msg { hwnd, message, wparam, lparam, time: tick() });
}

fn procedure(hwnd: Handle) -> usize {
    PROCS.lock().unwrap_or_else(|e| e.into_inner()).iter().find(|p| p.0 == hwnd).map_or(0, |p| p.1)
}

fn call_procedure(hwnd: Handle, message: u32, wparam: usize, lparam: isize) -> isize {
    match procedure(hwnd) {
        0 => DefWindowProcA(hwnd, message, wparam, lparam),
        f => {
            // SAFETY: the title's WNDPROC (Microsoft x64).
            let f: extern "win64" fn(Handle, u32, usize, isize) -> isize = unsafe { std::mem::transmute(f) };
            f(hwnd, message, wparam, lparam)
        }
    }
}

/// The user closed the title's window: `WM_CLOSE` queued for the title, if it reads its
/// queue and its window has a procedure (`crate::gpu::on_close_request`).
pub fn close_requested() -> bool {
    if !PUMPED.load(Ordering::Acquire) {
        return false;
    }
    let Some(&(hwnd, _)) = PROCS.lock().unwrap_or_else(|e| e.into_inner()).first() else { return false };
    post(hwnd, WM_CLOSE, 0, 0);
    true
}

/// `RegisterClassExA(WNDCLASSEXA*)`: the class's atom.
extern "win64" fn RegisterClassExA(wc: *const u8) -> u16 {
    if wc.is_null() {
        return 0;
    }
    // SAFETY: the caller's WNDCLASSEXA: lpfnWndProc at +8, lpszClassName at +0x40.
    let (proc_, name) = unsafe { ((wc.add(8) as *const usize).read_unaligned(), (wc.add(0x40) as *const usize).read_unaligned()) };
    // SAFETY: a NUL-terminated class name (or an atom).
    let name = if name >= 0x10000 { unsafe { cstr(name as *const u8) } } else { format!("#{name}") };
    let atom = NEXT_ATOM.fetch_add(1, Ordering::Relaxed) as u16;
    CLASSES.lock().unwrap_or_else(|e| e.into_inner()).push((atom, name, proc_));
    crate::gpu::on_close_request(close_requested);
    atom
}

static WINDOW: AtomicUsize = AtomicUsize::new(0x0001_0000);

extern "win64" fn CreateWindowExA(
    _ex: u32,
    class: usize,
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
    // The class: by atom, or by name.
    let proc_ = {
        let classes = CLASSES.lock().unwrap_or_else(|e| e.into_inner());
        let found = if class < 0x10000 {
            classes.iter().find(|c| usize::from(c.0) == class)
        } else {
            // SAFETY: a NUL-terminated class name.
            let n = unsafe { cstr(class as *const u8) };
            classes.iter().find(|c| c.1.eq_ignore_ascii_case(&n))
        };
        found.map_or(0, |c| c.2)
    };
    PROCS.lock().unwrap_or_else(|e| e.into_inner()).push((hwnd, proc_));
    crate::gpu::create_window(hwnd, w, h);
    eprintln!(
        "calvados: the title made its window \"{title}\" ({w}x{h}): opened as \"{}\"",
        crate::gpu::WINDOW_TITLE
    );
    hwnd
}

/// The default handling: a close destroys the window (`WM_DESTROY` to its procedure).
extern "win64" fn DefWindowProcA(h: Handle, m: u32, _w: usize, _l: isize) -> isize {
    match m {
        WM_NCCREATE => 1,
        WM_CLOSE => {
            if procedure(h) != 0 {
                call_procedure(h, WM_DESTROY, 0, 0);
            }
            0
        }
        _ => 0,
    }
}

/// `ShowWindow(hwnd, cmd)`: SW_HIDE (0) hides the window, any other command shows it;
/// whether it was visible.
extern "win64" fn ShowWindow(h: Handle, cmd: i32) -> Bool {
    if crate::gpu::show_window(h, cmd != 0) { TRUE } else { FALSE }
}

/// `PeekMessageA(msg, hwnd, min, max, remove)`: the first queued message for `hwnd` (0: any)
/// in `[min, max]` (both 0: any), taken off the queue with PM_REMOVE.
extern "win64" fn PeekMessageA(msg: *mut u8, h: Handle, min: u32, max: u32, remove: u32) -> Bool {
    PUMPED.store(true, Ordering::Release);
    let mut q = QUEUE.lock().unwrap_or_else(|e| e.into_inner());
    let fits = |m: &Msg| (h == 0 || m.hwnd == h) && ((min == 0 && max == 0) || (min..=max).contains(&m.message));
    let Some(i) = q.iter().position(fits) else { return FALSE };
    let m = if remove & PM_REMOVE != 0 { q.remove(i).expect("found") } else { q[i] };
    drop(q);
    if !msg.is_null() {
        // SAFETY: the caller's MSG (0x30 bytes): hwnd, message, wParam, lParam, time, pt.
        unsafe {
            std::ptr::write_bytes(msg, 0, 0x30);
            (msg as *mut usize).write_unaligned(m.hwnd);
            (msg.add(8) as *mut u32).write_unaligned(m.message);
            (msg.add(0x10) as *mut usize).write_unaligned(m.wparam);
            (msg.add(0x18) as *mut isize).write_unaligned(m.lparam);
            (msg.add(0x20) as *mut u32).write_unaligned(m.time);
        }
    }
    TRUE
}

/// `DispatchMessageA(msg)`: the message to its window's procedure; what it returns.
extern "win64" fn DispatchMessageA(msg: *const u8) -> isize {
    if msg.is_null() {
        return 0;
    }
    // SAFETY: the caller's MSG.
    let (h, m, w, l) = unsafe {
        (
            (msg as *const usize).read_unaligned(),
            (msg.add(8) as *const u32).read_unaligned(),
            (msg.add(0x10) as *const usize).read_unaligned(),
            (msg.add(0x18) as *const isize).read_unaligned(),
        )
    };
    call_procedure(h, m, w, l)
}

/// `TranslateMessage(msg)`: a key-down of a character key queues its `WM_CHAR` (US layout);
/// TRUE for any key-down.
extern "win64" fn TranslateMessage(msg: *const u8) -> Bool {
    if msg.is_null() {
        return FALSE;
    }
    // SAFETY: the caller's MSG.
    let (h, m, vk, l) = unsafe {
        (
            (msg as *const usize).read_unaligned(),
            (msg.add(8) as *const u32).read_unaligned(),
            (msg.add(0x10) as *const usize).read_unaligned(),
            (msg.add(0x18) as *const isize).read_unaligned(),
        )
    };
    if m != WM_KEYDOWN && m != WM_SYSKEYDOWN {
        return FALSE;
    }
    let ch = match vk {
        0x30..=0x39 => Some(vk),               // digits
        0x41..=0x5a => Some(vk + 0x20),        // letters, lower case
        0x20 | 0x0d | 0x08 | 0x09 | 0x1b => Some(vk), // space, enter, backspace, tab, escape
        _ => None,
    };
    if let Some(c) = ch {
        post(h, WM_CHAR, c, l);
    }
    TRUE
}
