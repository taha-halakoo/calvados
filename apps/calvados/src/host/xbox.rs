//! The Xbox system layer on macOS, ported from larp-hle: XMem (the console's
//! memory manager) on Mach VM, and `d3d12_xs`'s virtual-memory setup.
//!
//! Console memory differs from Windows' in two ways that matter here:
//! - placement: title memory lives between 4 GiB and 2^40 (or below 4 GiB
//!   for 32-bit memory), at 64 KiB or 2 MiB alignment. Mach's
//!   `mach_vm_map(VM_FLAGS_ANYWHERE)` searches upward from a hint, which is
//!   exactly that.
//! - physical pages: the title allocates 64 KiB pages and maps them where it
//!   likes, more than once if it wants (aliasing, used for GPU heaps). Each
//!   allocation is one Mach memory entry; mapping a page is `mach_vm_map` of
//!   that entry at a fixed address. Unmapping puts back an empty reservation.
#![allow(non_snake_case)]

use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{LazyLock, Mutex};

use super::{Bool, FALSE, TRUE};
use crate::exports;

pub fn exports() -> Vec<super::Export> {
    exports![
        D3D12ConfigureVirtualMemoryX,
        XMemVirtualAlloc, XMemVirtualQuery, XMemAlloc, XMemFree, XMemAllocDefault, XMemFreeDefault,
        XMemIsToolsMemAvailable, XMemAllocatePhysicalPages, XMemFreePhysicalPages, XMemMapPhysicalPages,
        XMemMapPhysicalPagesScatter, XMemGetWorkingSetStatistics, XMemTransferMemory,
    ]
}

// ---- Mach VM ----

type KernReturn = i32;
type MachPort = u32;

unsafe extern "C" {
    static mach_task_self_: MachPort;
    fn mach_vm_map(
        task: MachPort,
        address: *mut u64,
        size: u64,
        mask: u64,
        flags: i32,
        object: MachPort,
        offset: u64,
        copy: u32,
        cur: i32,
        max: i32,
        inherit: u32,
    ) -> KernReturn;
    fn mach_make_memory_entry_64(
        task: MachPort,
        size: *mut u64,
        offset: u64,
        permission: i32,
        handle: *mut MachPort,
        parent: MachPort,
    ) -> KernReturn;
    fn mach_vm_deallocate(task: MachPort, address: u64, size: u64) -> KernReturn;
    fn mach_port_deallocate(task: MachPort, name: MachPort) -> KernReturn;
}

const VM_FLAGS_FIXED: i32 = 0;
const VM_FLAGS_ANYWHERE: i32 = 1;
const VM_FLAGS_OVERWRITE: i32 = 0x4000;
const VM_PROT_NONE: i32 = 0;
const VM_PROT_RW: i32 = 3;
const VM_PROT_ALL: i32 = 7;
const VM_INHERIT_NONE: u32 = 2;
const MAP_MEM_NAMED_CREATE: i32 = 0x20000;

fn task() -> MachPort {
    // SAFETY: the process's own task port, set before main.
    unsafe { mach_task_self_ }
}

/// Anonymous memory somewhere in `[lowest, highest]`, aligned to `align`, with `prot`.
fn place(size: usize, lowest: usize, highest: usize, align: usize, prot: i32) -> Option<usize> {
    let mut at = lowest.max(0x10000) as u64;
    // SAFETY: anonymous memory placed by the kernel at or above the hint.
    let r = unsafe {
        mach_vm_map(task(), &mut at, size as u64, (align - 1) as u64, VM_FLAGS_ANYWHERE, 0, 0, 0, prot, VM_PROT_ALL, VM_INHERIT_NONE)
    };
    if r != 0 {
        return None;
    }
    if at as usize + size - 1 > highest {
        // SAFETY: undo the mapping that landed outside the range.
        unsafe { mach_vm_deallocate(task(), at, size as u64) };
        return None;
    }
    Some(at as usize)
}

// ---- XMem ----

const MIB: usize = 1 << 20;
const PAGE: usize = 64 << 10;
const MEM_COMMIT: u32 = 0x1000;
const MEM_RESERVE: u32 = 0x2000;
const MEM_REPLACE_PLACEHOLDER: u32 = 0x4000;
const PAGES_2M: u32 = 0x2000_0000;
const PAGES_64K_BIT: u32 = 0x40_0000;
const PAGES_64K: u32 = PAGES_2M | PAGES_64K_BIT;
const HOST_PROTECTION: u32 = 0x1ff;
const GRAPHICS: u64 = 3;
const ADDRESS_32BIT: u64 = 4;
const ALLOC_32BIT: u64 = 1 << 33;
const ALIGNMENT_SHIFT: u64 = 24;

/// The addresses XMem `flags` allow (larp decision 0001): below 4 GiB for
/// 32-bit memory, else from 4 GiB up to 2^(47 - field) - 1 (field at bit 12),
/// or 2^40 - 1 without one.
fn address_range(flags: u64) -> (usize, usize) {
    let bits = match (flags & ADDRESS_32BIT, flags >> 12 & 7) {
        (0, 0) => 40,
        (0, field) => 47 - field,
        _ => return (0x10000, u32::MAX as usize),
    };
    (1 << 32, (1usize << bits) - 1)
}

pub(crate) extern "win64" fn XMemVirtualAlloc(base: usize, size: usize, kind: u32, flags: u64, protect: u32) -> usize {
    if size == 0 {
        return 0;
    }
    let prot = match protect & HOST_PROTECTION {
        0 => libc::PROT_NONE,
        p => super::memory::prot(p),
    };
    let placeholder = kind & PAGES_64K == PAGES_64K && kind & MEM_COMMIT == 0;
    if base != 0 {
        if kind & MEM_REPLACE_PLACEHOLDER != 0 {
            // A placeholder the title split off (`VirtualFree` with
            // MEM_PRESERVE_PLACEHOLDER): already reserved here; committed if asked.
            if kind & MEM_COMMIT != 0 {
                // SAFETY: commits pages of the title's reservation.
                let ok = unsafe { libc::mprotect(base as *mut libc::c_void, size, prot) } == 0;
                if ok {
                    larp_gpu::regions::reserved(base, size, kind, flags, protect, true);
                    return base;
                }
                return 0;
            }
            larp_gpu::regions::reserved(base, size, kind, flags, protect, true);
            return base;
        }
        if kind & MEM_COMMIT != 0 {
            // SAFETY: commits pages of the title's reservation.
            let ok = unsafe { libc::mprotect(base as *mut libc::c_void, size, prot) } == 0;
            if ok {
                larp_gpu::regions::reserved(base, size, kind, flags, protect, true);
                return base;
            }
            return 0;
        }
        // A reservation at the title's address.
        let mut at = base as u64;
        // SAFETY: anonymous memory at a fixed, free address.
        let r = unsafe {
            mach_vm_map(task(), &mut at, size as u64, 0, VM_FLAGS_FIXED, 0, 0, 0, VM_PROT_NONE, VM_PROT_ALL, VM_INHERIT_NONE)
        };
        if r != 0 {
            return 0;
        }
        super::memory::register(base, size, protect, false);
        larp_gpu::regions::reserved(base, size, kind, flags, protect, true);
        return base;
    }
    let (lowest, highest) = address_range(flags);
    let align = if kind & PAGES_64K == PAGES_2M { 2 * MIB } else { PAGE };
    let commit = kind & MEM_COMMIT != 0 && !placeholder;
    let want = if commit { prot } else { VM_PROT_NONE };
    // 32-bit memory comes from the arena reserved for it at startup (`super::low`).
    let low = if highest <= u32::MAX as usize { super::low::allocate(size, align, want) } else { None };
    let Some(at) = low.or_else(|| place(size, lowest, highest, align, want)) else {
        crate::thread::set_last_error(8); // ERROR_NOT_ENOUGH_MEMORY
        return 0;
    };
    super::memory::register(at, size, protect, commit);
    larp_gpu::regions::reserved(at, size, kind, flags, protect, false);
    at
}

/// MEMORY_BASIC_INFORMATION, then the XMem flags and tag.
extern "win64" fn XMemVirtualQuery(addr: usize, out: *mut u8, len: usize) -> usize {
    let n = super::memory::query_into(addr, out);
    if len >= n + 16 {
        // SAFETY: the caller's larger structure: flags (graphics: all memory is GPU-reachable here) and tag.
        unsafe {
            (out.add(n) as *mut u64).write_unaligned(GRAPHICS);
            (out.add(n + 8) as *mut u64).write_unaligned(0);
        }
        return n + 16;
    }
    n
}

type AllocRoutine = extern "win64" fn(usize, u64) -> usize;
type FreeRoutine = extern "win64" fn(usize, u64);

/// The title's `__XMemAllocationHooks__` export: its allocate and free routines.
fn hooks() -> [usize; 2] {
    static AT: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    let at = *AT.get_or_init(|| {
        crate::modules::all()
            .into_iter()
            .find(|m| !m.is_dll())
            .and_then(|m| crate::modules::export(m, "__XMemAllocationHooks__"))
            .unwrap_or(0)
    });
    if at == 0 {
        return [0; 2];
    }
    // SAFETY: the export is two routine pointers.
    unsafe { (at as *const [usize; 2]).read_unaligned() }
}

pub(crate) extern "win64" fn XMemAlloc(size: usize, attributes: u64) -> usize {
    match hooks()[0] {
        0 => XMemAllocDefault(size, attributes),
        hook => {
            // SAFETY: the title's own allocation routine.
            let f: AllocRoutine = unsafe { std::mem::transmute(hook) };
            f(size, attributes)
        }
    }
}

pub(crate) extern "win64" fn XMemFree(address: usize, attributes: u64) {
    match hooks()[1] {
        0 => XMemFreeDefault(address, attributes),
        hook => {
            // SAFETY: the title's own free routine.
            let f: FreeRoutine = unsafe { std::mem::transmute(hook) };
            f(address, attributes)
        }
    }
}

const HEADER: usize = 16;

extern "win64" fn XMemAllocDefault(size: usize, attributes: u64) -> usize {
    if attributes & ALLOC_32BIT != 0 {
        return XMemVirtualAlloc(0, size, MEM_RESERVE | MEM_COMMIT, GRAPHICS | ADDRESS_32BIT, 0x04);
    }
    let align = 1usize << (attributes >> ALIGNMENT_SHIFT & 0x1f).max(4);
    let Ok(layout) = std::alloc::Layout::from_size_align(size.saturating_add(align), align) else { return 0 };
    // SAFETY: a non-zero layout.
    let block = unsafe { std::alloc::alloc(layout) };
    if block.is_null() {
        return 0;
    }
    // SAFETY: the block holds `align` bytes (at least the header) before the user's `size` bytes.
    unsafe {
        let user = block.add(align);
        (user.sub(HEADER) as *mut [usize; 2]).write_unaligned([layout.size(), align]);
        user as usize
    }
}

extern "win64" fn XMemFreeDefault(address: usize, attributes: u64) {
    if address == 0 {
        return;
    }
    if attributes & ALLOC_32BIT != 0 {
        super::memory::release(address);
        return;
    }
    // SAFETY: a block from XMemAllocDefault: the header holds its layout.
    unsafe {
        let user = address as *mut u8;
        let [size, align] = (user.sub(HEADER) as *const [usize; 2]).read_unaligned();
        std::alloc::dealloc(user.sub(align), std::alloc::Layout::from_size_align_unchecked(size, align));
    }
}

extern "win64" fn XMemIsToolsMemAvailable() -> Bool {
    FALSE
}

// ---- physical pages ----

struct Physical {
    /// page number -> (memory entry, offset in it)
    pages: HashMap<usize, (MachPort, u64)>,
    next: usize,
}

static PHYSICAL: LazyLock<Mutex<Physical>> = LazyLock::new(|| Mutex::new(Physical { pages: HashMap::new(), next: 0x10_0000 }));
/// Page numbers step by the 4 KiB frames in a 64 KiB page, like the console's.
const FRAMES: usize = PAGE >> 12;

extern "win64" fn XMemAllocatePhysicalPages(_flags: u64, count: *mut usize, pages: *mut usize) -> Bool {
    if count.is_null() || pages.is_null() {
        return FALSE;
    }
    // SAFETY: the caller's count.
    let n = unsafe { count.read_unaligned() };
    let Some(size) = n.checked_mul(PAGE).filter(|&s| s > 0) else { return FALSE };
    let mut len = size as u64;
    let mut entry: MachPort = 0;
    // SAFETY: a new named memory entry of `size` bytes.
    let r = unsafe { mach_make_memory_entry_64(task(), &mut len, 0, MAP_MEM_NAMED_CREATE | VM_PROT_RW, &mut entry, 0) };
    if r != 0 {
        // SAFETY: the caller's count.
        unsafe { count.write_unaligned(0) };
        return FALSE;
    }
    let mut p = PHYSICAL.lock().unwrap_or_else(|e| e.into_inner());
    let first = p.next;
    p.next += n * FRAMES;
    for i in 0..n {
        let number = first + i * FRAMES;
        p.pages.insert(number, (entry, (i * PAGE) as u64));
        // SAFETY: the caller's array of `n` page numbers.
        unsafe { pages.add(i).write_unaligned(number) };
    }
    TRUE
}

extern "win64" fn XMemFreePhysicalPages(n: usize, pages: *const usize) -> Bool {
    if pages.is_null() {
        return FALSE;
    }
    let mut p = PHYSICAL.lock().unwrap_or_else(|e| e.into_inner());
    // SAFETY: the caller's array of `n` page numbers.
    for &number in unsafe { std::slice::from_raw_parts(pages, n) } {
        p.pages.remove(&number);
    }
    // Entries are kept: mappings of them may remain until unmapped.
    let _ = mach_port_deallocate as usize;
    TRUE
}

/// Maps `pages` (or, if null, nothing: an empty reservation) at `address`, one 64 KiB page each.
fn map_pages(address: usize, n: usize, pages: *const usize) -> usize {
    if n == 0 {
        return address;
    }
    let Some(total) = n.checked_mul(PAGE) else { return 0 };
    // Hold larp-gpu's remapping gate across the range so concurrent in-place readers
    // (`safecopy`) wait instead of faulting mid-remap, and forget replaced views first.
    let _changing = larp_gpu::title_memory_remapping(address, total);
    larp_gpu::title_memory_remapped(address, total);
    if pages.is_null() {
        // SAFETY: puts back an empty reservation over the title's range.
        let r = unsafe {
            libc::mmap(address as *mut libc::c_void, total, libc::PROT_NONE, libc::MAP_PRIVATE | libc::MAP_ANON | libc::MAP_FIXED, -1, 0)
        };
        return if r == libc::MAP_FAILED { 0 } else { address };
    }
    let mut runs: Vec<(usize, usize, usize, u64)> = Vec::new();
    {
        let p = PHYSICAL.lock().unwrap_or_else(|e| e.into_inner());
        // SAFETY: the caller's array of `n` page numbers.
        for (i, number) in unsafe { std::slice::from_raw_parts(pages, n) }.iter().enumerate() {
            let Some(&(entry, offset)) = p.pages.get(number) else {
                eprintln!("calvados: XMemMapPhysicalPages: unknown page {number:#x}");
                return 0;
            };
            let va = address + i * PAGE;
            let mut at = va as u64;
            // SAFETY: maps one page of a memory entry over the title's reservation (aliases allowed).
            let r = unsafe {
                mach_vm_map(
                    task(),
                    &mut at,
                    PAGE as u64,
                    0,
                    VM_FLAGS_FIXED | VM_FLAGS_OVERWRITE,
                    entry,
                    offset,
                    0,
                    VM_PROT_RW,
                    VM_PROT_RW,
                    VM_INHERIT_NONE,
                )
            };
            if r != 0 {
                eprintln!("calvados: XMemMapPhysicalPages: mapping page {number:#x} at {at:#x} failed ({r})");
                return 0;
            }
            if let Some(last) = runs.last_mut()
                && last.0 + last.1 == va
                && last.2 == entry as usize
                && last.3 + last.1 as u64 == offset
            {
                last.1 += PAGE;
            } else {
                runs.push((va, PAGE, entry as usize, offset));
            }
        }
    }
    for (va, len, section, offset) in runs {
        larp_gpu::title_memory_view(va, len, section, offset);
    }
    address
}

extern "win64" fn XMemMapPhysicalPages(address: usize, n: usize, pages: *const usize) -> usize {
    map_pages(address, n, pages)
}

extern "win64" fn XMemMapPhysicalPagesScatter(address: usize, n: usize, pages: *const usize) -> usize {
    map_pages(address, n, pages)
}

// ---- budgets ----

static TRANSFERRED: AtomicUsize = AtomicUsize::new(0);

extern "win64" fn XMemGetWorkingSetStatistics(_which: u32, out: *mut usize) -> Bool {
    if out.is_null() {
        return FALSE;
    }
    let (gpu_optimal, standard) = larp_gpu::console::current().title_memory();
    // WorkingSet: title limit, used, tools limit, used, stack u32 + pages u32, gpu-optimal limit, used,
    // tools gpu limit, used, kernel pool used u32 + limit u32 (11 slots of 8 bytes).
    // SAFETY: the caller's structure.
    unsafe {
        std::ptr::write_bytes(out as *mut u8, 0, 11 * 8);
        out.write_unaligned(gpu_optimal + standard - TRANSFERRED.load(Ordering::Relaxed));
        out.add(1).write_unaligned(super::memory::committed_bytes());
        out.add(5).write_unaligned(gpu_optimal);
    }
    TRUE
}

extern "win64" fn XMemTransferMemory(kind: u32, size: usize) -> Bool {
    if size == 0 {
        return TRUE;
    }
    let Some(size) = size.checked_next_multiple_of(2 * MIB) else { return FALSE };
    let standard = larp_gpu::console::current().title_memory().1;
    let moved = kind == 0
        && TRANSFERRED.fetch_update(Ordering::Relaxed, Ordering::Relaxed, |t| t.checked_add(size).filter(|&t| t <= standard)).is_ok();
    if moved { TRUE } else { FALSE }
}

// ---- d3d12_xs ----

/// `D3D12XBOX_VIRTUAL_MEMORY_CONFIGURATION`-like block: flags, page-table pages, preserved bytes, then
/// the range graphics addresses fall in (out). GPU addresses are CPU addresses here: all of user space.
#[repr(C)]
struct VirtualMemory {
    flags: u32,
    page_table_pages: u32,
    preserved_bytes: u32,
    lowest: u64,
    highest: u64,
}

extern "win64" fn D3D12ConfigureVirtualMemoryX(config: *mut VirtualMemory) -> i32 {
    crate::progress::stage(crate::progress::XBOX);
    // SAFETY: the title's configuration (null tolerated).
    let Some(c) = (unsafe { config.as_mut() }) else {
        return 0x8007_0057u32 as i32; // E_INVALIDARG
    };
    c.lowest = 0x10000;
    c.highest = 0x7fff_fffe_ffff;
    0
}
