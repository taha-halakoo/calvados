//! Windows virtual memory on mmap/mprotect: reserve, commit, decommit,
//! release and query, with the regions remembered so `MEM_RELEASE` and
//! `VirtualQuery` know their extent.
#![allow(non_snake_case)]

use std::collections::BTreeMap;
use std::sync::Mutex;

use super::{Bool, FALSE, Handle, TRUE};
use crate::exports;

pub fn exports() -> Vec<super::Export> {
    exports![VirtualAlloc, VirtualFree, VirtualProtect, VirtualQuery, VirtualQueryEx, LocalFree]
}

const MEM_COMMIT: u32 = 0x1000;
const MEM_RESERVE: u32 = 0x2000;
const MEM_DECOMMIT: u32 = 0x4000;
const MEM_RELEASE: u32 = 0x8000;
/// With MEM_RELEASE: split a placeholder reservation instead of freeing it (Windows 10).
const MEM_PRESERVE_PLACEHOLDER: u32 = 0x2;
const MEM_FREE: u32 = 0x10000;
const MEM_PRIVATE: u32 = 0x20000;
const MEM_MAPPED: u32 = 0x40000;
const MEM_IMAGE: u32 = 0x100_0000;
const GRANULARITY: usize = 0x10000;
const PAGE: usize = 0x1000;

/// Mach `vm_prot_t` (R=1, W=2, X=4) to Windows `PAGE_*` protection.
fn win_prot(p: i32) -> u32 {
    match p & 7 {
        0 => 0x01,     // PAGE_NOACCESS
        1 => 0x02,     // PAGE_READONLY
        2 | 3 => 0x04, // PAGE_READWRITE
        4 => 0x10,     // PAGE_EXECUTE
        5 => 0x20,     // PAGE_EXECUTE_READ
        _ => 0x40,     // PAGE_EXECUTE_READWRITE
    }
}

struct Region {
    size: usize,
    protect: u32,
    committed: bool,
}

static REGIONS: Mutex<BTreeMap<usize, Region>> = Mutex::new(BTreeMap::new());

/// Windows page protection to mmap protection.
pub fn prot(p: u32) -> i32 {
    match p & 0xff {
        0x01 => libc::PROT_NONE,
        0x02 => libc::PROT_READ,
        0x04 | 0x08 => libc::PROT_READ | libc::PROT_WRITE,
        0x10 | 0x20 => libc::PROT_READ | libc::PROT_EXEC,
        0x40 | 0x80 => libc::PROT_READ | libc::PROT_WRITE | libc::PROT_EXEC,
        _ => libc::PROT_READ | libc::PROT_WRITE,
    }
}

fn round_up(v: usize, a: usize) -> usize {
    (v + a - 1) & !(a - 1)
}

/// Fresh zeroed pages over `[at, at+len)` with `p` (`MAP_FIXED` over our own region).
fn fresh(at: usize, len: usize, p: i32) -> bool {
    // SAFETY: replaces pages inside a region this module reserved.
    let r = unsafe { libc::mmap(at as *mut libc::c_void, len, p, libc::MAP_PRIVATE | libc::MAP_ANON | libc::MAP_FIXED, -1, 0) };
    r != libc::MAP_FAILED
}

extern "win64" fn VirtualAlloc(addr: usize, size: usize, kind: u32, protect: u32) -> usize {
    if size == 0 {
        crate::thread::set_last_error(87);
        return 0;
    }
    let mut regions = REGIONS.lock().unwrap_or_else(|e| e.into_inner());
    if kind & MEM_RESERVE != 0 || addr == 0 {
        let want = addr & !(GRANULARITY - 1);
        let len = round_up(size + (addr - want), GRANULARITY);
        let p = if kind & MEM_COMMIT != 0 { prot(protect) } else { libc::PROT_NONE };
        // SAFETY: anonymous mapping; `want` is only a hint (no MAP_FIXED).
        let got = unsafe {
            libc::mmap(want as *mut libc::c_void, len, p, libc::MAP_PRIVATE | libc::MAP_ANON, -1, 0)
        } as usize;
        if got == libc::MAP_FAILED as usize || (want != 0 && got != want) {
            if got != libc::MAP_FAILED as usize {
                // SAFETY: undo the mapping that landed elsewhere.
                unsafe { libc::munmap(got as *mut libc::c_void, len) };
            }
            crate::thread::set_last_error(487); // ERROR_INVALID_ADDRESS
            return 0;
        }
        regions.insert(got, Region { size: len, protect, committed: kind & MEM_COMMIT != 0 });
        return if addr != 0 { addr } else { got };
    }
    // Commit inside an existing reservation.
    let start = addr & !(PAGE - 1);
    let len = round_up(addr + size, PAGE) - start;
    let Some((&base, r)) = regions.range_mut(..=start).next_back() else {
        crate::thread::set_last_error(487);
        return 0;
    };
    if start + len > base + r.size {
        crate::thread::set_last_error(487);
        return 0;
    }
    // SAFETY: inside our reservation.
    if unsafe { libc::mprotect(start as *mut libc::c_void, len, prot(protect)) } != 0 {
        crate::thread::set_last_error(487);
        return 0;
    }
    r.committed = true;
    r.protect = protect;
    addr
}

extern "win64" fn VirtualFree(addr: usize, size: usize, kind: u32) -> Bool {
    let mut regions = REGIONS.lock().unwrap_or_else(|e| e.into_inner());
    if kind & MEM_RELEASE != 0 && kind & MEM_PRESERVE_PLACEHOLDER != 0 {
        // Splits `[addr, addr+size)` out of the placeholder holding it: the pages stay
        // reserved, and each part is a reservation of its own from now on (to replace or
        // release on its own).
        return if split(&mut regions, addr, size) { TRUE } else {
            crate::thread::set_last_error(87);
            FALSE
        };
    }
    if kind & MEM_RELEASE != 0 {
        let Some(r) = regions.remove(&addr) else {
            crate::thread::set_last_error(487);
            return FALSE;
        };
        unmap(addr, r.size);
        return TRUE;
    }
    if kind & MEM_DECOMMIT != 0 {
        let start = addr & !(PAGE - 1);
        let len = if size == 0 {
            regions.get(&addr).map_or(0, |r| r.size)
        } else {
            round_up(addr + size, PAGE) - start
        };
        return if len > 0 && fresh(start, len, libc::PROT_NONE) { TRUE } else { FALSE };
    }
    FALSE
}

/// Splits the reservation containing `[addr, addr+size)` into up to three: before, the
/// range, after. False if no reservation contains the whole range.
fn split(regions: &mut BTreeMap<usize, Region>, addr: usize, size: usize) -> bool {
    let Some((&base, r)) = regions.range(..=addr).next_back() else { return false };
    let end = base + r.size;
    if size == 0 || addr + size > end {
        return false;
    }
    let (protect, committed) = (r.protect, r.committed);
    regions.remove(&base);
    if addr > base {
        regions.insert(base, Region { size: addr - base, protect, committed });
    }
    regions.insert(addr, Region { size, protect, committed });
    if addr + size < end {
        regions.insert(addr + size, Region { size: end - addr - size, protect, committed });
    }
    true
}

extern "win64" fn VirtualProtect(addr: usize, size: usize, protect: u32, old: *mut u32) -> Bool {
    let start = addr & !(PAGE - 1);
    let len = round_up(addr + size, PAGE) - start;
    // Query the live Mach VM protection so `old` reflects prior `VirtualProtect` calls
    // (larp-gpu's guard-page watch saves and restores `old`).
    let previous = super::low::vm_region(start)
        .filter(|&(s, e, _, _)| s <= start && start < e)
        .map(|(_, _, p, _)| win_prot(p))
        .unwrap_or_else(|| {
            REGIONS
                .lock()
                .ok()
                .and_then(|r| r.range(..=start).next_back().map(|(_, r)| r.protect))
                .unwrap_or(0x04)
        });
    if !old.is_null() {
        // SAFETY: the caller's out pointer.
        unsafe { old.write_unaligned(previous) };
    }
    // SAFETY: changes protection of the caller's pages.
    if unsafe { libc::mprotect(start as *mut libc::c_void, len, prot(protect)) } == 0 { TRUE } else { FALSE }
}

/// MEMORY_BASIC_INFORMATION (x64, 48 bytes).
#[repr(C)]
struct Mbi {
    base: usize,
    allocation_base: usize,
    allocation_protect: u32,
    partition: u32,
    region_size: usize,
    state: u32,
    protect: u32,
    kind: u32,
    pad: u32,
}

fn query(addr: usize, out: *mut Mbi) -> usize {
    if out.is_null() {
        return 0;
    }
    let page = addr & !(PAGE - 1);
    let vm = super::low::vm_region(page);
    let mbi = if let Some(m) = crate::modules::module_at(addr) {
        let mod_end = m.m.base + m.m.size;
        let (region_size, protect) = match vm {
            Some((s, e, p, _)) if s <= page && page < e => (e.min(mod_end).saturating_sub(page).max(PAGE), win_prot(p)),
            _ => (mod_end.saturating_sub(page).max(PAGE), 0x20),
        };
        Mbi {
            base: page,
            allocation_base: m.m.base,
            allocation_protect: 0x80,
            partition: 0,
            region_size,
            state: MEM_COMMIT,
            protect,
            kind: MEM_IMAGE,
            pad: 0,
        }
    } else {
        let reg = {
            let regions = REGIONS.lock().unwrap_or_else(|e| e.into_inner());
            regions.range(..=page).next_back().and_then(|(&b, r)| {
                (page < b + r.size).then_some((b, r.size, r.protect, r.committed))
            })
        };
        match reg {
            Some((b, size, alloc_prot, committed)) => {
                let reg_end = b + size;
                // Report live Mach VM protection and extent so `VirtualProtect` (guard pages)
                // and `XMemMapPhysicalPages` / `MEM_DECOMMIT` are accurately reflected.
                match vm {
                    Some((s, e, cur_prot, shared)) if s <= page && page < e => {
                        let region_size = e.min(reg_end).saturating_sub(page).max(PAGE);
                        let (state, protect) = if cur_prot != 0 {
                            (MEM_COMMIT, win_prot(cur_prot))
                        } else if committed && alloc_prot == 0x01 {
                            (MEM_COMMIT, 0x01)
                        } else {
                            (MEM_RESERVE, 0)
                        };
                        Mbi {
                            base: page,
                            allocation_base: b,
                            allocation_protect: alloc_prot,
                            partition: 0,
                            region_size,
                            state,
                            protect,
                            kind: if shared { MEM_MAPPED } else { MEM_PRIVATE },
                            pad: 0,
                        }
                    }
                    _ => Mbi {
                        base: page,
                        allocation_base: b,
                        allocation_protect: alloc_prot,
                        partition: 0,
                        region_size: reg_end.saturating_sub(page).max(PAGE),
                        state: if committed { MEM_COMMIT } else { MEM_RESERVE },
                        protect: if committed { alloc_prot } else { 0 },
                        kind: MEM_PRIVATE,
                        pad: 0,
                    },
                }
            }
            None => match vm {
                Some((s, e, cur_prot, shared)) if s <= page && page < e && cur_prot != 0 => Mbi {
                    base: page,
                    allocation_base: s,
                    allocation_protect: win_prot(cur_prot),
                    partition: 0,
                    region_size: e.saturating_sub(page).max(PAGE),
                    state: MEM_COMMIT,
                    protect: win_prot(cur_prot),
                    kind: if shared { MEM_MAPPED } else { MEM_PRIVATE },
                    pad: 0,
                },
                Some((s, e, _, _)) => {
                    let gap_end = if s > page { s } else { e };
                    Mbi {
                        base: page,
                        allocation_base: 0,
                        allocation_protect: 0,
                        partition: 0,
                        region_size: gap_end.saturating_sub(page).max(PAGE),
                        state: MEM_FREE,
                        protect: 1,
                        kind: 0,
                        pad: 0,
                    }
                }
                None => return 0,
            },
        }
    };
    // SAFETY: the caller's MEMORY_BASIC_INFORMATION.
    unsafe { out.write_unaligned(mbi) };
    std::mem::size_of::<Mbi>()
}

/// The title's XMem reservations (base -> size): the memory it shares with the card.
static XMEM: std::sync::RwLock<BTreeMap<usize, usize>> = std::sync::RwLock::new(BTreeMap::new());

/// Records a reservation made elsewhere (XMem), so VirtualQuery/VirtualFree know it.
pub fn register(base: usize, size: usize, protect: u32, committed: bool) {
    REGIONS.lock().unwrap_or_else(|e| e.into_inner()).insert(base, Region { size, protect, committed });
    XMEM.write().unwrap_or_else(|e| e.into_inner()).insert(base, size);
}

/// Releases a registered reservation.
pub fn release(base: usize) {
    XMEM.write().unwrap_or_else(|e| e.into_inner()).remove(&base);
    if let Some(r) = REGIONS.lock().unwrap_or_else(|e| e.into_inner()).remove(&base) {
        unmap(base, r.size);
    }
}

/// Whether `[start, end)` lies in one of the title's XMem reservations: larp-gpu's view
/// test on macOS (`larp_gpu::set_view_test`). Windows gives this memory write watches
/// (larp-hle's `XMemVirtualAlloc`), which macOS has not: without the test larp-gpu copies
/// each such buffer whole every frame (8.5 to 30 GB a frame in the first in-game runs);
/// with it the buffers are guarded as physical-page views are, and only blocks written
/// since are copied. Stacks and heaps are not XMem memory, so they stay unguarded.
///
/// Which XMem memory (`CALVADOS_GUARD`): `arena` (the default) only the streaming arena and
/// the pieces' range ([`guard_range`]: streamed geometry and textures, filled by file reads
/// and decompression; the 8.5-30 GB a frame came from there); `most` every XMem reservation
/// but the write-combined heap (untested; 6 GB a frame were still copied with `arena`);
/// `all` every XMem reservation;
/// `off` none. `all` froze GTA VI in the world: the title's CPU code rewrites some XMem
/// memory every frame with AVX half-float stores (`vcvtps2ph [rsi]` at title+0x638afb), and
/// Rosetta cannot recover from a write fault in that instruction ("rosetta error:
/// unexpectedly need to EmulateForward on a synchronous exception").
pub fn is_xmem(start: usize, end: usize) -> bool {
    static MODE: std::sync::OnceLock<u8> = std::sync::OnceLock::new();
    let mode = *MODE.get_or_init(|| match std::env::var("CALVADOS_GUARD").ok().as_deref() {
        Some("all") => 2,
        Some("most") => 3,
        Some("off") => 0,
        _ => 1,
    });
    let set = match mode {
        0 => return false,
        1 => &GUARDED,
        _ => &XMEM,
    };
    let x = set.read().unwrap_or_else(|e| e.into_inner());
    // `most`: every XMem reservation but the write-combined heap (the 3840 MiB one the
    // `capacities` hook sizes), where the title's CPU writes the frame's data.
    x.range(..=start)
        .next_back()
        .is_some_and(|(&b, &n)| end <= b + n && !(mode == 3 && n == 0xF000_0000))
}

/// The XMem ranges guarded by default ([`is_xmem`]): the streaming arena and the pieces.
static GUARDED: std::sync::RwLock<BTreeMap<usize, usize>> = std::sync::RwLock::new(BTreeMap::new());

/// Marks `[base, base + size)` (title XMem memory the CPU fills once, the streaming arena)
/// as guarded by larp-gpu instead of copied whole every frame ([`is_xmem`]).
pub fn guard_range(base: usize, size: usize) {
    GUARDED.write().unwrap_or_else(|e| e.into_inner()).insert(base, size);
}

/// Runs a kernel write into `buf` (a read into title memory): its pages made writable first
/// ([`touch_for_write`]), and again for each EFAULT (a guard set again meanwhile), up to 8
/// times.
pub fn kernel_write<T>(buf: &mut [u8], mut op: impl FnMut(&mut [u8]) -> std::io::Result<T>) -> std::io::Result<T> {
    let mut tries = 0;
    loop {
        touch_for_write(buf.as_mut_ptr(), buf.len());
        match op(buf) {
            Err(e) if e.raw_os_error() == Some(libc::EFAULT) && tries < 8 => tries += 1,
            r => return r,
        }
    }
}

/// Makes `len` bytes at `buf` writable for a kernel write (a `pread` into title memory): a
/// page larp-gpu guards ([`is_xmem`]) fails the system call with EFAULT instead of faulting,
/// so each page is first written from here with an atomic no-op (the guard's fault marks
/// it written and lifts the guard).
pub fn touch_for_write(buf: *mut u8, len: usize) {
    if len == 0 || !is_xmem(buf as usize, buf as usize + 1) {
        return;
    }
    let mut at = buf as usize & !0xfff;
    while at < buf as usize + len {
        let p = at.max(buf as usize) as *const std::sync::atomic::AtomicU8;
        // SAFETY: a byte of the caller's buffer; or-ing 0 changes nothing, even with other
        // threads writing it.
        unsafe { (*p).fetch_or(0, std::sync::atomic::Ordering::Relaxed) };
        at += 0x1000;
    }
}

/// Unmaps a released reservation; 32-bit memory goes back to its arena instead.
fn unmap(base: usize, size: usize) {
    if super::low::contains(base) {
        super::low::free(base, size);
    } else {
        // SAFETY: unmaps a whole reservation this module or XMem made.
        unsafe { libc::munmap(base as *mut libc::c_void, size) };
    }
}

/// Bytes of committed reservations (a working-set figure for the title).
pub fn committed_bytes() -> usize {
    REGIONS.lock().map(|r| r.values().filter(|r| r.committed).map(|r| r.size).sum()).unwrap_or(0)
}

/// Fills a MEMORY_BASIC_INFORMATION at `out`; returns its size.
pub fn query_into(addr: usize, out: *mut u8) -> usize {
    query(addr, out.cast())
}

extern "win64" fn VirtualQuery(addr: usize, out: *mut Mbi, _len: usize) -> usize {
    query(addr, out)
}

extern "win64" fn VirtualQueryEx(_process: Handle, addr: usize, out: *mut Mbi, _len: usize) -> usize {
    query(addr, out)
}

extern "win64" fn LocalFree(p: usize) -> usize {
    if p != 0 {
        // SAFETY: host-made LocalAlloc-style blocks are malloc'd.
        unsafe { libc::free(p as *mut libc::c_void) };
    }
    0
}
