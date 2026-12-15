//! The title's memory pools, as larp (`apps/larp/src/hooks.rs` `capacities`,
//! `range_allocator`).
//!
//! `capacities`: the write-combined heap and the alias pool are sized for the console's
//! memory; at this host's render sizes and quality the title's render targets do not fit
//! and it stops at a break (larp: the pool's placer wanted 811 and 1293 MiB of its 710).
//! The heap's size goes to `WC_HEAP` in both console rows of the title's size table, the
//! alias pool's page count to `ALIAS_PAGES` (its page table, sized for the console's count,
//! moves to memory of ours beside the image; the four instructions that address it are aimed
//! there). Under larp the heap is reserved and committed as the title allocates
//! (`larp_hle::wcdemand`, two detours) and the pool's pages are a section never committed;
//! here neither is needed: Calvados maps both lazily (`XMemVirtualAlloc`'s `mach_vm_map`,
//! `XMemAllocatePhysicalPages`' memory entries), so untouched bytes cost nothing. The back
//! buffers' budget is not patched: Calvados reports the Series X console and a 3840x2160
//! output, whose stock budget (0x4000000) is the use larp computes for it.
//!
//! `range_allocator`: the title's 16-bit range allocator lets two workers both pass a slot's
//! size check and overwrite a live node, and a stale -1 link then reaches a merge that scales
//! it (larp #344). Its `slot_ensure` runs under the allocator's own recursive lock, and the
//! free-node head test rejects the -1 link. Ported from larpcity/larp#709 by deebsy, based on
//! lobomfz/VIctory-xmem#466 by vMohammad24 (GPL-3.0-or-later).

use std::sync::OnceLock;
use std::sync::atomic::{AtomicUsize, Ordering};

/// The write-combined heap's size (larp's `WC_HEAP`): under 4 GiB (the allocator keeps
/// u32 offsets), past any quality option's need.
const WC_HEAP: u64 = 0xF000_0000;
/// The alias pool's 64 KiB pages (larp's `ALIAS_PAGES`): 2 GiB, under the `shl 16` to bytes.
const ALIAS_PAGES: u32 = 0x8000;

/// Enlarges the write-combined heap and the alias pool. Before the title runs.
pub fn capacities(hash: &str, base: usize) -> Result<String, String> {
    let c = larp_game::hooks::hooks(hash).and_then(|h| h.capacities.as_ref()).ok_or("no table for this build")?;
    larp_gpu::title_wc_heap(base + c.wc_heap_allocator);
    let mut heap = 0;
    for &(rva, size) in &c.wc_heap {
        // SAFETY: the table is for this exact image (its hash), mapped at `base`; the bytes
        // are compared before the write, and no title code runs yet.
        match unsafe { crate::patch::patch(base + rva, &size.to_le_bytes(), &WC_HEAP.to_le_bytes()) } {
            Ok(()) => heap += 1,
            Err(e) => eprintln!("calvados: hooks: write-combined heap size at title+{rva:#x} not patched: {e}"),
        }
    }
    // The page table: writable data of ours, beside the image (within RIP-relative reach).
    // Uses `patch::near_data` (PROT_READ | PROT_WRITE) so `patch::seal` never makes it read-only
    // when GTA VI passes it to `XMemAllocatePhysicalPages`.
    let table = crate::patch::near_data(base + c.alias_page_table, ALIAS_PAGES as usize * 8).map_err(|e| e.to_string())?;
    let lea = |rva: usize, head: [u8; 3], to: usize| -> Option<[u8; 7]> {
        let disp = i32::try_from(to as i64 - (base + rva + 7) as i64).ok()?;
        let mut code = [0u8; 7];
        code[..3].copy_from_slice(&head);
        code[3..].copy_from_slice(&disp.to_le_bytes());
        Some(code)
    };
    let image = base + c.alias_page_table;
    let mut moved = 0;
    for &(rva, head) in &c.alias_page_table_uses {
        let done = match (lea(rva, head, image), lea(rva, head, table)) {
            // SAFETY: as above.
            (Some(old), Some(new)) => unsafe { crate::patch::patch(base + rva, &old, &new) }.map_err(|e| e.to_string()),
            _ => Err("the table of ours is out of reach".to_owned()),
        };
        if let Err(e) = done {
            // All four or none: the page allocation fills the table the placer reads.
            for &(rva, head) in &c.alias_page_table_uses[..moved] {
                if let (Some(old), Some(new)) = (lea(rva, head, image), lea(rva, head, table)) {
                    // SAFETY: as above; the bytes written a moment ago.
                    let _ = unsafe { crate::patch::patch(base + rva, &new, &old) };
                }
            }
            return Ok(format!("write-combined heap {WC_HEAP:#x} ({heap} of 2 rows); alias pool not enlarged ({e})"));
        }
        moved += 1;
    }
    let mut pages = 0;
    for &(rva, opcode, count) in &c.alias_pages {
        let code = |n: u32| {
            let mut code = [opcode; 5];
            code[1..].copy_from_slice(&n.to_le_bytes());
            code
        };
        // SAFETY: as above.
        match unsafe { crate::patch::patch(base + rva, &code(count), &code(ALIAS_PAGES)) } {
            Ok(()) => pages += 1,
            Err(e) => eprintln!("calvados: hooks: alias pool page count at title+{rva:#x} not patched: {e}"),
        }
    }
    let mut bb_note = String::new();
    let (out_w, out_h) = crate::gpu::output_size();
    let is_series_s = larp_gpu::console::current() == larp_gpu::console::Console::SeriesS;
    if crate::gpu::needs_ultrawide_patches() || is_series_s {
        let surface = |w: u32, h: u32| u64::from(w.div_ceil(128)) * u64::from(h.div_ceil(128)) * 0x10000;
        let native_ui = crate::settings::snapshot().hud_mode == 1;
        let (ui_w, ui_h) = larp_ultrawide::ui_size_for((out_w, out_h), crate::gpu::hud_scale(), native_ui);
        let ui_plane = if (out_w, out_h) == (3840, 2160) && !is_series_s { 0 } else { 2 * surface(ui_w, ui_h) };
        if let Ok(budget) = u32::try_from((ui_plane + 2 * surface(out_w, out_h)).next_multiple_of(0x20_0000)) {
            let mut bb = 0;
            for &(rva, opcode, stock) in &c.backbuffer_budget {
                let target_budget = budget.max(stock);
                if target_budget == stock {
                    bb += 1;
                    continue;
                }
                let code = |n: u32| {
                    let mut code = [opcode; 5];
                    code[1..].copy_from_slice(&n.to_le_bytes());
                    code
                };
                // SAFETY: as above; `larp-ultrawide` also patches the leftover check at +0x247AF2B.
                match unsafe { crate::patch::patch(base + rva, &code(stock), &code(target_budget)) } {
                    Ok(()) => bb += 1,
                    Err(e) => eprintln!("calvados: hooks: back-buffer budget at title+{rva:#x} not patched: {e}"),
                }
            }
            bb_note = format!(", back-buffer budget {} MiB ({bb} of 2)", budget >> 20);
        }
    }
    if heap == c.wc_heap.len() && pages == c.alias_pages.len() {
        larp_gpu::dlss::render_pools_ready(out_w, out_h);
    }
    Ok(format!(
        "write-combined heap {} MiB ({heap} of 2 rows), alias pool {} MiB ({pages} of 2 counts){bb_note}",
        WC_HEAP >> 20,
        ALIAS_PAGES >> 4
    ))
}

type SlotEnsureFn = unsafe extern "win64" fn(usize, u32, usize) -> usize;
type RangeLockFn = unsafe extern "win64" fn(usize);

static SLOT_ENSURE: AtomicUsize = AtomicUsize::new(0);
static RANGE: OnceLock<(usize, RangeLockFn, RangeLockFn)> = OnceLock::new();

/// In place of `slot_ensure(this, size, slot)`: the function under the allocator's lock
/// (the four free/alloc helpers take the same owner-counted lock).
unsafe extern "win64" fn slot_ensure_locked(this: usize, size: u32, slot: usize) -> usize {
    let &(object, lock, unlock) = RANGE.get().expect("set before the detour");
    // SAFETY: the function as it was and the title's lock functions on its lock object,
    // verified at install; the title returns normally, so the unlock runs.
    unsafe {
        let original: SlotEnsureFn = std::mem::transmute(SLOT_ENSURE.load(Ordering::Acquire));
        lock(object);
        let out = original(this, size, slot);
        unlock(object);
        out
    }
}

/// Serializes the range allocator's slot changes and rejects the -1 link in the free-node
/// test. Before the title runs.
pub fn range_allocator(hash: &str, base: usize) -> Result<(), String> {
    let r = larp_game::hooks::hooks(hash).and_then(|h| h.range_allocator).ok_or("no table for this build")?;
    let (f, p) = (r.slot_ensure, r.is_free_node_head);
    for (rva, expected) in [(f.rva, f.entry), (p.rva, p.old), (r.lock.rva, r.lock.entry), (r.unlock.rva, r.unlock.entry)] {
        // SAFETY: mapped code of this exact image, before the title runs.
        let actual = unsafe { std::slice::from_raw_parts((base + rva) as *const u8, expected.len()) };
        if actual != expected {
            return Err(format!("code at title+{rva:#x} is not the table's"));
        }
    }
    // SAFETY: the title's recursive lock functions, verified above.
    let (lock, unlock) = unsafe {
        (std::mem::transmute::<usize, RangeLockFn>(base + r.lock.rva), std::mem::transmute::<usize, RangeLockFn>(base + r.unlock.rva))
    };
    RANGE.set((base + r.lock_object, lock, unlock)).map_err(|_| "already installed")?;
    // SAFETY: whole instructions, verified; no title thread runs yet.
    let original = unsafe { crate::patch::detour(base + f.rva, f.entry, f.rip_relative, slot_ensure_locked as *const () as usize) }
        .map_err(|e| e.to_string())?;
    SLOT_ENSURE.store(original, Ordering::Release);
    // SAFETY: same image, same-length compare and branch.
    unsafe { crate::patch::patch(base + p.rva, p.old, p.new) }.map_err(|e| format!("free-node guard: {e}"))
}
