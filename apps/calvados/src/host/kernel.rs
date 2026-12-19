//! Kernel basics: time, process and thread identity, errors, debugging, the
//! loader API, fiber-local storage, interlocked lists, COM and random numbers.
#![allow(non_snake_case)]

use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use super::{Bool, FALSE, Handle, TRUE, cstr, filetime_now, unix_to_filetime, wstr};
use crate::exports;
use crate::thread;

pub fn exports() -> Vec<super::Export> {
    exports![
        GetSystemTimeAsFileTime, GetSystemTimePreciseAsFileTime, GetSystemTime, GetLocalTime,
        FileTimeToSystemTime, SystemTimeToFileTime, FileTimeToLocalFileTime, LocalFileTimeToFileTime,
        QueryPerformanceCounter, QueryPerformanceFrequency, GetTickCount64,
        GetCurrentProcess, GetCurrentProcessId, GetCurrentThreadId, GetProcessId, GetCurrentThreadStackLimits,
        GetLastError, SetLastError, IsProcessorFeaturePresent, IsDebuggerPresent, OutputDebugStringA,
        SetUnhandledExceptionFilter, UnhandledExceptionFilter, GetStartupInfoW, GetCommandLineA,
        TerminateProcess, EncodePointer, DecodePointer, GetNativeSystemInfo, GlobalMemoryStatusEx,
        SetProcessPriorityBoost, FlsAlloc, FlsFree, FlsGetValue, FlsSetValue, TlsAlloc, TlsFree, TlsGetValue, TlsSetValue,
        InitializeSListHead, InterlockedPushEntrySList, InterlockedFlushSList,
        RtlPcToFileHeader,
        GetModuleHandleW, GetModuleHandleA, GetModuleHandleExW, GetModuleFileNameW, GetModuleFileNameA,
        GetProcAddress, LoadLibraryExW, LoadLibraryExA, LoadLibraryW, FreeLibrary,
        CoInitializeEx, CoUninitialize, CoCreateGuid, CoTaskMemFree,
        RegisterAppStateChangeNotification, UnregisterAppStateChangeNotification,
        RegisterAppConstrainedChangeNotification, UnregisterAppConstrainedChangeNotification,
        WerRegisterFile, BCryptOpenAlgorithmProvider, BCryptCloseAlgorithmProvider, BCryptGenRandom,
    ]
}

// ---- time ----

#[repr(C)]
#[derive(Default)]
pub struct SystemTime {
    year: u16,
    month: u16,
    day_of_week: u16,
    day: u16,
    hour: u16,
    minute: u16,
    second: u16,
    ms: u16,
}

extern "win64" fn GetSystemTimeAsFileTime(out: *mut u64) {
    // SAFETY: the caller's FILETIME.
    unsafe { out.write_unaligned(filetime_now()) }
}

extern "win64" fn GetSystemTimePreciseAsFileTime(out: *mut u64) {
    GetSystemTimeAsFileTime(out)
}

fn to_systemtime(ft: u64, local: bool) -> SystemTime {
    let secs = (ft / 10_000_000) as i64 - 11_644_473_600;
    let ms = ((ft / 10_000) % 1000) as u16;
    // SAFETY: plain libc time conversion into a zeroed tm.
    let tm = unsafe {
        let mut tm: libc::tm = std::mem::zeroed();
        let t = secs as libc::time_t;
        if local { libc::localtime_r(&t, &mut tm) } else { libc::gmtime_r(&t, &mut tm) };
        tm
    };
    SystemTime {
        year: (tm.tm_year + 1900) as u16,
        month: (tm.tm_mon + 1) as u16,
        day_of_week: tm.tm_wday as u16,
        day: tm.tm_mday as u16,
        hour: tm.tm_hour as u16,
        minute: tm.tm_min as u16,
        second: tm.tm_sec as u16,
        ms,
    }
}

extern "win64" fn GetSystemTime(out: *mut SystemTime) {
    // SAFETY: the caller's SYSTEMTIME.
    unsafe { out.write_unaligned(to_systemtime(filetime_now(), false)) }
}

extern "win64" fn GetLocalTime(out: *mut SystemTime) {
    // SAFETY: the caller's SYSTEMTIME.
    unsafe { out.write_unaligned(to_systemtime(filetime_now(), true)) }
}

extern "win64" fn FileTimeToSystemTime(ft: *const u64, out: *mut SystemTime) -> Bool {
    // SAFETY: the caller's FILETIME and SYSTEMTIME.
    unsafe { out.write_unaligned(to_systemtime(ft.read_unaligned(), false)) };
    TRUE
}

extern "win64" fn SystemTimeToFileTime(st: *const SystemTime, out: *mut u64) -> Bool {
    // SAFETY: the caller's SYSTEMTIME and FILETIME.
    unsafe {
        let s = &*st;
        let mut tm: libc::tm = std::mem::zeroed();
        tm.tm_year = i32::from(s.year) - 1900;
        tm.tm_mon = i32::from(s.month) - 1;
        tm.tm_mday = i32::from(s.day);
        tm.tm_hour = i32::from(s.hour);
        tm.tm_min = i32::from(s.minute);
        tm.tm_sec = i32::from(s.second);
        let secs = libc::timegm(&mut tm);
        out.write_unaligned(unix_to_filetime(secs, u32::from(s.ms) * 1_000_000));
    }
    TRUE
}

fn utc_offset_secs() -> i64 {
    // SAFETY: plain libc local time query.
    unsafe {
        let t = libc::time(std::ptr::null_mut());
        let mut tm: libc::tm = std::mem::zeroed();
        libc::localtime_r(&t, &mut tm);
        tm.tm_gmtoff
    }
}

extern "win64" fn FileTimeToLocalFileTime(ft: *const u64, out: *mut u64) -> Bool {
    // SAFETY: the caller's FILETIMEs.
    unsafe { out.write_unaligned((ft.read_unaligned() as i64 + utc_offset_secs() * 10_000_000) as u64) };
    TRUE
}

extern "win64" fn LocalFileTimeToFileTime(ft: *const u64, out: *mut u64) -> Bool {
    // SAFETY: the caller's FILETIMEs.
    unsafe { out.write_unaligned((ft.read_unaligned() as i64 - utc_offset_secs() * 10_000_000) as u64) };
    TRUE
}

/// Nanoseconds on a monotonic clock.
pub fn now_ns() -> u64 {
    unsafe extern "C" {
        fn clock_gettime_nsec_np(clock: u32) -> u64;
    }
    const CLOCK_UPTIME_RAW: u32 = 8;
    // SAFETY: plain monotonic clock read.
    unsafe { clock_gettime_nsec_np(CLOCK_UPTIME_RAW) }
}

extern "win64" fn QueryPerformanceCounter(out: *mut i64) -> Bool {
    // 10 MHz, like Windows on most PCs and the Xbox.
    // SAFETY: the caller's LARGE_INTEGER.
    unsafe { out.write_unaligned((now_ns() / 100) as i64) };
    TRUE
}

extern "win64" fn QueryPerformanceFrequency(out: *mut i64) -> Bool {
    // SAFETY: the caller's LARGE_INTEGER.
    unsafe { out.write_unaligned(10_000_000) };
    TRUE
}

extern "win64" fn GetTickCount64() -> u64 {
    now_ns() / 1_000_000
}

// ---- process and thread identity ----

pub const CURRENT_PROCESS: Handle = usize::MAX;
pub const CURRENT_THREAD: Handle = usize::MAX - 1;

extern "win64" fn GetCurrentProcess() -> Handle {
    CURRENT_PROCESS
}

extern "win64" fn GetCurrentProcessId() -> u32 {
    std::process::id()
}

extern "win64" fn GetProcessId(_h: Handle) -> u32 {
    std::process::id()
}

extern "win64" fn GetCurrentThreadId() -> u32 {
    thread::current_thread_id()
}

extern "win64" fn GetCurrentThreadStackLimits(low: *mut usize, high: *mut usize) {
    let t = thread::teb();
    // SAFETY: the TEB's stack fields and the caller's out pointers.
    unsafe {
        high.write_unaligned(((t + thread::TEB_STACK_BASE) as *const usize).read());
        low.write_unaligned(((t + thread::TEB_STACK_LIMIT) as *const usize).read());
    }
}

extern "win64" fn GetLastError() -> u32 {
    thread::last_error()
}

extern "win64" fn SetLastError(e: u32) {
    thread::set_last_error(e)
}

extern "win64" fn IsProcessorFeaturePresent(feature: u32) -> Bool {
    // What Rosetta 2 offers: SSE..SSE4.2, AVX/AVX2 (with ROSETTA_ADVERTISE_AVX), CMPXCHG16B, RDTSC, NX.
    // 23 (PF_FASTFAIL_AVAILABLE) is left out: `int 0x29` is no fail-fast here.
    match feature {
        2 | 3 | 6 | 7 | 8 | 10 | 12 | 13 | 17 | 20 | 36 | 37 | 38 | 39 | 40 => TRUE,
        _ => FALSE,
    }
}

extern "win64" fn IsDebuggerPresent() -> Bool {
    FALSE
}

extern "win64" fn OutputDebugStringA(s: *const u8) {
    // SAFETY: a NUL-terminated string from the title.
    let text = unsafe { cstr(s) };
    eprint!("[title] {}", text);
    if !text.ends_with('\n') {
        eprintln!();
    }
}

static UNHANDLED_FILTER: AtomicUsize = AtomicUsize::new(0);

/// The title's unhandled-exception filter (0: none), for exception dispatch (`crate::seh`).
pub fn unhandled_filter() -> usize {
    UNHANDLED_FILTER.load(Ordering::Acquire)
}

extern "win64" fn SetUnhandledExceptionFilter(f: usize) -> usize {
    UNHANDLED_FILTER.swap(f, Ordering::AcqRel)
}

/// The top-level filter the title set (`SetUnhandledExceptionFilter`), as Windows calls it
/// for an exception no handler took: its answer if it continues execution (-1), else
/// `EXCEPTION_EXECUTE_HANDLER` (the caller ends the process).
extern "win64" fn UnhandledExceptionFilter(info: usize) -> i32 {
    let f = unhandled_filter();
    if f != 0 {
        // SAFETY: the title's filter (Microsoft x64) with the caller's EXCEPTION_POINTERS.
        let filter: extern "win64" fn(usize) -> i32 = unsafe { std::mem::transmute(f) };
        if filter(info) == -1 {
            return -1;
        }
    }
    1
}

extern "win64" fn GetStartupInfoW(si: *mut u8) {
    // SAFETY: the caller's STARTUPINFOW (104 bytes on x64).
    unsafe {
        std::ptr::write_bytes(si, 0, 104);
        (si as *mut u32).write_unaligned(104);
    }
}

static COMMAND_LINE: std::sync::OnceLock<usize> = std::sync::OnceLock::new();

pub fn command_line() -> *const u8 {
    *COMMAND_LINE.get_or_init(|| super::leak_cstr("game.exe") as usize) as *const u8
}

pub fn set_command_line(exe_name: &str) {
    let _ = COMMAND_LINE.set(super::leak_cstr(&format!("\"{exe_name}\"")) as usize);
}

extern "win64" fn GetCommandLineA() -> *const u8 {
    command_line()
}

extern "win64" fn TerminateProcess(h: Handle, code: u32) -> Bool {
    if h == CURRENT_PROCESS {
        eprintln!("calvados: the title ended its process (TerminateProcess, code {code:#x})");
        std::process::exit(code as i32);
    }
    FALSE
}

extern "win64" fn EncodePointer(p: usize) -> usize {
    p
}

extern "win64" fn DecodePointer(p: usize) -> usize {
    p
}

fn cpu_count() -> u32 {
    std::thread::available_parallelism().map(|n| n.get() as u32).unwrap_or(8)
}

extern "win64" fn GetNativeSystemInfo(si: *mut u8) {
    // SYSTEM_INFO (48 bytes): arch u16, reserved u16, page size u32, min app addr, max app addr,
    // active processor mask, processor count u32, processor type u32, granularity u32, level u16, revision u16.
    // SAFETY: the caller's SYSTEM_INFO.
    unsafe {
        std::ptr::write_bytes(si, 0, 48);
        (si as *mut u16).write_unaligned(9); // PROCESSOR_ARCHITECTURE_AMD64
        (si.add(4) as *mut u32).write_unaligned(4096);
        (si.add(8) as *mut u64).write_unaligned(0x10000);
        (si.add(16) as *mut u64).write_unaligned(0x7fff_fffe_ffff);
        let n = cpu_count();
        (si.add(24) as *mut u64).write_unaligned(if n >= 64 { u64::MAX } else { (1u64 << n) - 1 });
        (si.add(32) as *mut u32).write_unaligned(n);
        (si.add(36) as *mut u32).write_unaligned(8664); // PROCESSOR_AMD_X8664
        (si.add(40) as *mut u32).write_unaligned(0x10000);
        (si.add(44) as *mut u16).write_unaligned(23); // family 0x17 (Zen 2, like the console)
        (si.add(46) as *mut u16).write_unaligned(0x7100);
    }
}

extern "win64" fn GlobalMemoryStatusEx(m: *mut u8) -> Bool {
    let mut total = 0u64;
    let mut len = std::mem::size_of::<u64>();
    // SAFETY: sysctl into a u64.
    unsafe {
        libc::sysctlbyname(c"hw.memsize".as_ptr(), (&raw mut total).cast(), &mut len, std::ptr::null_mut(), 0);
    }
    let avail = total / 2;
    // MEMORYSTATUSEX: length u32, load u32, then 7 u64s.
    // SAFETY: the caller's MEMORYSTATUSEX (64 bytes).
    unsafe {
        (m.add(4) as *mut u32).write_unaligned(50);
        let f = m.add(8) as *mut u64;
        for (i, v) in [total, avail, total * 2, total, 128 << 40, 120 << 40, 0].into_iter().enumerate() {
            f.add(i).write_unaligned(v);
        }
    }
    TRUE
}

extern "win64" fn SetProcessPriorityBoost(_h: Handle, _disable: Bool) -> Bool {
    TRUE
}

// ---- fiber-local storage (one fiber per thread: thread-local) ----

const FLS_OUT_OF_INDEXES: u32 = u32::MAX;

extern "win64" fn FlsAlloc(_callback: usize) -> u32 {
    let mut key: libc::pthread_key_t = 0;
    // SAFETY: plain key creation (the title's destructor callback is not run).
    if unsafe { libc::pthread_key_create(&mut key, None) } != 0 {
        return FLS_OUT_OF_INDEXES;
    }
    key as u32
}

extern "win64" fn FlsFree(i: u32) -> Bool {
    // SAFETY: deletes a key FlsAlloc made.
    unsafe { libc::pthread_key_delete(i as libc::pthread_key_t) };
    TRUE
}

extern "win64" fn FlsGetValue(i: u32) -> usize {
    // SAFETY: reads a key FlsAlloc made.
    unsafe { libc::pthread_getspecific(i as libc::pthread_key_t) as usize }
}

extern "win64" fn FlsSetValue(i: u32, v: usize) -> Bool {
    // SAFETY: sets a key FlsAlloc made.
    unsafe { libc::pthread_setspecific(i as libc::pthread_key_t, v as *const libc::c_void) };
    TRUE
}

// Thread-local storage slots: the same keys as FLS.
extern "win64" fn TlsAlloc() -> u32 {
    FlsAlloc(0)
}

extern "win64" fn TlsFree(i: u32) -> Bool {
    FlsFree(i)
}

extern "win64" fn TlsGetValue(i: u32) -> usize {
    thread::set_last_error(0);
    FlsGetValue(i)
}

extern "win64" fn TlsSetValue(i: u32, v: usize) -> Bool {
    FlsSetValue(i, v)
}

// ---- interlocked singly linked lists (SLIST_HEADER: first entry, depth) ----

static SLIST: Mutex<()> = Mutex::new(());

extern "win64" fn InitializeSListHead(head: *mut u64) {
    // SAFETY: the caller's 16-byte SLIST_HEADER.
    unsafe {
        head.write(0);
        head.add(1).write(0);
    }
}

extern "win64" fn InterlockedPushEntrySList(head: *mut u64, entry: *mut u64) -> u64 {
    let _g = SLIST.lock().unwrap_or_else(|e| e.into_inner());
    // SAFETY: the caller's list head and entry (Next at offset 0).
    unsafe {
        let old = head.read();
        entry.write(old);
        head.write(entry as u64);
        head.add(1).write(head.add(1).read() + 1);
        old
    }
}

extern "win64" fn InterlockedFlushSList(head: *mut u64) -> u64 {
    let _g = SLIST.lock().unwrap_or_else(|e| e.into_inner());
    // SAFETY: the caller's list head.
    unsafe {
        let old = head.read();
        head.write(0);
        head.add(1).write(0);
        old
    }
}

// ---- stack and module queries ----

extern "win64" fn RtlPcToFileHeader(pc: usize, base: *mut usize) -> usize {
    let b = crate::modules::module_at(pc).map_or(0, |m| m.m.base);
    // SAFETY: the caller's out pointer.
    unsafe { base.write_unaligned(b) };
    b
}


// ---- the loader API ----

/// Pseudo handles for DLLs the host provides (kernel32, ntdll, ...): GetProcAddress resolves host functions on them.
static PSEUDO: Mutex<Vec<String>> = Mutex::new(Vec::new());
const PSEUDO_BASE: usize = 0x7ffe_0000_0000;

fn is_system_dll(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    let n = n.trim_end_matches(".dll");
    n.starts_with("api-ms-win-")
        || n.starts_with("ext-ms-win-")
        || matches!(
            n,
            "kernel32" | "kernelbase" | "ntdll" | "ucrtbase" | "advapi32" | "user32" | "ole32" | "combase"
                | "bcrypt" | "ws2_32" | "winhttp" | "xmem" | "kernelx" | "d3d12_xs" | "xg_xs" | "mfplat"
                | "mfreadwrite" | "gameinput" | "xapu" | "acphal" | "chad" | "xcrdapi" | "xgameruntime"
                // Windows' own, for AMD's FidelityFX runtime (`host::vendor`): it looks up
                // D3D12.dll's serializers by name, and imports the others.
                | "d3d12" | "dxgi" | "version" | "winmm"
        )
}

fn pseudo_handle(name: &str) -> Handle {
    let n = name.to_ascii_lowercase();
    let mut p = PSEUDO.lock().unwrap_or_else(|e| e.into_inner());
    let i = p.iter().position(|x| *x == n).unwrap_or_else(|| {
        p.push(n.clone());
        p.len() - 1
    });
    PSEUDO_BASE + i * 0x10000
}

fn pseudo_name(h: Handle) -> Option<String> {
    if h < PSEUDO_BASE || (h - PSEUDO_BASE) % 0x10000 != 0 {
        return None;
    }
    PSEUDO.lock().ok()?.get((h - PSEUDO_BASE) / 0x10000).cloned()
}

fn module_handle(name: Option<String>) -> Handle {
    match name {
        None => crate::modules::all().into_iter().find(|m| !m.is_dll()).map_or(0, |m| m.m.base),
        Some(n) => match crate::modules::by_name(&n) {
            Some(m) => m.m.base,
            None if is_system_dll(&n) => pseudo_handle(&n),
            None => {
                thread::set_last_error(126); // ERROR_MOD_NOT_FOUND
                0
            }
        },
    }
}

extern "win64" fn GetModuleHandleW(name: *const u16) -> Handle {
    // SAFETY: null or a NUL-terminated UTF-16 name.
    module_handle((!name.is_null()).then(|| unsafe { wstr(name) }))
}

extern "win64" fn GetModuleHandleA(name: *const u8) -> Handle {
    // SAFETY: null or a NUL-terminated name.
    module_handle((!name.is_null()).then(|| unsafe { cstr(name) }))
}

extern "win64" fn GetModuleHandleExW(flags: u32, name: *const u16, out: *mut Handle) -> Bool {
    const FROM_ADDRESS: u32 = 4;
    let h = if flags & FROM_ADDRESS != 0 {
        crate::modules::module_at(name as usize).map_or(0, |m| m.m.base)
    } else {
        GetModuleHandleW(name)
    };
    // SAFETY: the caller's out pointer.
    unsafe { out.write_unaligned(h) };
    if h != 0 { TRUE } else { FALSE }
}

fn module_path(h: Handle) -> String {
    let m = if h == 0 { crate::modules::all().into_iter().find(|m| !m.is_dll()) } else { crate::modules::by_base(h) };
    let name = m.map_or_else(|| pseudo_name(h).unwrap_or_default(), |m| m.name.clone());
    format!("G:\\{name}")
}

extern "win64" fn GetModuleFileNameW(h: Handle, buf: *mut u16, size: u32) -> u32 {
    let s: Vec<u16> = module_path(h).encode_utf16().collect();
    let n = s.len().min(size.saturating_sub(1) as usize);
    // SAFETY: writes at most `size` units into the caller's buffer.
    unsafe {
        std::ptr::copy_nonoverlapping(s.as_ptr(), buf, n);
        buf.add(n).write(0);
    }
    n as u32
}

extern "win64" fn GetModuleFileNameA(h: Handle, buf: *mut u8, size: u32) -> u32 {
    let s = module_path(h);
    let n = s.len().min(size.saturating_sub(1) as usize);
    // SAFETY: writes at most `size` bytes into the caller's buffer.
    unsafe {
        std::ptr::copy_nonoverlapping(s.as_ptr(), buf, n);
        buf.add(n).write(0);
    }
    n as u32
}

extern "win64" fn GetProcAddress(h: Handle, name: *const u8) -> usize {
    let by_ordinal = (name as usize) < 0x10000;
    // SAFETY: a NUL-terminated name unless it is an ordinal.
    let n = if by_ordinal { format!("#{}", name as usize) } else { unsafe { cstr(name) } };
    if let Some(m) = crate::modules::by_base(h) {
        return if by_ordinal { 0 } else { crate::modules::export(m, &n).unwrap_or(0) };
    }
    match pseudo_name(h) {
        Some(dll) if !by_ordinal => crate::modules::host_proc(&dll, &n),
        _ => 0,
    }
}

pub fn load_library_by_name(name: String) -> Handle {
    match crate::modules::load_library(&name) {
        Some(m) => {
            crate::run_dll_inits();
            m.m.base
        }
        None if is_system_dll(&name) => pseudo_handle(&name),
        None => {
            thread::set_last_error(126);
            0
        }
    }
}

extern "win64" fn LoadLibraryExW(name: *const u16, _file: Handle, _flags: u32) -> Handle {
    // SAFETY: a NUL-terminated UTF-16 name.
    load_library_by_name(unsafe { wstr(name) })
}

extern "win64" fn LoadLibraryExA(name: *const u8, _file: Handle, _flags: u32) -> Handle {
    // SAFETY: a NUL-terminated name.
    load_library_by_name(unsafe { cstr(name) })
}

extern "win64" fn LoadLibraryW(name: *const u16) -> Handle {
    // SAFETY: a NUL-terminated UTF-16 name.
    load_library_by_name(unsafe { wstr(name) })
}

extern "win64" fn FreeLibrary(_h: Handle) -> Bool {
    TRUE
}

// ---- COM, app lifecycle, error reporting ----

extern "win64" fn CoInitializeEx(_reserved: usize, _flags: u32) -> i32 {
    0
}

extern "win64" fn CoUninitialize() {}

extern "win64" fn CoCreateGuid(g: *mut u8) -> i32 {
    // SAFETY: fills the caller's 16-byte GUID.
    unsafe { libc::arc4random_buf(g.cast(), 16) };
    0
}

extern "win64" fn CoTaskMemFree(p: usize) {
    // SAFETY: CoTaskMem allocations are malloc'd by the host.
    unsafe { libc::free(p as *mut libc::c_void) }
}

static REGISTRATIONS: AtomicUsize = AtomicUsize::new(1);

extern "win64" fn RegisterAppStateChangeNotification(_cb: usize, _ctx: usize, out: *mut usize) -> u32 {
    // SAFETY: the caller's registration out pointer.
    unsafe { out.write_unaligned(REGISTRATIONS.fetch_add(1, Ordering::Relaxed)) };
    0
}

extern "win64" fn UnregisterAppStateChangeNotification(_r: usize) {}

extern "win64" fn RegisterAppConstrainedChangeNotification(_cb: usize, _ctx: usize, out: *mut usize) -> u32 {
    // SAFETY: the caller's registration out pointer.
    unsafe { out.write_unaligned(REGISTRATIONS.fetch_add(1, Ordering::Relaxed)) };
    0
}

extern "win64" fn UnregisterAppConstrainedChangeNotification(_r: usize) {}

extern "win64" fn WerRegisterFile(_path: *const u16, _kind: u32, _flags: u32) -> i32 {
    0
}

// ---- bcrypt: random numbers only ----

extern "win64" fn BCryptOpenAlgorithmProvider(out: *mut usize, _alg: *const u16, _impl: *const u16, _flags: u32) -> i32 {
    // SAFETY: the caller's handle out pointer.
    unsafe { out.write_unaligned(0x4243_5259) };
    0
}

extern "win64" fn BCryptCloseAlgorithmProvider(_h: usize, _flags: u32) -> i32 {
    0
}

extern "win64" fn BCryptGenRandom(_h: usize, buf: *mut u8, len: u32, _flags: u32) -> i32 {
    // SAFETY: fills the caller's buffer.
    unsafe { libc::arc4random_buf(buf.cast(), len as usize) };
    0
}
