//! `GameInput.dll` until real input arrives (milestone 7, on GameController.framework): the
//! input system exists and no device is connected, a valid state for a console. The method
//! table follows larp-hle's (`modules/gameinput.rs`, the 22 slots of IGameInput).
#![allow(non_snake_case)]

use crate::exports;

pub fn exports() -> Vec<super::Export> {
    exports![GameInputCreate]
}

type HResult = i32;
const S_OK: HResult = 0;
const E_NOINTERFACE: HResult = 0x8000_4002_u32 as i32;
const E_NOTIMPL: HResult = 0x8000_4001_u32 as i32;
/// GAMEINPUT_E_READING_NOT_FOUND
const READING_NOT_FOUND: HResult = 0x838A_0003_u32 as i32;
/// GAMEINPUT_E_DEVICE_NOT_FOUND
const DEVICE_NOT_FOUND: HResult = 0x838A_0002_u32 as i32;

#[repr(C)]
struct Table([*const (); 22]);
// SAFETY: function addresses only.
unsafe impl Sync for Table {}

#[repr(C)]
struct Input {
    vtable: &'static Table,
}

fn null_out(out: *mut usize, hr: HResult) -> HResult {
    if !out.is_null() {
        // SAFETY: the title passes room for a pointer.
        unsafe { out.write_unaligned(0) };
    }
    hr
}

fn put_token(out: *mut u64) -> HResult {
    if !out.is_null() {
        // SAFETY: the title's token out pointer.
        unsafe { out.write_unaligned(super::runtime::token()) };
    }
    S_OK
}

extern "win64" fn no_interface(_: *const Input, _iid: usize, out: *mut usize) -> HResult {
    null_out(out, E_NOINTERFACE)
}
extern "win64" fn add_ref(_: *const Input) -> u32 {
    1
}
extern "win64" fn timestamp(_: *const Input) -> u64 {
    super::kernel::now_ns() / 1000
}
extern "win64" fn current_reading(_: *const Input, _kind: u32, _device: usize, out: *mut usize) -> HResult {
    null_out(out, READING_NOT_FOUND)
}
extern "win64" fn next_reading(_: *const Input, _r: usize, _kind: u32, _device: usize, out: *mut usize) -> HResult {
    null_out(out, READING_NOT_FOUND)
}
extern "win64" fn temporal_reading(_: *const Input, _ts: u64, _device: usize, out: *mut usize) -> HResult {
    null_out(out, READING_NOT_FOUND)
}
extern "win64" fn register_reading(_: *const Input, _d: usize, _k: u32, _t: f32, _c: usize, _f: usize, token: *mut u64) -> HResult {
    put_token(token)
}
extern "win64" fn register_device(_: *const Input, _d: usize, _k: u32, _s: u32, _e: u32, _c: usize, _f: usize, token: *mut u64) -> HResult {
    put_token(token)
}
extern "win64" fn register_guide(_: *const Input, _d: usize, _b: u32, _c: usize, _f: usize, token: *mut u64) -> HResult {
    put_token(token)
}
extern "win64" fn register_layout(_: *const Input, _d: usize, _c: usize, _f: usize, token: *mut u64) -> HResult {
    put_token(token)
}
extern "win64" fn stop_callback(_: *const Input, _token: u64) {}
extern "win64" fn unregister_callback(_: *const Input, _token: u64, _timeout: u64) -> u8 {
    1
}
extern "win64" fn create_dispatcher(_: *const Input, out: *mut usize) -> HResult {
    null_out(out, E_NOTIMPL)
}
extern "win64" fn create_aggregate(_: *const Input, _kind: u32, out: *mut usize) -> HResult {
    null_out(out, E_NOTIMPL)
}
extern "win64" fn find_by_id(_: *const Input, _id: usize, out: *mut usize) -> HResult {
    null_out(out, DEVICE_NOT_FOUND)
}
extern "win64" fn find_device(_: *const Input, _what: usize, out: *mut usize) -> HResult {
    null_out(out, DEVICE_NOT_FOUND)
}
extern "win64" fn enable_oem_device(_: *const Input, _v: u16, _p: u16, _i: u8, _c: u8) -> HResult {
    S_OK
}
extern "win64" fn set_focus_policy(_: *const Input, _policy: u32) {}

static INPUT: Table = Table([
    no_interface as *const (),        // 0x00 QueryInterface
    add_ref as *const (),             // 0x08 AddRef
    add_ref as *const (),             // 0x10 Release
    timestamp as *const (),           // 0x18 GetCurrentTimestamp
    current_reading as *const (),     // 0x20 GetCurrentReading
    next_reading as *const (),        // 0x28 GetNextReading
    next_reading as *const (),        // 0x30 GetPreviousReading
    temporal_reading as *const (),    // 0x38 GetTemporalReading
    register_reading as *const (),    // 0x40 RegisterReadingCallback
    register_device as *const (),     // 0x48 RegisterDeviceCallback
    register_guide as *const (),      // 0x50 RegisterSystemButtonCallback
    register_layout as *const (),     // 0x58 RegisterKeyboardLayoutCallback
    stop_callback as *const (),       // 0x60 StopCallback
    unregister_callback as *const (), // 0x68 UnregisterCallback
    create_dispatcher as *const (),   // 0x70 CreateDispatcher
    create_aggregate as *const (),    // 0x78 CreateAggregateDevice
    find_by_id as *const (),          // 0x80 FindDeviceFromId
    find_device as *const (),         // 0x88 FindDeviceFromObject
    find_device as *const (),         // 0x90 FindDeviceFromPlatformHandle
    find_device as *const (),         // 0x98 FindDeviceFromPlatformString
    enable_oem_device as *const (),   // 0xa0 EnableOemDeviceSupport
    set_focus_policy as *const (),    // 0xa8 SetFocusPolicy
]);

static OBJECT: Input = Input { vtable: &INPUT };

/// `GameInputCreate` (GameInput.dll ordinal 1).
extern "win64" fn GameInputCreate(out: *mut usize) -> HResult {
    if out.is_null() {
        return 0x8007_0057_u32 as i32;
    }
    // SAFETY: the title passes room for a pointer.
    unsafe { out.write_unaligned(std::ptr::from_ref(&OBJECT) as usize) };
    S_OK
}
