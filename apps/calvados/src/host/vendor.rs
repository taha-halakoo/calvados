//! The Windows functions AMD's FidelityFX DX12 runtime imports beyond what the title does
//! (`amd_fidelityfx_framegeneration_dx12.dll`, `amd_fidelityfx_upscaler_dx12.dll`, FSR SDK
//! 2.3.0, listed by `calvados --check-dll`): larp-gpu's frame generation loads that runtime
//! through Calvados' PE loader (`LARP_FSR_PATH`). Each does what Windows' does, as far as the
//! runtime uses it; the DXGI factory is D3DMetal's own.

use super::{Bool, FALSE, Handle, TRUE};
use crate::exports;

pub fn exports() -> Vec<super::Export> {
    exports![
        CreateDXGIFactory1, CreateDXGIFactory2, timeGetDevCaps, timeBeginPeriod, timeEndPeriod,
        GetFileVersionInfoSizeA, GetFileVersionInfoA, VerQueryValueA, wcstombs_s, getenv_s,
        DuplicateHandle, SignalObjectAndWait, SetThreadDescription, FormatMessageW, DebugBreak,
        GetWindowRect, IntersectRect, floorf, roundf, sqrt, sqrtf, _dsign, _ldsign, _fdsign, _dclass,
        _fdclass, _ldclass, RtlGetVersion, D3D12SerializeRootSignature, D3D12SerializeVersionedRootSignature,
    ]
}

// ---- dxgi: D3DMetal's factory ----

type FactoryFn = extern "win64" fn(usize, usize, usize) -> i32;

fn d3dmetal_fn(name: &str) -> Option<usize> {
    crate::gpu::d3dmetal::get().ok()?.sym(name)
}

extern "win64" fn CreateDXGIFactory2(flags: u32, iid: usize, out: usize) -> i32 {
    match d3dmetal_fn("CreateDXGIFactory2") {
        // SAFETY: D3DMetal's export (Microsoft x64, as its D3D12 functions are called).
        Some(f) => {
            // SAFETY: D3DMetal's export (Microsoft x64, as its D3D12 functions are called).
            let f: FactoryFn = unsafe { std::mem::transmute::<usize, FactoryFn>(f) };
            f(flags as usize, iid, out)
        }
        None => 0x8000_4005u32 as i32, // E_FAIL
    }
}

extern "win64" fn CreateDXGIFactory1(iid: usize, out: usize) -> i32 {
    match d3dmetal_fn("CreateDXGIFactory1") {
        Some(f) => {
            // SAFETY: as above, two arguments.
            let f: extern "win64" fn(usize, usize) -> i32 = unsafe { std::mem::transmute(f) };
            f(iid, out)
        }
        None => 0x8000_4005u32 as i32,
    }
}

// ---- d3d12: root signatures serialised by D3DMetal ----
//
// AMD's runtime looks these up by name in `D3D12.dll` (`GetProcAddress`), to make its
// pipelines' root signatures: without them it makes none and dispatches null pipelines.

extern "win64" fn D3D12SerializeRootSignature(desc: usize, version: u32, blob: usize, error: usize) -> i32 {
    match d3dmetal_fn("D3D12SerializeRootSignature") {
        Some(f) => {
            // SAFETY: D3DMetal's export (Microsoft x64), the caller's arguments as given.
            let f: extern "win64" fn(usize, u32, usize, usize) -> i32 = unsafe { std::mem::transmute(f) };
            f(desc, version, blob, error)
        }
        None => 0x8000_4005u32 as i32,
    }
}

extern "win64" fn D3D12SerializeVersionedRootSignature(desc: usize, blob: usize, error: usize) -> i32 {
    match d3dmetal_fn("D3D12SerializeVersionedRootSignature") {
        Some(f) => {
            // SAFETY: as above.
            let f: extern "win64" fn(usize, usize, usize) -> i32 = unsafe { std::mem::transmute(f) };
            f(desc, blob, error)
        }
        None => 0x8000_4005u32 as i32,
    }
}

// ---- winmm: the timer resolution (macOS sleeps are already fine-grained) ----

#[repr(C)]
struct TimeCaps {
    min: u32,
    max: u32,
}

extern "win64" fn timeGetDevCaps(caps: *mut TimeCaps, size: u32) -> u32 {
    if caps.is_null() || (size as usize) < std::mem::size_of::<TimeCaps>() {
        return 97; // TIMERR_NOCANDO
    }
    // SAFETY: the caller's structure of `size` bytes.
    unsafe { caps.write_unaligned(TimeCaps { min: 1, max: 1_000_000 }) };
    0
}

extern "win64" fn timeBeginPeriod(_ms: u32) -> u32 {
    0
}

extern "win64" fn timeEndPeriod(_ms: u32) -> u32 {
    0
}

// ---- version: no version resource is read (the runtime goes on without it) ----

extern "win64" fn GetFileVersionInfoSizeA(_file: *const u8, handle: *mut u32) -> u32 {
    if !handle.is_null() {
        // SAFETY: the caller's u32.
        unsafe { handle.write_unaligned(0) };
    }
    crate::thread::set_last_error(1813); // ERROR_RESOURCE_TYPE_NOT_FOUND
    0
}

extern "win64" fn GetFileVersionInfoA(_file: *const u8, _handle: u32, _len: u32, _data: *mut u8) -> Bool {
    crate::thread::set_last_error(1813);
    FALSE
}

extern "win64" fn VerQueryValueA(_block: *const u8, _sub: *const u8, out: *mut usize, len: *mut u32) -> Bool {
    // SAFETY: the caller's out-pointers, when given.
    unsafe {
        if !out.is_null() {
            out.write_unaligned(0);
        }
        if !len.is_null() {
            len.write_unaligned(0);
        }
    }
    FALSE
}

// ---- the C runtime's secure conversions and environment ----

/// `errno_t wcstombs_s(size_t *converted, char *dst, size_t dst_size, const wchar_t *src,
/// size_t count)`: UTF-16 (Windows' `wchar_t`) to bytes; characters past ASCII become '?',
/// as the "C" locale's conversion would fail them.
extern "win64" fn wcstombs_s(converted: *mut usize, dst: *mut u8, dst_size: usize, src: *const u16, count: usize) -> i32 {
    if src.is_null() {
        return 22; // EINVAL
    }
    let mut n = 0usize;
    // SAFETY: a NUL-terminated UTF-16 string, a buffer of `dst_size` bytes when given.
    unsafe {
        loop {
            let c = *src.add(n);
            if c == 0 || (count != usize::MAX && n >= count) {
                break;
            }
            if !dst.is_null() {
                if n + 1 >= dst_size {
                    *dst = 0;
                    return 34; // ERANGE
                }
                *dst.add(n) = if c < 0x80 { c as u8 } else { b'?' };
            }
            n += 1;
        }
        if !dst.is_null() && dst_size > 0 {
            *dst.add(n) = 0;
        }
        if !converted.is_null() {
            converted.write_unaligned(n + 1);
        }
    }
    0
}

/// `errno_t getenv_s(size_t *required, char *buf, size_t size, const char *name)`.
extern "win64" fn getenv_s(required: *mut usize, buf: *mut u8, size: usize, name: *const u8) -> i32 {
    if name.is_null() || required.is_null() {
        return 22;
    }
    // SAFETY: a NUL-terminated name.
    let key = unsafe { super::cstr(name) };
    let value = std::env::var(&key).ok();
    // SAFETY: the caller's out-pointers and buffer of `size` bytes.
    unsafe {
        match value {
            None => {
                required.write_unaligned(0);
                if !buf.is_null() && size > 0 {
                    *buf = 0;
                }
            }
            Some(v) => {
                let need = v.len() + 1;
                required.write_unaligned(need);
                if buf.is_null() || size == 0 {
                    return 0;
                }
                if size < need {
                    *buf = 0;
                    return 34;
                }
                std::ptr::copy_nonoverlapping(v.as_ptr(), buf, v.len());
                *buf.add(v.len()) = 0;
            }
        }
    }
    0
}

// ---- kernel32 ----

/// Duplicates within this process only (the runtime duplicates its own thread and event
/// handles): the duplicate is the handle itself, kept open by one more reference where the host
/// counts them (`CloseHandle` on either leaves the other).
extern "win64" fn DuplicateHandle(
    _from_process: Handle,
    handle: Handle,
    _to_process: Handle,
    out: *mut Handle,
    _access: u32,
    _inherit: Bool,
    _options: u32,
) -> Bool {
    if out.is_null() {
        return FALSE;
    }
    // A sync object gets a second handle; another (a thread's, a file's) is given back as is.
    let dup = match super::sync::duplicate(handle) {
        0 => handle,
        d => d,
    };
    // SAFETY: the caller's out-handle.
    unsafe { out.write_unaligned(dup) };
    TRUE
}

/// Signals `signal` (an event, else a semaphore) and waits for `wait`.
extern "win64" fn SignalObjectAndWait(signal: Handle, wait: Handle, ms: u32, _alertable: Bool) -> u32 {
    if super::sync::signal_any(signal) == FALSE {
        crate::thread::set_last_error(6); // ERROR_INVALID_HANDLE
        return u32::MAX; // WAIT_FAILED
    }
    super::sync::wait_one_handle(wait, ms)
}

extern "win64" fn SetThreadDescription(_thread: Handle, _name: *const u16) -> i32 {
    0 // S_OK
}

extern "win64" fn FormatMessageW(
    _flags: u32,
    _source: usize,
    _id: u32,
    _lang: u32,
    _buf: *mut u16,
    _size: u32,
    _args: usize,
) -> u32 {
    0
}

extern "win64" fn DebugBreak() {
    eprintln!("calvados: a DLL called DebugBreak (ignored)");
}

/// `NTSTATUS RtlGetVersion(RTL_OSVERSIONINFOW*)` (looked up by name, so `--check-dll` does not
/// list it): Windows 11 23H2 (10.0.22631), the version AMD's runtime is made for. The
/// structure is `size, major, minor, build, platform` (u32 each), then 128 UTF-16 units of
/// service-pack text; the `EX` form adds fields after it, left as the caller set them except
/// the product type (1, a workstation).
extern "win64" fn RtlGetVersion(info: *mut u32) -> i32 {
    if info.is_null() {
        return 0xC000_000Du32 as i32; // STATUS_INVALID_PARAMETER
    }
    // SAFETY: the caller's structure, at least the basic form (its size says if more).
    unsafe {
        let size = info.read_unaligned();
        info.add(1).write_unaligned(10);
        info.add(2).write_unaligned(0);
        info.add(3).write_unaligned(22631);
        info.add(4).write_unaligned(2); // VER_PLATFORM_WIN32_NT
        std::ptr::write_bytes(info.add(5) as *mut u8, 0, 256);
        // RTL_OSVERSIONINFOEXW: service pack (2 x u16), suite mask (u16), product type (u8).
        if size >= 284 {
            let tail = (info as *mut u8).add(276);
            std::ptr::write_bytes(tail, 0, 6);
            tail.add(6).write(1);
        }
    }
    0
}

// ---- user32: the window's rectangle is the output's ----

#[repr(C)]
#[derive(Clone, Copy)]
struct Rect {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}

extern "win64" fn GetWindowRect(_hwnd: Handle, rect: *mut Rect) -> Bool {
    if rect.is_null() {
        return FALSE;
    }
    let (w, h) = crate::gpu::output_size();
    // SAFETY: the caller's rectangle.
    unsafe { rect.write_unaligned(Rect { left: 0, top: 0, right: w as i32, bottom: h as i32 }) };
    TRUE
}

extern "win64" fn IntersectRect(dst: *mut Rect, a: *const Rect, b: *const Rect) -> Bool {
    if dst.is_null() || a.is_null() || b.is_null() {
        return FALSE;
    }
    // SAFETY: the caller's rectangles.
    let (a, b) = unsafe { (a.read_unaligned(), b.read_unaligned()) };
    let r = Rect { left: a.left.max(b.left), top: a.top.max(b.top), right: a.right.min(b.right), bottom: a.bottom.min(b.bottom) };
    let empty = r.left >= r.right || r.top >= r.bottom;
    // SAFETY: as above.
    unsafe { dst.write_unaligned(if empty { Rect { left: 0, top: 0, right: 0, bottom: 0 } } else { r }) };
    if empty { FALSE } else { TRUE }
}

// ---- the C runtime's math ----

extern "win64" fn floorf(x: f32) -> f32 {
    x.floor()
}
extern "win64" fn roundf(x: f32) -> f32 {
    x.round()
}
extern "win64" fn sqrt(x: f64) -> f64 {
    x.sqrt()
}
extern "win64" fn sqrtf(x: f32) -> f32 {
    x.sqrt()
}
/// MSVC's `_dsign` / `_ldsign` / `_fdsign`: nonzero (0x8000) when the sign bit is set.
extern "win64" fn _dsign(x: f64) -> i32 {
    if x.is_sign_negative() { 0x8000 } else { 0 }
}
extern "win64" fn _ldsign(x: f64) -> i32 {
    _dsign(x)
}
extern "win64" fn _fdsign(x: f32) -> i32 {
    if x.is_sign_negative() { 0x8000 } else { 0 }
}
/// MSVC's `_dclass` (`fpclassify`): FP_INFINITE 1, FP_NAN 2, FP_NORMAL -1, FP_SUBNORMAL -2,
/// FP_ZERO 0.
fn class(c: std::num::FpCategory) -> i16 {
    use std::num::FpCategory::*;
    match c {
        Infinite => 1,
        Nan => 2,
        Normal => -1,
        Subnormal => -2,
        Zero => 0,
    }
}
extern "win64" fn _dclass(x: f64) -> i16 {
    class(x.classify())
}
extern "win64" fn _ldclass(x: f64) -> i16 {
    class(x.classify())
}
extern "win64" fn _fdclass(x: f32) -> i16 {
    class(x.classify())
}
