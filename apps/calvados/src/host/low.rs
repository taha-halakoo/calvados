//! The title's 32-bit memory: address space below 4 GiB, reserved for it at startup.
//!
//! Console titles ask XMem for memory below 4 GiB (`ADDRESS_32BIT`): GTA VI's descriptor
//! heaps are one 185 MiB placeholder there. On macOS that range fills up with everyone
//! else's mappings (Rosetta, malloc, Metal, AppKit, D3DMetal) once they load, and a large
//! request finds no gap. So before anything else runs, every free gap of at least 16 MiB
//! between 1 GiB and 4 GiB is reserved (no access) as the title's arena; 32-bit requests
//! are cut from it, and what the title frees goes back to it, fresh and reserved, instead
//! of to the system. The first gigabyte stays the system's.

use std::sync::Mutex;

type MachPort = u32;

unsafe extern "C" {
    fn mach_task_self() -> MachPort;
    fn mach_vm_region(
        task: MachPort,
        address: *mut u64,
        size: *mut u64,
        flavor: i32,
        info: *mut i32,
        count: *mut u32,
        object: *mut MachPort,
    ) -> i32;
    fn mach_vm_map(
        task: MachPort,
        address: *mut u64,
        size: u64,
        mask: u64,
        flags: i32,
        object: MachPort,
        offset: u64,
        copy: i32,
        cur: i32,
        max: i32,
        inherit: u32,
    ) -> i32;
}

const VM_FLAGS_FIXED: i32 = 0;
const VM_FLAGS_OVERWRITE: i32 = 0x4000;
const VM_PROT_NONE: i32 = 0;
const VM_PROT_ALL: i32 = 7;
const VM_INHERIT_NONE: u32 = 2;
const VM_REGION_BASIC_INFO_64: i32 = 9;

const FROM: u64 = 1 << 30;
const BELOW: u64 = 1 << 32;
const SMALLEST: u64 = 16 << 20;
const GRAIN: usize = 64 << 10;

/// Free ranges of the arena, `[start, end)`, sorted; and the arena's own extents.
struct Arena {
    free: Vec<(usize, usize)>,
    spans: Vec<(usize, usize)>,
}

static ARENA: Mutex<Arena> = Mutex::new(Arena { free: Vec::new(), spans: Vec::new() });

fn task() -> MachPort {
    // SAFETY: our own task port.
    unsafe { mach_task_self() }
}

/// Queries the Mach VM region at or above `addr`: returns `(start, end, cur_prot, shared)`.
pub(crate) fn vm_region(addr: usize) -> Option<(usize, usize, i32, bool)> {
    let (mut region, mut size) = (addr as u64, 0u64);
    let mut info = [0i32; 16];
    let mut count = 9u32;
    let mut object = 0;
    // SAFETY: queries our own task's VM map into a buffer of its stated size.
    let r = unsafe {
        mach_vm_region(task(), &mut region, &mut size, VM_REGION_BASIC_INFO_64, info.as_mut_ptr(), &mut count, &mut object)
    };
    if r != 0 {
        return None;
    }
    let start = region as usize;
    let end = start.saturating_add(size as usize);
    Some((start, end, info[0], info[3] != 0))
}

/// Fresh no-access pages over `[at, at+len)`, ours from now on.
fn reserve_at(at: usize, len: usize, overwrite: bool) -> bool {
    let mut a = at as u64;
    let flags = VM_FLAGS_FIXED | if overwrite { VM_FLAGS_OVERWRITE } else { 0 };
    // SAFETY: anonymous memory at a fixed address: free, or (overwrite) the arena's own.
    let r = unsafe { mach_vm_map(task(), &mut a, len as u64, 0, flags, 0, 0, 0, VM_PROT_NONE, VM_PROT_ALL, VM_INHERIT_NONE) };
    r == 0
}

/// Reserves the arena: every free gap of at least 16 MiB in [1 GiB, 4 GiB). Call first.
pub fn reserve() {
    let mut gaps = Vec::new();
    let mut at = FROM;
    while at < BELOW {
        let (mut region, mut size) = (at, 0u64);
        let mut info = [0i32; 16];
        let mut count = 9u32;
        let mut object = 0;
        // SAFETY: a region query of our own task into a buffer of its stated size.
        let r = unsafe {
            mach_vm_region(task(), &mut region, &mut size, VM_REGION_BASIC_INFO_64, info.as_mut_ptr(), &mut count, &mut object)
        };
        let gap_end = if r == 0 { region.min(BELOW) } else { BELOW };
        if gap_end > at && gap_end - at >= SMALLEST {
            gaps.push((at, gap_end));
        }
        if r != 0 {
            break;
        }
        at = at.max(region + size);
    }
    let mut a = ARENA.lock().unwrap_or_else(|e| e.into_inner());
    let mut total = 0;
    for (start, end) in gaps {
        let (start, end) = (start as usize, end as usize);
        if reserve_at(start, end - start, false) {
            a.free.push((start, end));
            a.spans.push((start, end));
            total += end - start;
        }
    }
    if total == 0 {
        eprintln!("calvados: no address space below 4 GiB could be reserved for the title's 32-bit memory");
    }
}

/// Whether `address` lies in the arena.
pub fn contains(address: usize) -> bool {
    let a = ARENA.lock().unwrap_or_else(|e| e.into_inner());
    a.spans.iter().any(|&(s, e)| (s..e).contains(&address))
}

/// `size` bytes of the arena aligned to `align`, with protection `prot` (no access for a
/// reservation); none when no free range is large enough.
pub fn allocate(size: usize, align: usize, prot: i32) -> Option<usize> {
    let size = size.next_multiple_of(GRAIN);
    let align = align.max(GRAIN);
    let mut a = ARENA.lock().unwrap_or_else(|e| e.into_inner());
    let (i, at) = a.free.iter().enumerate().find_map(|(i, &(s, e))| {
        let at = s.next_multiple_of(align);
        (at + size <= e).then_some((i, at))
    })?;
    let (s, e) = a.free.remove(i);
    if at + size < e {
        a.free.insert(i, (at + size, e));
    }
    if s < at {
        a.free.insert(i, (s, at));
    }
    drop(a);
    if prot != VM_PROT_NONE {
        // SAFETY: pages of the arena, reserved by us with every access allowed at most.
        unsafe { libc::mprotect(at as *mut libc::c_void, size, prot) };
    }
    Some(at)
}

/// Gives `[address, address+size)` back to the arena, fresh and reserved again.
pub fn free(address: usize, size: usize) {
    let size = size.next_multiple_of(GRAIN);
    if !reserve_at(address, size, true) {
        return;
    }
    let mut a = ARENA.lock().unwrap_or_else(|e| e.into_inner());
    let i = a.free.partition_point(|&(s, _)| s < address);
    a.free.insert(i, (address, address + size));
    // Joins neighbours.
    let mut j = i.saturating_sub(1);
    while j + 1 < a.free.len() {
        if a.free[j].1 >= a.free[j + 1].0 {
            a.free[j].1 = a.free[j].1.max(a.free[j + 1].1);
            a.free.remove(j + 1);
        } else if j > i {
            break;
        } else {
            j += 1;
        }
    }
}

/// The arena's size and free bytes (for the log).
pub fn sizes() -> (usize, usize) {
    let a = ARENA.lock().unwrap_or_else(|e| e.into_inner());
    (a.spans.iter().map(|(s, e)| e - s).sum(), a.free.iter().map(|(s, e)| e - s).sum())
}
