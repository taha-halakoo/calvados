//! Apple's D3DMetal (the Game Porting Toolkit's Direct3D 12 on Metal) loaded into this
//! process, with Calvados as its host in place of Wine.
//!
//! D3DMetal's entry points and COM methods use the Microsoft x64 convention (`win64`).
//! Its host interfaces are Itanium C++ objects called with the SysV convention (`C`
//! here): D3DMetal keeps them in private globals (`GFXTOSInterface::Instance`,
//! `::Monitor`, `::Event`), which we find in the image's symbol table and fill. See
//! docs/calvados.md, "The host interfaces D3DMetal needs".

use std::ffi::{CString, c_void};
use std::path::PathBuf;
use std::sync::OnceLock;

use crate::gpu;
use crate::host::sync;

pub type Hresult = i32;

/// A loaded D3DMetal: the `dlopen` handle and where it came from.
pub struct D3dMetal {
    lib: usize,
    pub path: PathBuf,
}

static LOADED: OnceLock<Result<D3dMetal, String>> = OnceLock::new();

/// Where D3DMetal may be: `CALVADOS_D3DMETAL`, then the engines in `~/Games/engines`
/// (newest name first), then the Game Porting Toolkit app.
fn candidates() -> Vec<PathBuf> {
    let mut v = Vec::new();
    if let Some(p) = std::env::var_os("CALVADOS_D3DMETAL") {
        v.push(PathBuf::from(p));
    }
    if let Some(home) = std::env::var_os("HOME") {
        let engines = PathBuf::from(home).join("Games/engines");
        let mut dirs: Vec<PathBuf> =
            std::fs::read_dir(&engines).map(|r| r.flatten().map(|e| e.path()).collect()).unwrap_or_default();
        dirs.sort();
        dirs.reverse();
        for d in dirs {
            for sub in ["renderer/d3dmetal/external", "d3dmetal/external"] {
                v.push(d.join(sub).join("D3DMetal.framework/D3DMetal"));
            }
        }
    }
    v.push(PathBuf::from(
        "/Applications/Game Porting Toolkit.app/Contents/Resources/wine/lib/external/D3DMetal.framework/D3DMetal",
    ));
    v
}

/// D3DMetal, loaded once with Calvados installed as its host.
pub fn get() -> Result<&'static D3dMetal, String> {
    LOADED.get_or_init(load).as_ref().map_err(Clone::clone)
}

fn load() -> Result<D3dMetal, String> {
    let path = candidates().into_iter().find(|p| p.exists()).ok_or_else(|| {
        "D3DMetal not found: install the Game Porting Toolkit or set CALVADOS_D3DMETAL to D3DMetal.framework/D3DMetal"
            .to_owned()
    })?;
    let c = CString::new(path.as_os_str().as_encoded_bytes()).map_err(|e| e.to_string())?;
    // SAFETY: loading Apple's framework from the path found.
    let lib = unsafe { libc::dlopen(c.as_ptr(), libc::RTLD_NOW | libc::RTLD_LOCAL) } as usize;
    if lib == 0 {
        return Err(format!("dlopen {} failed", path.display()));
    }
    preload_dxc(&path);
    let d = D3dMetal { lib, path };
    let anchor = d.sym("D3D12CreateDevice").ok_or("D3DMetal exports no D3D12CreateDevice")?;
    for (name, object) in [
        ("__ZN15GFXTOSInterface8InstanceE", os_host()),
        ("__ZN15GFXTOSInterface7MonitorE", monitor_host()),
        ("__ZN15GFXTOSInterface5EventE", event_host()),
    ] {
        let slot = private_symbol(anchor, name).ok_or_else(|| format!("D3DMetal has no {name}"))?;
        // SAFETY: D3DMetal's host pointer global, in its writable data.
        unsafe { (slot as *mut usize).write(object) };
    }
    Ok(d)
}

/// D3DMetal's `D3DCompile` compiles through DXC, which its `libdxccontainer` loads as
/// `dlopen("libdxcompiler.dylib")`, a bare name only found when already loaded (Wine's
/// paths find it there). Loaded here by its path in the framework's resources, beside
/// `libdxccontainer`; without it `D3DCompile` throws `hlsl::Exception` and the process
/// aborts.
fn preload_dxc(d3dmetal: &std::path::Path) {
    let Some(framework) = d3dmetal.ancestors().find(|p| p.extension().is_some_and(|e| e == "framework")) else {
        return;
    };
    for at in ["Versions/A/Resources/libdxcompiler.dylib", "Resources/libdxcompiler.dylib"] {
        let path = framework.join(at);
        if !path.exists() {
            continue;
        }
        let Ok(c) = CString::new(path.as_os_str().as_encoded_bytes()) else { return };
        // SAFETY: loading Apple's DXC library from D3DMetal's own resources.
        if !unsafe { libc::dlopen(c.as_ptr(), libc::RTLD_NOW | libc::RTLD_GLOBAL) }.is_null() {
            return;
        }
    }
    eprintln!("calvados: D3DMetal's libdxcompiler.dylib not found beside it: D3DCompile will fail");
}

impl D3dMetal {
    /// An exported symbol of D3DMetal.
    pub fn sym(&self, name: &str) -> Option<usize> {
        let c = CString::new(name).ok()?;
        // SAFETY: a symbol lookup in the handle we opened.
        let p = unsafe { libc::dlsym(self.lib as *mut c_void, c.as_ptr()) } as usize;
        (p != 0).then_some(p)
    }

    /// An interface id D3DMetal exports (`IID_ID3D12Device`, ...).
    pub fn iid(&self, name: &str) -> usize {
        self.sym(name).unwrap_or_else(|| panic!("D3DMetal exports no {name}"))
    }
}

/// A non-exported symbol of the image containing `anchor`, from its own symbol table.
fn private_symbol(anchor: usize, name: &str) -> Option<usize> {
    const LC_SEGMENT_64: u32 = 0x19;
    const LC_SYMTAB: u32 = 0x2;
    const N_STAB: u8 = 0xe0;
    // SAFETY: `dladdr` on a function of a loaded image; the image's Mach-O headers and its
    // `__LINKEDIT` (symbol and string tables) are mapped for as long as it stays loaded.
    unsafe {
        let mut info: libc::Dl_info = std::mem::zeroed();
        if libc::dladdr(anchor as *const c_void, &mut info) == 0 {
            return None;
        }
        let header = info.dli_fbase as usize;
        let ncmds = *((header + 16) as *const u32);
        let mut p = header + 32;
        let (mut text, mut le_vm, mut le_off) = (0u64, 0u64, 0u64);
        let mut symtab = None;
        for _ in 0..ncmds {
            let cmd = *(p as *const u32);
            let size = *((p + 4) as *const u32) as usize;
            if cmd == LC_SEGMENT_64 {
                let seg = std::slice::from_raw_parts((p + 8) as *const u8, 16);
                let vmaddr = *((p + 24) as *const u64);
                let fileoff = *((p + 40) as *const u64);
                if seg.starts_with(b"__TEXT\0") {
                    text = vmaddr;
                } else if seg.starts_with(b"__LINKEDIT\0") {
                    le_vm = vmaddr;
                    le_off = fileoff;
                }
            } else if cmd == LC_SYMTAB {
                symtab = Some((*((p + 8) as *const u32), *((p + 12) as *const u32), *((p + 16) as *const u32)));
            }
            p += size;
        }
        let (symoff, nsyms, stroff) = symtab?;
        let slide = header as u64 - text;
        let linkedit = slide + le_vm - le_off;
        let syms = (linkedit + u64::from(symoff)) as usize;
        let strs = (linkedit + u64::from(stroff)) as usize;
        for i in 0..nsyms as usize {
            let n = syms + i * 16;
            let strx = *(n as *const u32) as usize;
            let ty = *((n + 4) as *const u8);
            let value = *((n + 8) as *const u64);
            if ty & N_STAB != 0 || value == 0 {
                continue;
            }
            let s = std::ffi::CStr::from_ptr((strs + strx) as *const std::ffi::c_char);
            if s.to_bytes() == name.as_bytes() {
                return Some((slide + value) as usize);
            }
        }
        None
    }
}

// ---- host objects: {vtable}, slot 0 Version(), slots 1-2 destructors ----

fn object(vtable: Vec<usize>) -> usize {
    let vt: &'static [usize] = Box::leak(vtable.into_boxed_slice());
    Box::leak(Box::new(vt.as_ptr())) as *const *const usize as usize
}

extern "C" fn nop(_this: usize) {}

extern "C" fn unexpected(_this: usize) -> usize {
    eprintln!("calvados: D3DMetal called a host interface method Calvados does not provide");
    crate::progress::panel("an unprovided D3DMetal host method");
    std::process::exit(7)
}

// The OS instance, version 1: D3DMetal then uses only its swap-chain slot (6).
fn os_host() -> usize {
    extern "C" fn version(_this: usize) -> u64 {
        1
    }
    extern "C" fn swapchain(_this: usize, _version: usize, _x: usize) -> usize {
        static SWAPCHAIN: OnceLock<usize> = OnceLock::new();
        *SWAPCHAIN.get_or_init(swapchain_host)
    }
    let u = unexpected as *const () as usize;
    object(vec![version as *const () as usize, nop as *const () as usize, nop as *const () as usize, u, u, u, swapchain as *const () as usize, u, u, u, u, u, u, u])
}

/// DXGI format to MTLPixelFormat for the window's layer (0: leave it).
fn layer_format(dxgi: u32) -> usize {
    match dxgi {
        87 => 80,  // B8G8R8A8_UNORM -> BGRA8Unorm
        91 => 81,  // B8G8R8A8_UNORM_SRGB -> BGRA8Unorm_sRGB
        28 => 70,  // R8G8B8A8_UNORM -> RGBA8Unorm
        29 => 71,  // R8G8B8A8_UNORM_SRGB -> RGBA8Unorm_sRGB
        24 => 90,  // R10G10B10A2_UNORM -> RGB10A2Unorm
        10 => 115, // R16G16B16A16_FLOAT -> RGBA16Float
        _ => 0,
    }
}

// Swap-chain callbacks, version 4: windows are Calvados' AppKit windows.
fn swapchain_host() -> usize {
    extern "C" fn version(_this: usize) -> u64 {
        4
    }
    extern "C" fn initialize(_this: usize, hwnd: usize, desc: *const u32, res: *mut u8) -> bool {
        let Some(w) = gpu::window(hwnd) else {
            eprintln!("calvados: D3DMetal swap chain for window {hwnd:#x}, which does not exist");
            return false;
        };
        // SAFETY: a DXGI_SWAP_CHAIN_DESC1 (Width, Height, Format, ...).
        let (mut width, mut height, format) = unsafe { (*desc, *desc.add(1), *desc.add(2)) };
        if width == 0 || height == 0 {
            (width, height) = gpu::layer_size(w.layer);
        }
        gpu::configure_layer(w.layer, layer_format(format), width, height);
        // SAFETY: a D3D12_RESOURCE_DESC for the back buffers: Width (+0x10), Height
        // (+0x18) and Format (+0x20) are what D3DMetal reads.
        unsafe {
            (res.add(0x10) as *mut u64).write_unaligned(u64::from(width));
            (res.add(0x18) as *mut u32).write_unaligned(height);
            (res.add(0x20) as *mut u32).write_unaligned(if format == 0 { 87 } else { format });
        }
        true
    }
    extern "C" fn view(_this: usize, hwnd: usize) -> usize {
        gpu::window(hwnd).map_or(0, |w| w.view)
    }
    extern "C" fn drawable(_this: usize, hwnd: usize) -> *mut c_void {
        gpu::window(hwnd).map_or(std::ptr::null_mut(), |w| gpu::next_drawable(w.layer))
    }
    extern "C" fn resize_window(_this: usize, _hwnd: usize, _w: u32, _h: u32) -> bool {
        true
    }
    extern "C" fn resize_backing(_this: usize, hwnd: usize, w: u32, h: u32, format: u32) -> bool {
        if let Some(win) = gpu::window(hwnd) {
            gpu::configure_layer(win.layer, layer_format(format), w, h);
        }
        true
    }
    extern "C" fn yes(_this: usize) -> bool {
        true
    }
    extern "C" fn find_window(_this: usize, _desc: usize) -> usize {
        gpu::window(0).map_or(0, |w| w.hwnd)
    }
    object(vec![
        version as *const () as usize,
        nop as *const () as usize,
        nop as *const () as usize,
        initialize as *const () as usize,
        view as *const () as usize,
        drawable as *const () as usize,
        resize_window as *const () as usize,
        resize_backing as *const () as usize,
        yes as *const () as usize, // SetFullscreen: the window stays a window
        yes as *const () as usize, // Present
        find_window as *const () as usize,
    ])
}

// Monitor, version 2: the main display, as \\.\DISPLAY1.
fn monitor_host() -> usize {
    const MONITOR: usize = 0x3011;
    extern "C" fn version(_this: usize) -> u64 {
        2
    }
    extern "C" fn info(_this: usize, index: u32, out: *mut u32) -> bool {
        if index > 0 {
            return false;
        }
        let (w, h, hz) = gpu::main_display();
        // SAFETY: a MonitorInfo {u64 handle; u32 hz, w, h, w, h, pad}.
        unsafe {
            (out as *mut usize).write_unaligned(MONITOR);
            for (i, v) in [hz, w, h, w, h, 0].into_iter().enumerate() {
                out.add(2 + i).write(v);
            }
        }
        true
    }
    extern "C" fn mode(_this: usize, _monitor: usize, _device: usize, index: u32, out: *mut u32) -> bool {
        if !matches!(index, 0 | 0xffff_ffff | 0xffff_fffe) {
            return false;
        }
        let (w, h, hz) = gpu::main_display();
        // SAFETY: a DisplayModeInfo {bpp, width, height, refresh numerator, denominator}.
        unsafe {
            for (i, v) in [32, w, h, hz * 1000, 1000].into_iter().enumerate() {
                out.add(i).write(v);
            }
        }
        true
    }
    extern "C" fn description(_this: usize, _monitor: usize, out: *mut u32) -> bool {
        let (w, h, _) = gpu::main_display();
        // SAFETY: a MonitorDescription {top, left, right, bottom, wchar device[32]}.
        unsafe {
            for (i, v) in [0, 0, w, h].into_iter().enumerate() {
                out.add(i).write(v);
            }
            let name = out.add(4) as *mut u16;
            std::ptr::write_bytes(name, 0, 32);
            for (i, c) in r"\\.\DISPLAY1".encode_utf16().enumerate() {
                name.add(i).write(c);
            }
        }
        true
    }
    extern "C" fn change(_this: usize) -> bool {
        false
    }
    object(vec![
        version as *const () as usize,
        nop as *const () as usize,
        nop as *const () as usize,
        info as *const () as usize,
        mode as *const () as usize,
        description as *const () as usize,
        change as *const () as usize,
    ])
}

// Events, version 3: Calvados' kernel objects, so the title's own event handles work.
fn event_host() -> usize {
    extern "C" fn version(_this: usize) -> u64 {
        3
    }
    extern "C" fn create_event(_this: usize, flags: u32, initial: bool) -> usize {
        sync::create_event(flags == 1, initial)
    }
    extern "C" fn set(_this: usize, h: usize) -> bool {
        sync::signal_event(h);
        true
    }
    extern "C" fn clear(_this: usize, h: usize) -> bool {
        sync::reset_event(h);
        true
    }
    extern "C" fn pulse(_this: usize, h: usize) -> bool {
        sync::signal_event(h);
        sync::reset_event(h);
        true
    }
    extern "C" fn close(_this: usize, h: usize) -> bool {
        sync::close(h);
        true
    }
    extern "C" fn create_semaphore(_this: usize, initial: u32, max: u32) -> usize {
        sync::create_semaphore(initial as i32, max as i32)
    }
    extern "C" fn wait_semaphore(_this: usize, h: usize, ms: u64) -> u32 {
        sync::wait(h, u32::try_from(ms).unwrap_or(u32::MAX))
    }
    extern "C" fn signal_semaphore(_this: usize, h: usize, n: u32) -> bool {
        sync::release_semaphore(h, n as i32)
    }
    extern "C" fn duplicate(_this: usize, h: usize) -> usize {
        sync::duplicate(h)
    }
    extern "C" fn dispatch(_this: usize, f: extern "C" fn(*const c_void), _async: bool, data: *const c_void, _size: u32) {
        f(data);
    }
    object(vec![
        version as *const () as usize,
        nop as *const () as usize,
        nop as *const () as usize,
        create_event as *const () as usize,
        set as *const () as usize,
        clear as *const () as usize,
        pulse as *const () as usize,
        close as *const () as usize,
        create_semaphore as *const () as usize,
        wait_semaphore as *const () as usize,
        signal_semaphore as *const () as usize,
        close as *const () as usize, // CloseSemaphore
        duplicate as *const () as usize,
        duplicate as *const () as usize, // DuplicateSemaphore
        dispatch as *const () as usize,
    ])
}

// ---- calling D3D12 / DXGI (COM, win64) ----

/// Method `slot` of COM object `obj`.
///
/// # Safety
/// `obj` is a live COM object with at least `slot + 1` methods.
pub unsafe fn method(obj: usize, slot: usize) -> usize {
    // SAFETY: per the contract.
    unsafe { *(*(obj as *const *const usize)).add(slot) }
}

/// The D3D12 device and direct queue D3DMetal made for the title.
pub struct Gpu {
    pub device: usize,
    pub queue: usize,
    pub factory: usize,
}

static GPU: OnceLock<Result<Gpu, String>> = OnceLock::new();

/// D3DMetal's device and queue (made once).
pub fn gpu() -> Result<&'static Gpu, String> {
    GPU.get_or_init(make_gpu).as_ref().map_err(Clone::clone)
}

fn check(hr: Hresult, what: &str) -> Result<(), String> {
    if hr < 0 { Err(format!("{what} failed (hr {:#010x})", hr as u32)) } else { Ok(()) }
}

fn make_gpu() -> Result<Gpu, String> {
    let d = get()?;
    let (mut device, mut queue, mut factory) = (0usize, 0usize, 0usize);
    // SAFETY: D3DMetal's exports and COM methods (win64) with valid out pointers; the
    // slot numbers are ID3D12Device's and IDXGIFactory's.
    unsafe {
        let create: extern "win64" fn(usize, u32, usize, *mut usize) -> Hresult =
            std::mem::transmute(d.sym("D3D12CreateDevice").ok_or("no D3D12CreateDevice")?);
        check(create(0, 0xc000, d.iid("IID_ID3D12Device"), &mut device), "D3D12CreateDevice")?;
        let desc = [0u32; 4]; // DIRECT, normal priority
        let create_queue: extern "win64" fn(usize, *const u32, usize, *mut usize) -> Hresult =
            std::mem::transmute(method(device, 8));
        check(create_queue(device, desc.as_ptr(), d.iid("IID_ID3D12CommandQueue"), &mut queue), "CreateCommandQueue")?;
        let create_factory: extern "win64" fn(u32, usize, *mut usize) -> Hresult =
            std::mem::transmute(d.sym("CreateDXGIFactory2").ok_or("no CreateDXGIFactory2")?);
        check(create_factory(0, d.iid("IID_IDXGIFactory4"), &mut factory), "CreateDXGIFactory2")?;
    }
    Ok(Gpu { device, queue, factory })
}

/// Shows Calvados' first frame in window `hwnd`: a swap chain on it, cleared to `rgba` and
/// presented `frames` times. This is the whole D3D12 path the title's frames will take
/// (device, queue, swap chain, command list, present into the AppKit window).
pub fn present_host_frame(hwnd: usize, rgba: [f32; 4], frames: u32) -> Result<(u32, u32), String> {
    let d = get()?;
    let g = gpu()?;
    let w = gpu::window(hwnd).ok_or("the title has no window")?;
    let (width, height) = gpu::layer_size(w.layer);
    let (mut sc, mut sc3, mut alloc, mut list, mut heap, mut fence) = (0usize, 0, 0, 0, 0, 0);
    let mut bufs = [0usize; 2];
    // SAFETY: D3DMetal COM methods (win64) on objects it made, with valid in/out pointers;
    // slot numbers are those of the D3D12 and DXGI interfaces named beside them.
    unsafe {
        // DXGI_SWAP_CHAIN_DESC1: Width, Height, Format (B8G8R8A8), Stereo, Sample {1, 0},
        // BufferUsage (render target output), BufferCount, Scaling, SwapEffect (flip discard),
        // AlphaMode, Flags.
        let desc: [u32; 12] = [width, height, 87, 0, 1, 0, 0x20, 2, 0, 4, 0, 0];
        let for_hwnd: extern "win64" fn(usize, usize, usize, *const u32, usize, usize, *mut usize) -> Hresult =
            std::mem::transmute(method(g.factory, 15));
        check(for_hwnd(g.factory, g.queue, hwnd, desc.as_ptr(), 0, 0, &mut sc), "CreateSwapChainForHwnd")?;
        let qi: extern "win64" fn(usize, usize, *mut usize) -> Hresult = std::mem::transmute(method(sc, 0));
        check(qi(sc, d.iid("IID_IDXGISwapChain3"), &mut sc3), "IDXGISwapChain3")?;
        let mk_alloc: extern "win64" fn(usize, u32, usize, *mut usize) -> Hresult = std::mem::transmute(method(g.device, 9));
        check(mk_alloc(g.device, 0, d.iid("IID_ID3D12CommandAllocator"), &mut alloc), "CreateCommandAllocator")?;
        let mk_list: extern "win64" fn(usize, u32, u32, usize, usize, usize, *mut usize) -> Hresult =
            std::mem::transmute(method(g.device, 12));
        check(mk_list(g.device, 0, 0, alloc, 0, d.iid("IID_ID3D12GraphicsCommandList"), &mut list), "CreateCommandList")?;
        let close: extern "win64" fn(usize) -> Hresult = std::mem::transmute(method(list, 9));
        close(list);
        let heap_desc = [2u32, 2, 0, 0]; // RTV, 2 descriptors
        let mk_heap: extern "win64" fn(usize, *const u32, usize, *mut usize) -> Hresult =
            std::mem::transmute(method(g.device, 14));
        check(mk_heap(g.device, heap_desc.as_ptr(), d.iid("IID_ID3D12DescriptorHeap"), &mut heap), "CreateDescriptorHeap")?;
        let mk_fence: extern "win64" fn(usize, u64, u32, usize, *mut usize) -> Hresult =
            std::mem::transmute(method(g.device, 36));
        check(mk_fence(g.device, 0, 0, d.iid("IID_ID3D12Fence"), &mut fence), "CreateFence")?;
        let increment: extern "win64" fn(usize, u32) -> u32 = std::mem::transmute(method(g.device, 15));
        let inc = u64::from(increment(g.device, 2));
        let heap_start: extern "win64" fn(usize, *mut u64) = std::mem::transmute(method(heap, 9));
        let mut base = 0u64;
        heap_start(heap, &mut base);
        let get_buffer: extern "win64" fn(usize, u32, usize, *mut usize) -> Hresult = std::mem::transmute(method(sc, 9));
        let mk_rtv: extern "win64" fn(usize, usize, usize, u64) = std::mem::transmute(method(g.device, 20));
        for (i, b) in bufs.iter_mut().enumerate() {
            check(get_buffer(sc, i as u32, d.iid("IID_ID3D12Resource"), b), "GetBuffer")?;
            mk_rtv(g.device, *b, 0, base + i as u64 * inc);
        }
        let index: extern "win64" fn(usize) -> u32 = std::mem::transmute(method(sc3, 36));
        let reset_alloc: extern "win64" fn(usize) -> Hresult = std::mem::transmute(method(alloc, 8));
        let reset_list: extern "win64" fn(usize, usize, usize) -> Hresult = std::mem::transmute(method(list, 10));
        let barrier: extern "win64" fn(usize, u32, *const u8) = std::mem::transmute(method(list, 26));
        let clear: extern "win64" fn(usize, u64, *const f32, u32, usize) = std::mem::transmute(method(list, 48));
        let execute: extern "win64" fn(usize, u32, *const usize) = std::mem::transmute(method(g.queue, 10));
        let present: extern "win64" fn(usize, u32, u32) -> Hresult = std::mem::transmute(method(sc, 8));
        let signal: extern "win64" fn(usize, usize, u64) -> Hresult = std::mem::transmute(method(g.queue, 14));
        let completed: extern "win64" fn(usize) -> u64 = std::mem::transmute(method(fence, 8));
        for frame in 1..=u64::from(frames) {
            let i = index(sc3) as usize;
            reset_alloc(alloc);
            reset_list(list, alloc, 0);
            // D3D12_RESOURCE_BARRIER (transition): type, flags, resource, subresource, before, after.
            let mut b = [0u8; 32];
            b[8..16].copy_from_slice(&bufs[i].to_le_bytes());
            b[16..20].copy_from_slice(&0xffff_ffffu32.to_le_bytes());
            b[20..24].copy_from_slice(&0u32.to_le_bytes()); // PRESENT
            b[24..28].copy_from_slice(&4u32.to_le_bytes()); // RENDER_TARGET
            barrier(list, 1, b.as_ptr());
            clear(list, base + i as u64 * inc, rgba.as_ptr(), 0, 0);
            b[20..24].copy_from_slice(&4u32.to_le_bytes());
            b[24..28].copy_from_slice(&0u32.to_le_bytes());
            barrier(list, 1, b.as_ptr());
            close(list);
            execute(g.queue, 1, &list);
            check(present(sc, 1, 0), "Present")?;
            signal(g.queue, fence, frame);
            while completed(fence) < frame {
                std::thread::sleep(std::time::Duration::from_micros(200));
            }
        }
    }
    Ok((width, height))
}
