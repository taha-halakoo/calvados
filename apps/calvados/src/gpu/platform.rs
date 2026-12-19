//! The platform larp-gpu runs on, in Calvados: the Direct3D and Win32 functions it imports
//! (`third-party/calvados-windows*` declares them with the Microsoft x64 convention),
//! exported here under their own names for the linker.
//!
//! - Direct3D and DXGI entry points: Apple's D3DMetal ([`super::d3dmetal`]).
//! - Kernel functions the title also uses (events, waits, memory, time): Calvados' Win32
//!   host, the same code titles call ([`crate::host::lookup`]).
//! - Module lookups: larp-gpu's own view. `d3d12.dll` is D3DMetal, the synchronisation API
//!   set has `WaitOnAddress`, and vendor libraries (DLSS, Streamline, PIX, FidelityFX,
//!   XeSS, NVAPI) are not there, so larp-gpu leaves those features off.
//! - Windows: the title's Calvados window ([`super`]); the display is the main screen.
//! - Memory reads and writes that must not fault: Mach `vm_read`/`vm_write`, which fail
//!   on a page that is not there or not writable instead.
//!
//! Every argument is passed as a machine word: in the Microsoft x64 convention integer and
//! pointer arguments take one register or stack slot each, whatever their width.

#![allow(non_snake_case)]

use std::ffi::c_void;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicUsize, Ordering};

use super::d3dmetal;
use crate::host::{self, cstr, wstr};

const S_OK: usize = 0;
const E_NOTIMPL: usize = 0x8000_4001;
const E_NOINTERFACE: usize = 0x8000_4002;
const TRUE: usize = 1;
const FALSE: usize = 0;

/// Says once that larp-gpu used `what`, which Calvados answers without doing it.
fn noted(what: &'static str) {
    static SAID: std::sync::Mutex<Vec<&str>> = std::sync::Mutex::new(Vec::new());
    let mut said = SAID.lock().unwrap_or_else(|e| e.into_inner());
    if !said.contains(&what) {
        said.push(what);
        eprintln!("calvados: larp-gpu: {what}");
    }
}

// ---- Direct3D and DXGI: D3DMetal ----

macro_rules! d3dmetal_forward {
    ($($name:ident($($a:ident),*);)*) => {$(
        #[unsafe(no_mangle)]
        pub extern "win64" fn $name($($a: usize),*) -> usize {
            static F: OnceLock<usize> = OnceLock::new();
            let f = *F.get_or_init(|| {
                d3dmetal::get().ok().and_then(|d| d.sym(stringify!($name))).unwrap_or(0)
            });
            if f == 0 {
                noted(concat!(stringify!($name), ": D3DMetal is not available"));
                return E_NOINTERFACE;
            }
            // SAFETY: D3DMetal's export of this name, which takes these arguments in
            // the Microsoft x64 convention.
            let f: extern "win64" fn($(d3dmetal_forward!(@word $a)),*) -> usize = unsafe { std::mem::transmute(f) };
            f($($a),*)
        }
    )*};
    (@word $a:ident) => { usize };
}

d3dmetal_forward! {
    D3D12GetDebugInterface(iid, out);
    D3D12SerializeRootSignature(desc, version, blob, error);
    D3D12SerializeVersionedRootSignature(desc, blob, error);
    CreateDXGIFactory1(iid, out);
    CreateDXGIFactory2(flags, iid, out);
}

// ---- D3DCompile: D3DMetal's, else DXC ----

/// D3DMetal's `D3DCompile`, the export.
fn d3dmetal_compile() -> usize {
    static F: OnceLock<usize> = OnceLock::new();
    *F.get_or_init(|| d3dmetal::get().ok().and_then(|d| d.sym("D3DCompile")).unwrap_or(0))
}

/// `D3DCompile`: D3DMetal's; where it gives no bytecode (in Calvados' process it answers
/// S_FALSE with none, though the same call works in a process of its own:
/// `spikes/d3dmetal_d3dcompile.c`), the HLSL compiled by DXC (D3DMetal's
/// `libdxcompiler.dylib`) to DXIL, shader model 5.x targets as 6.0. larp-gpu's own
/// pipelines (indirect argument clamp, depth planes, mip detile, card compare) are made
/// from these; without them their draws were dropped in game.
#[unsafe(no_mangle)]
pub extern "win64" fn D3DCompile(
    data: usize,
    size: usize,
    name: usize,
    defines: usize,
    include: usize,
    entry: usize,
    target: usize,
    flags1: usize,
    flags2: usize,
    code: *mut usize,
    errors: *mut usize,
) -> usize {
    let f = d3dmetal_compile();
    if f != 0 {
        // SAFETY: D3DMetal's export (Microsoft x64), with the caller's arguments.
        let compile: extern "win64" fn(usize, usize, usize, usize, usize, usize, usize, usize, usize, *mut usize, *mut usize) -> usize =
            unsafe { std::mem::transmute(f) };
        let hr = compile(data, size, name, defines, include, entry, target, flags1, flags2, code, errors);
        // SAFETY: the caller's out pointer.
        if (hr as i32) >= 0 && !code.is_null() && unsafe { *code } != 0 {
            return hr;
        }
    }
    // SAFETY: the caller's source, entry and target (NUL-terminated) and macro list.
    let (source, entry, target) = unsafe {
        (
            std::slice::from_raw_parts(data as *const u8, size),
            std::ffi::CStr::from_ptr(entry as *const std::ffi::c_char).to_string_lossy().into_owned(),
            std::ffi::CStr::from_ptr(target as *const std::ffi::c_char).to_string_lossy().into_owned(),
        )
    };
    let mut macros = Vec::new();
    let mut at = defines as *const [usize; 2];
    // SAFETY: a D3D_SHADER_MACRO list ending in a null name.
    while !at.is_null() && unsafe { (*at)[0] } != 0 {
        // SAFETY: as above.
        let [n, v] = unsafe { *at };
        // SAFETY: NUL-terminated name and optional value.
        let (n, v) = unsafe {
            (
                std::ffi::CStr::from_ptr(n as *const std::ffi::c_char).to_string_lossy().into_owned(),
                if v == 0 { String::new() } else { std::ffi::CStr::from_ptr(v as *const std::ffi::c_char).to_string_lossy().into_owned() },
            )
        };
        macros.push(if v.is_empty() { n } else { format!("{n}={v}") });
        at = at.wrapping_add(1);
    }
    let profile = match target.split_once('_') {
        Some((stage, model)) if model.starts_with('5') || model.starts_with('4') => format!("{stage}_6_0"),
        _ => target.clone(),
    };
    match dxc::compile(source, &entry, &profile, &macros) {
        Ok(bytes) => {
            if !code.is_null() {
                // SAFETY: the caller's out pointer.
                unsafe { *code = blob::new(bytes) };
            }
            if !errors.is_null() {
                // SAFETY: as above.
                unsafe { *errors = 0 };
            }
            noted("D3DCompile: D3DMetal gave no bytecode; larp-gpu's own shaders are compiled by DXC");
            0
        }
        Err(text) => {
            eprintln!("calvados: D3DCompile ({target} {entry}) through DXC failed: {text}");
            if !errors.is_null() {
                // SAFETY: as above.
                unsafe { *errors = blob::new(text.into_bytes()) };
            }
            if !code.is_null() {
                // SAFETY: as above.
                unsafe { *code = 0 };
            }
            0x8000_4005 // E_FAIL
        }
    }
}

/// `ID3DBlob`s of ours (Microsoft x64 methods): bytes and a reference count.
mod blob {
    use std::sync::atomic::{AtomicU32, Ordering};

    #[repr(C)]
    struct Blob {
        vtable: &'static [usize; 5],
        refs: AtomicU32,
        bytes: Vec<u8>,
    }

    extern "win64" fn query(this: *mut Blob, _iid: usize, out: *mut usize) -> i32 {
        add_ref(this);
        // SAFETY: the caller's out pointer.
        unsafe { *out = this as usize };
        0
    }
    extern "win64" fn add_ref(this: *mut Blob) -> u32 {
        // SAFETY: a live blob.
        unsafe { (*this).refs.fetch_add(1, Ordering::AcqRel) + 1 }
    }
    extern "win64" fn release(this: *mut Blob) -> u32 {
        // SAFETY: a live blob; the last reference frees it.
        let left = unsafe { (*this).refs.fetch_sub(1, Ordering::AcqRel) } - 1;
        if left == 0 {
            // SAFETY: made by `new` with Box.
            drop(unsafe { Box::from_raw(this) });
        }
        left
    }
    extern "win64" fn pointer(this: *mut Blob) -> *const u8 {
        // SAFETY: a live blob.
        unsafe { (*this).bytes.as_ptr() }
    }
    extern "win64" fn size(this: *mut Blob) -> usize {
        // SAFETY: a live blob.
        unsafe { (*this).bytes.len() }
    }
    static VTABLE: [usize; 5] = [0; 5];

    /// A new blob holding `bytes`, one reference.
    pub fn new(bytes: Vec<u8>) -> usize {
        static TABLE: std::sync::OnceLock<[usize; 5]> = std::sync::OnceLock::new();
        let t = TABLE.get_or_init(|| {
            [query as usize, add_ref as usize, release as usize, pointer as usize, size as usize]
        });
        let _ = &VTABLE;
        Box::into_raw(Box::new(Blob { vtable: t, refs: AtomicU32::new(1), bytes })) as usize
    }
}

/// DXC from D3DMetal's `libdxcompiler.dylib` (loaded with D3DMetal, `super::d3dmetal`):
/// a native macOS library (System V calls, 32-bit `wchar_t`).
mod dxc {
    type Guid = (u32, u16, u16, [u8; 8]);
    const CLSID_COMPILER: Guid = (0x73e22d93, 0xe6ce, 0x47f3, [0xb5, 0xbf, 0xf0, 0x66, 0x4f, 0x39, 0xc1, 0xb0]);
    const IID_COMPILER3: Guid = (0x228b4687, 0x5a6a, 0x4730, [0x90, 0x0c, 0x97, 0x02, 0xb2, 0x20, 0x3f, 0x54]);
    const CLSID_UTILS: Guid = (0x6245d6af, 0x66e0, 0x48fd, [0x80, 0xb4, 0x4d, 0x27, 0x17, 0x96, 0x74, 0x8c]);
    const IID_UTILS: Guid = (0x4605c4cb, 0x2019, 0x492a, [0xad, 0xa4, 0x65, 0xf2, 0x0b, 0xb7, 0xd6, 0x7f]);
    const IID_RESULT: Guid = (0x58346cda, 0xdde7, 0x4497, [0x94, 0x61, 0x6f, 0x87, 0xaf, 0x5e, 0x06, 0x59]);

    #[repr(C)]
    struct Buffer {
        ptr: *const u8,
        size: usize,
        encoding: u32,
    }

    fn slot(o: usize, i: usize) -> usize {
        // SAFETY: a live COM object: its vtable's entry `i`.
        unsafe { (*(o as *const *const usize)).add(i).read() }
    }

    fn wide(s: &str) -> Vec<u32> {
        s.chars().map(|c| c as u32).chain(std::iter::once(0)).collect()
    }

    fn bytes_of(blob: usize) -> Vec<u8> {
        // SAFETY: IDxcBlob's GetBufferPointer (3) and GetBufferSize (4).
        unsafe {
            let p: extern "C" fn(usize) -> *const u8 = std::mem::transmute(slot(blob, 3));
            let n: extern "C" fn(usize) -> usize = std::mem::transmute(slot(blob, 4));
            std::slice::from_raw_parts(p(blob), n(blob)).to_vec()
        }
    }

    /// `source` compiled for `profile` at `entry`: DXIL, or DXC's messages.
    pub fn compile(source: &[u8], entry: &str, profile: &str, macros: &[String]) -> Result<Vec<u8>, String> {
        let create = {
            let c = c"DxcCreateInstance";
            // SAFETY: a symbol lookup in the loaded images.
            unsafe { libc::dlsym(libc::RTLD_DEFAULT, c.as_ptr()) as usize }
        };
        if create == 0 {
            return Err("libdxcompiler.dylib is not loaded".into());
        }
        // SAFETY: DxcCreateInstance(clsid, iid, out), native convention.
        let create: extern "C" fn(*const Guid, *const Guid, *mut usize) -> i32 = unsafe { std::mem::transmute(create) };
        let (mut utils, mut compiler) = (0usize, 0usize);
        if create(&CLSID_UTILS, &IID_UTILS, &mut utils) < 0 || create(&CLSID_COMPILER, &IID_COMPILER3, &mut compiler) < 0 {
            return Err("no DXC compiler".into());
        }
        let mut args: Vec<Vec<u32>> = ["larp.hlsl", "-T", profile, "-E", entry, "-HV", "2018", "-O3"].iter().map(|a| wide(a)).collect();
        for m in macros {
            args.push(wide("-D"));
            args.push(wide(m));
        }
        let ptrs: Vec<*const u32> = args.iter().map(|a| a.as_ptr()).collect();
        let buffer = Buffer { ptr: source.as_ptr(), size: source.len(), encoding: 0 };
        let mut result = 0usize;
        // SAFETY: IDxcCompiler3::Compile (slot 3), native convention, our arguments.
        let hr = unsafe {
            let f: extern "C" fn(usize, *const Buffer, *const *const u32, u32, usize, *const Guid, *mut usize) -> i32 =
                std::mem::transmute(slot(compiler, 3));
            f(compiler, &buffer, ptrs.as_ptr(), ptrs.len() as u32, 0, &IID_RESULT, &mut result)
        };
        if hr < 0 || result == 0 {
            return Err(format!("compile call failed {:#010x}", hr as u32));
        }
        let mut status = 0i32;
        let (mut errors, mut object) = (0usize, 0usize);
        // SAFETY: IDxcResult's GetStatus (3), GetResult (4), GetErrorBuffer (5).
        unsafe {
            let st: extern "C" fn(usize, *mut i32) -> i32 = std::mem::transmute(slot(result, 3));
            st(result, &mut status);
            let er: extern "C" fn(usize, *mut usize) -> i32 = std::mem::transmute(slot(result, 5));
            er(result, &mut errors);
            if status >= 0 {
                let ob: extern "C" fn(usize, *mut usize) -> i32 = std::mem::transmute(slot(result, 4));
                ob(result, &mut object);
            }
        }
        if status < 0 || object == 0 {
            let text = if errors != 0 { String::from_utf8_lossy(&bytes_of(errors)).into_owned() } else { String::new() };
            return Err(format!("{:#010x} {text}", status as u32));
        }
        Ok(bytes_of(object))
    }
}

/// D3DMetal's `D3D12CreateDevice`, its pipeline methods wrapped by the convert check
/// ([`super::convert_check`]).
#[unsafe(no_mangle)]
pub extern "win64" fn D3D12CreateDevice(adapter: usize, level: usize, iid: usize, out: usize) -> usize {
    static F: OnceLock<usize> = OnceLock::new();
    let f = *F.get_or_init(|| d3dmetal::get().ok().and_then(|d| d.sym("D3D12CreateDevice")).unwrap_or(0));
    if f == 0 {
        noted("D3D12CreateDevice: D3DMetal is not available");
        return E_NOINTERFACE;
    }
    // SAFETY: D3DMetal's export of this name (Microsoft x64 convention).
    let create: extern "win64" fn(usize, usize, usize, usize) -> usize = unsafe { std::mem::transmute(f) };
    let hr = create(adapter, level, iid, out);
    if (hr as i32) >= 0 && out != 0 {
        // SAFETY: the out pointer D3DMetal just filled.
        super::convert_check::hook(unsafe { *(out as *const usize) });
    }
    hr
}

// ---- kernel: Calvados' Win32 host ----

macro_rules! host_forward {
    ($($name:ident($($a:ident),*);)*) => {$(
        #[unsafe(no_mangle)]
        pub extern "win64" fn $name($($a: usize),*) -> usize {
            static F: OnceLock<usize> = OnceLock::new();
            let f = *F.get_or_init(|| {
                host::lookup(stringify!($name)).expect(concat!("the host implements ", stringify!($name)))
            });
            // SAFETY: the host's implementation of this Win32 function (Microsoft x64).
            let f: extern "win64" fn($(host_forward!(@word $a)),*) -> usize = unsafe { std::mem::transmute(f) };
            f($($a),*)
        }
    )*};
    (@word $a:ident) => { usize };
}

// `GetCurrentThread` and `GetCurrentProcess` are also names of old Carbon functions
// (CoreServices, ApplicationServices): defined here, the linker takes ours, not Apple's.
host_forward! {
    GetCurrentThread();
    GetCurrentProcess();
    AddVectoredExceptionHandler(first, handler);
    CloseHandle(h);
    CreateEventW(attributes, manual, initial, name);
    GetCurrentProcessId();
    GetCurrentThreadId();
    GetModuleFileNameW(module, buffer, size);
    GetModuleHandleExW(flags, name, out);
    GlobalMemoryStatusEx(status);
    LocalFree(memory);
    OpenThread(access, inherit, id);
    QueryPerformanceCounter(out);
    RtlCaptureStackBackTrace(skip, count, frames, hash);
    SetEvent(h);
    SetThreadPriority(thread, priority);
    VirtualAlloc(address, size, kind, protection);
    VirtualFree(address, size, kind);
    VirtualProtect(address, size, protection, old);
    VirtualQuery(address, info, size);
    WaitForSingleObject(h, ms);
}

/// `DiscardVirtualMemory`: the pages' content goes back to the system and the range stays
/// committed, its content undefined (`madvise(MADV_FREE)`); 0 (`ERROR_SUCCESS`) when done.
/// larp-gpu gives up streamed textures' pages with it once they are on the card
/// (`larp_gpu::streamed`).
#[unsafe(no_mangle)]
pub extern "win64" fn DiscardVirtualMemory(address: usize, size: usize) -> usize {
    // SAFETY: committed pages larp-gpu names, which nothing reads again until rewritten.
    let r = unsafe { libc::madvise(address as *mut libc::c_void, size, libc::MADV_FREE) };
    if r == 0 { 0 } else { 87 } // ERROR_INVALID_PARAMETER
}

/// `WaitOnAddress`: waits while the `size` bytes at `address` equal those at `compare`.
#[unsafe(no_mangle)]
pub extern "win64" fn WaitOnAddress(address: usize, compare: usize, size: usize, ms: usize) -> usize {
    unsafe extern "C" {
        fn os_sync_wait_on_address(addr: *mut c_void, value: u64, size: usize, flags: u32) -> i32;
        fn os_sync_wait_on_address_with_timeout(
            addr: *mut c_void,
            value: u64,
            size: usize,
            flags: u32,
            clock: u32,
            timeout_ns: u64,
        ) -> i32;
    }
    // SAFETY: the caller's two addresses of `size` readable bytes.
    let (now, want) = unsafe {
        match size {
            1 => (u64::from(*(address as *const u8)), u64::from(*(compare as *const u8))),
            2 => (u64::from(*(address as *const u16)), u64::from(*(compare as *const u16))),
            4 => (u64::from(*(address as *const u32)), u64::from(*(compare as *const u32))),
            _ => (*(address as *const u64), *(compare as *const u64)),
        }
    };
    if now != want {
        return TRUE;
    }
    if size < 4 {
        // os_sync waits on 4 or 8 bytes: a short sleep instead.
        std::thread::sleep(std::time::Duration::from_micros(50));
        return TRUE;
    }
    let ms = ms as u32;
    // SAFETY: an address of `size` (4 or 8) bytes the caller keeps alive.
    let r = unsafe {
        if ms == u32::MAX {
            os_sync_wait_on_address(address as *mut c_void, want, size, 0)
        } else {
            const OS_CLOCK_MACH_ABSOLUTE_TIME: u32 = 32;
            os_sync_wait_on_address_with_timeout(
                address as *mut c_void,
                want,
                size,
                0,
                OS_CLOCK_MACH_ABSOLUTE_TIME,
                u64::from(ms) * 1_000_000,
            )
        }
    };
    if r < 0 && std::io::Error::last_os_error().raw_os_error() == Some(libc::ETIMEDOUT) { FALSE } else { TRUE }
}

/// `WakeByAddressAll`.
#[unsafe(no_mangle)]
pub extern "win64" fn WakeByAddressAll(address: usize) {
    unsafe extern "C" {
        fn os_sync_wake_by_address_all(addr: *mut c_void, size: usize, flags: u32) -> i32;
    }
    // SAFETY: waking takes no access to the address; larp-gpu waits on 4 or 8 bytes,
    // and a wake of the 4-byte key reaches both.
    unsafe {
        os_sync_wake_by_address_all(address as *mut c_void, 4, 0);
        os_sync_wake_by_address_all(address as *mut c_void, 8, 0);
    }
}

// ---- modules: larp-gpu's view ----

const D3D12_MODULE: usize = 0x7ffd_0000_0010;
const SYNCH_MODULE: usize = 0x7ffd_0000_0020;
const NTDLL_MODULE: usize = 0x7ffd_0000_0030;

/// larp-gpu's module for a library name: D3DMetal's, the synchronisation API set, ntdll,
/// or none (vendor libraries are not there).
fn module_named(name: &str) -> usize {
    let n = name.to_ascii_lowercase();
    let n = n.rsplit(['\\', '/']).next().unwrap_or(&n).trim_end_matches(".dll");
    match n {
        "d3d12" | "d3d12core" | "_nvngx" | "nvngx" => {
            if d3dmetal::get().is_ok() {
                D3D12_MODULE
            } else {
                0
            }
        }
        "kernel32" | "kernelbase" => SYNCH_MODULE,
        _ if n.starts_with("api-ms-win-core-synch") => SYNCH_MODULE,
        "ntdll" => NTDLL_MODULE,
        _ => 0,
    }
}

#[unsafe(no_mangle)]
pub extern "win64" fn GetModuleHandleW(name: usize) -> usize {
    if name == 0 {
        // The executable: the title's image.
        return host_module_handle_w(0);
    }
    // SAFETY: a NUL-terminated UTF-16 name.
    module_named(&unsafe { wstr(name as *const u16) })
}

#[unsafe(no_mangle)]
pub extern "win64" fn GetModuleHandleA(name: usize) -> usize {
    if name == 0 {
        return host_module_handle_w(0);
    }
    // SAFETY: a NUL-terminated name.
    module_named(&unsafe { cstr(name as *const u8) })
}

fn host_module_handle_w(name: usize) -> usize {
    static F: OnceLock<usize> = OnceLock::new();
    let f = *F.get_or_init(|| host::lookup("GetModuleHandleW").expect("the host implements GetModuleHandleW"));
    // SAFETY: the host's GetModuleHandleW (Microsoft x64).
    let f: extern "win64" fn(usize) -> usize = unsafe { std::mem::transmute(f) };
    f(name)
}

#[unsafe(no_mangle)]
pub extern "win64" fn LoadLibraryW(name: usize) -> usize {
    let m = GetModuleHandleW(name);
    // A Windows DLL larp-gpu names by its path (AMD's FidelityFX runtime, `LARP_FSR_PATH`):
    // loaded by Calvados' PE loader, as the title's own DLLs are.
    if m == 0 && name != 0 {
        // SAFETY: a NUL-terminated UTF-16 name.
        let n = unsafe { wstr(name as *const u16) };
        if n.contains(['\\', '/']) {
            let h = crate::host::kernel::load_library_by_name(n.clone());
            if h != 0 {
                eprintln!("calvados: larp-gpu: {n} loaded by the PE loader");
                return h;
            }
        }
    }
    if m == 0 && name != 0 {
        // SAFETY: a NUL-terminated UTF-16 name.
        let n = unsafe { wstr(name as *const u16) };
        eprintln!("calvados: larp-gpu: {n} is not on macOS; the feature that wants it stays off");
    }
    m
}

#[unsafe(no_mangle)]
pub extern "win64" fn LoadLibraryExW(name: usize, _file: usize, _flags: usize) -> usize {
    LoadLibraryW(name)
}

/// Windows registry lookup (used by `larp_gpu::dlss::core_folders` to find NVIDIA driver
/// paths on Windows); returns `ERROR_FILE_NOT_FOUND` (2) on macOS so `dlss::load_core`
/// loads `_nvngx.dll` directly from D3DMetal.
#[unsafe(no_mangle)]
pub extern "win64" fn RegGetValueW(
    _hkey: usize,
    _subkey: usize,
    _value: usize,
    _flags: usize,
    _type: usize,
    _data: usize,
    _bytes: usize,
) -> usize {
    2 // ERROR_FILE_NOT_FOUND
}

#[unsafe(no_mangle)]
pub extern "win64" fn GetProcAddress(module: usize, name: usize) -> usize {
    if name < 0x10000 {
        return 0; // by ordinal: none of larp-gpu's
    }
    // SAFETY: a NUL-terminated procedure name.
    let n = unsafe { cstr(name as *const u8) };
    match module {
        D3D12_MODULE => d3dmetal::get().ok().and_then(|d| d.sym(&n)).unwrap_or(0),
        SYNCH_MODULE => match n.as_str() {
            "WaitOnAddress" => WaitOnAddress as *const () as usize,
            "WakeByAddressAll" => WakeByAddressAll as *const () as usize,
            _ => 0,
        },
        NTDLL_MODULE => 0, // not Wine (no `wine_get_version`), and nothing else is asked
        _ => {
            // A module of the title's (larp-gpu reads the title's own exports).
            static F: OnceLock<usize> = OnceLock::new();
            let f = *F.get_or_init(|| host::lookup("GetProcAddress").expect("the host implements GetProcAddress"));
            // SAFETY: the host's GetProcAddress (Microsoft x64).
            let f: extern "win64" fn(usize, usize) -> usize = unsafe { std::mem::transmute(f) };
            f(module, name)
        }
    }
}

// ---- windows: the Calvados window ----

static NEXT_WINDOW: AtomicUsize = AtomicUsize::new(0x0002_0000);
const MONITOR: usize = 0x3011;
const WS_OVERLAPPEDWINDOW_VISIBLE: usize = 0x10CF_0000;

/// A window larp-gpu makes for itself: a Calvados window.
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "win64" fn CreateWindowExW(
    _ex: usize,
    _class: usize,
    _name: usize,
    _style: usize,
    _x: usize,
    _y: usize,
    w: usize,
    h: usize,
    _parent: usize,
    _menu: usize,
    _instance: usize,
    _param: usize,
) -> usize {
    let hwnd = NEXT_WINDOW.fetch_add(0x10, Ordering::Relaxed);
    let (w, h) = (w as i32, h as i32);
    let (w, h) = if w > 0 && h > 0 { (w, h) } else { (1920, 1080) };
    super::create_window(hwnd, w, h);
    hwnd
}

#[unsafe(no_mangle)]
pub extern "win64" fn RegisterClassExW(_class: usize) -> usize {
    0xC001
}

#[unsafe(no_mangle)]
pub extern "win64" fn DefWindowProcW(_h: usize, _msg: usize, _w: usize, _l: usize) -> usize {
    0
}

/// No Win32 messages on macOS: a window thread's loop ends at once (as at WM_QUIT).
#[unsafe(no_mangle)]
pub extern "win64" fn GetMessageW(_msg: usize, _h: usize, _min: usize, _max: usize) -> usize {
    FALSE
}

#[unsafe(no_mangle)]
pub extern "win64" fn DispatchMessageW(_msg: usize) -> usize {
    0
}

#[unsafe(no_mangle)]
pub extern "win64" fn TranslateMessage(_msg: usize) -> usize {
    FALSE
}

#[unsafe(no_mangle)]
pub extern "win64" fn PostMessageW(_h: usize, _msg: usize, _w: usize, _l: usize) -> usize {
    TRUE
}

#[unsafe(no_mangle)]
pub extern "win64" fn ShowWindow(_h: usize, _cmd: usize) -> usize {
    TRUE
}

#[unsafe(no_mangle)]
pub extern "win64" fn IsWindow(h: usize) -> usize {
    usize::from(super::window(h).is_some_and(|w| w.hwnd == h))
}

#[unsafe(no_mangle)]
pub extern "win64" fn IsWindowVisible(h: usize) -> usize {
    IsWindow(h)
}

#[unsafe(no_mangle)]
pub extern "win64" fn IsIconic(_h: usize) -> usize {
    FALSE
}

#[unsafe(no_mangle)]
pub extern "win64" fn GetForegroundWindow() -> usize {
    super::window(0).map_or(0, |w| w.hwnd)
}

#[unsafe(no_mangle)]
pub extern "win64" fn SetForegroundWindow(_h: usize) -> usize {
    TRUE
}

/// The client area: the window's render size.
#[unsafe(no_mangle)]
pub extern "win64" fn GetClientRect(h: usize, rect: usize) -> usize {
    let Some(w) = super::window(h) else { return FALSE };
    let (width, height) = super::layer_size(w.layer);
    // SAFETY: the caller's RECT {left, top, right, bottom}.
    unsafe { std::ptr::copy_nonoverlapping([0, 0, width as i32, height as i32].as_ptr(), rect as *mut i32, 4) };
    TRUE
}

#[unsafe(no_mangle)]
pub extern "win64" fn AdjustWindowRect(_rect: usize, _style: usize, _menu: usize) -> usize {
    TRUE
}

#[unsafe(no_mangle)]
pub extern "win64" fn GetWindowLongPtrW(_h: usize, _index: usize) -> usize {
    WS_OVERLAPPEDWINDOW_VISIBLE
}

#[unsafe(no_mangle)]
pub extern "win64" fn SetWindowLongPtrW(_h: usize, _index: usize, _value: usize) -> usize {
    WS_OVERLAPPEDWINDOW_VISIBLE
}

#[unsafe(no_mangle)]
pub extern "win64" fn SetWindowPos(_h: usize, _after: usize, _x: usize, _y: usize, _w: usize, _hh: usize, _f: usize) -> usize {
    TRUE
}

/// WINDOWPLACEMENT: length, flags, showCmd (1, normal), positions, the normal rectangle.
#[unsafe(no_mangle)]
pub extern "win64" fn GetWindowPlacement(h: usize, placement: usize) -> usize {
    let (width, height) = super::window(h).map_or((0, 0), |w| super::layer_size(w.layer));
    let p = placement as *mut u32;
    // SAFETY: the caller's WINDOWPLACEMENT (44 bytes).
    unsafe {
        std::ptr::write_bytes(p.add(1), 0, 10);
        p.add(2).write(1);
        p.add(9).write(width);
        p.add(10).write(height);
    }
    TRUE
}

#[unsafe(no_mangle)]
pub extern "win64" fn SetWindowPlacement(_h: usize, _placement: usize) -> usize {
    TRUE
}

#[unsafe(no_mangle)]
pub extern "win64" fn SetWindowTextW(_h: usize, _text: usize) -> usize {
    TRUE
}

#[unsafe(no_mangle)]
pub extern "win64" fn InternalGetWindowText(_h: usize, buffer: usize, max: usize) -> usize {
    let text: Vec<u16> = super::WINDOW_TITLE.encode_utf16().take(max.saturating_sub(1)).collect();
    // SAFETY: the caller's buffer of `max` UTF-16 units.
    unsafe {
        std::ptr::copy_nonoverlapping(text.as_ptr(), buffer as *mut u16, text.len());
        (buffer as *mut u16).add(text.len()).write(0);
    }
    text.len()
}

/// Calls `callback(hwnd, param)` for each Calvados window until it answers FALSE.
#[unsafe(no_mangle)]
pub extern "win64" fn EnumWindows(callback: usize, param: usize) -> usize {
    // SAFETY: the caller's WNDENUMPROC (Microsoft x64).
    let f: extern "win64" fn(usize, usize) -> i32 = unsafe { std::mem::transmute(callback) };
    let mut hwnd = 0x0001_0000;
    while hwnd < NEXT_WINDOW.load(Ordering::Relaxed) {
        if IsWindow(hwnd) == TRUE && f(hwnd, param) == 0 {
            break;
        }
        hwnd += 0x10;
    }
    TRUE
}

#[unsafe(no_mangle)]
pub extern "win64" fn GetWindowThreadProcessId(_h: usize, pid: usize) -> usize {
    if pid != 0 {
        // SAFETY: the caller's out value.
        unsafe { (pid as *mut u32).write(std::process::id()) };
    }
    1
}

#[unsafe(no_mangle)]
pub extern "win64" fn LoadCursorW(_instance: usize, _name: usize) -> usize {
    0x0001_0003
}

#[unsafe(no_mangle)]
pub extern "win64" fn GetStockObject(_which: usize) -> usize {
    0x0001_0004
}

// ---- the display: the main screen ----

#[unsafe(no_mangle)]
pub extern "win64" fn MonitorFromWindow(_h: usize, _flags: usize) -> usize {
    MONITOR
}

/// MONITORINFO: size, the monitor and work rectangles, flags (primary).
#[unsafe(no_mangle)]
pub extern "win64" fn GetMonitorInfoW(_monitor: usize, info: usize) -> usize {
    let (w, h, _) = super::main_display();
    let p = info as *mut u32;
    // SAFETY: the caller's MONITORINFO (40 bytes) or MONITORINFOEXW.
    unsafe {
        for (i, v) in [0, 0, w, h, 0, 0, w, h, 1].into_iter().enumerate() {
            p.add(1 + i).write(v);
        }
    }
    TRUE
}

#[unsafe(no_mangle)]
pub extern "win64" fn GetDpiForMonitor(_monitor: usize, _kind: usize, x: usize, y: usize) -> usize {
    // SAFETY: the caller's two out values.
    unsafe {
        (x as *mut u32).write(96);
        (y as *mut u32).write(96);
    }
    S_OK
}

#[unsafe(no_mangle)]
pub extern "win64" fn SetThreadDpiAwarenessContext(_context: usize) -> usize {
    usize::MAX - 3 // DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2: "the previous context"
}

// ---- memory and threads ----

unsafe extern "C" {
    fn mach_task_self() -> u32;
    fn mach_vm_read_overwrite(task: u32, address: u64, size: u64, data: u64, out: *mut u64) -> i32;
    fn mach_vm_write(task: u32, address: u64, data: usize, count: u32) -> i32;
}

/// Reads our own memory without faulting: FALSE if a page is not there.
#[unsafe(no_mangle)]
pub extern "win64" fn ReadProcessMemory(_process: usize, base: usize, buffer: usize, size: usize, done: usize) -> usize {
    let mut out = 0u64;
    // SAFETY: a read into the caller's buffer of `size` bytes; the kernel checks the source.
    let r = unsafe { mach_vm_read_overwrite(mach_task_self(), base as u64, size as u64, buffer as u64, &mut out) };
    if done != 0 {
        // SAFETY: the caller's out value.
        unsafe { (done as *mut usize).write(if r == 0 { size } else { 0 }) };
    }
    usize::from(r == 0)
}

/// Writes our own memory without faulting or changing protections: an NTSTATUS.
#[unsafe(no_mangle)]
pub extern "win64" fn NtWriteVirtualMemory(_process: usize, base: usize, buffer: usize, size: usize, done: usize) -> usize {
    // SAFETY: the kernel checks the destination; the source is the caller's `size` bytes.
    let r = unsafe { mach_vm_write(mach_task_self(), base as u64, buffer, size as u32) };
    if done != 0 {
        // SAFETY: the caller's optional out value.
        unsafe { (done as *mut usize).write(if r == 0 { size } else { 0 }) };
    }
    if r == 0 { 0 } else { 0xC000_0005 } // STATUS_ACCESS_VIOLATION
}

#[unsafe(no_mangle)]
pub extern "win64" fn VirtualUnlock(_address: usize, _size: usize) -> usize {
    TRUE
}

/// No write watch on macOS: the call fails, and larp-gpu reads the memory instead.
#[unsafe(no_mangle)]
pub extern "win64" fn GetWriteWatch(_flags: usize, _base: usize, _size: usize, _out: usize, _count: usize, _gran: usize) -> usize {
    noted("GetWriteWatch: no write watch on macOS (answered as failed)");
    1
}

/// Every page asked about is resident (unified memory).
#[unsafe(no_mangle)]
pub extern "win64" fn K32QueryWorkingSetEx(_process: usize, entries: usize, size: usize) -> usize {
    let n = size / 16;
    for i in 0..n {
        // SAFETY: the caller's PSAPI_WORKING_SET_EX_INFORMATION array {address, attributes}.
        unsafe { (entries as *mut usize).add(i * 2 + 1).write(1) };
    }
    TRUE
}

/// PROCESS_MEMORY_COUNTERS with the resident size as the working set.
#[unsafe(no_mangle)]
pub extern "win64" fn K32GetProcessMemoryInfo(_process: usize, counters: usize, size: usize) -> usize {
    let resident = resident_bytes();
    let p = counters as *mut u8;
    // SAFETY: the caller's counters of `size` bytes: cb (u32), page faults (u32), then
    // the peak and current working set (two words).
    unsafe {
        std::ptr::write_bytes(p, 0, size);
        (p as *mut u32).write(size as u32);
        (p.add(8) as *mut usize).write(resident);
        (p.add(16) as *mut usize).write(resident);
    }
    TRUE
}

fn resident_bytes() -> usize {
    // SAFETY: an info query of our own task into a struct of the size given.
    unsafe {
        let mut info: libc::mach_task_basic_info = std::mem::zeroed();
        let mut count = (std::mem::size_of::<libc::mach_task_basic_info>() / 4) as u32;
        #[allow(deprecated)]
        let task = libc::mach_task_self();
        let r = libc::task_info(task, libc::MACH_TASK_BASIC_INFO, (&raw mut info).cast(), &mut count);
        if r == 0 { info.resident_size as usize } else { 0 }
    }
}

#[unsafe(no_mangle)]
pub extern "win64" fn K32GetMappedFileNameW(_process: usize, _address: usize, _buffer: usize, _size: usize) -> usize {
    0
}

#[unsafe(no_mangle)]
pub extern "win64" fn GetThreadDescription(_thread: usize, _out: usize) -> usize {
    E_NOTIMPL
}

#[unsafe(no_mangle)]
pub extern "win64" fn SetThreadInformation(_thread: usize, _class: usize, _info: usize, _size: usize) -> usize {
    TRUE
}

/// Streamline's signature check: unsigned (Streamline is not on macOS anyway).
#[unsafe(no_mangle)]
pub extern "win64" fn WinVerifyTrust(_hwnd: usize, _action: usize, _data: usize) -> usize {
    0x800B_0100 // TRUST_E_NOSIGNATURE
}
