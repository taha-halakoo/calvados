//! What describes the title's descriptor tables to larp-gpu, as larp's `global_tables` and
//! `descriptor_tables` hooks do (`apps/larp/src/hooks.rs`; the tables of entry points are
//! `larp_game::hooks::{GlobalTables, DescriptorTables}`).
//!
//! larp-gpu reads a draw's view tables when the draw is recorded, and it knows what a
//! table holds only from the title's fill of it (a transient table: the fill's layout,
//! `larp_gpu::tablefill::filled`) or from the title's array of persistent tables. Without
//! these hooks every table is "nothing described" and every draw that reads one is
//! dropped: GTA VI's run of 2026-12-13 made all of its pipelines and drew nothing.

use std::cell::Cell;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use crate::patch;

/// The two global-table binds as they were (graphics, compute), and the title's byte per
/// block with the number of blocks.
static GLOBAL_TABLE_BINDS: [AtomicUsize; 2] = [const { AtomicUsize::new(0) }; 2];
static GLOBAL_TABLE_WRITTEN: [AtomicUsize; 2] = [const { AtomicUsize::new(0) }; 2];
/// One thread at a time rewrites a global block's table.
static GLOBAL_TABLE_LOCK: Mutex<()> = Mutex::new(());

thread_local! {
    /// This thread is inside a global table's rewrite (a bind nested in it binds as is).
    static GLOBAL_TABLE_INSIDE: Cell<bool> = const { Cell::new(false) };
}

/// In place of `desc_global_table_bind_gfx_q(context, block)` and its compute twin: the
/// function, with one thread at a time in it while the block's byte says its table is not
/// written this frame, so that no thread rewrites a table another already records draws
/// from (larp-gpu reads the entries as each draw is recorded; the console's card read
/// them when the lists ran, after every rewrite).
fn global_table_bound<const N: usize>(context: u64, block: u64) -> u64 {
    // SAFETY: the function as it was, two integer arguments.
    let original: extern "win64" fn(u64, u64) -> u64 =
        unsafe { std::mem::transmute(GLOBAL_TABLE_BINDS[N].load(Ordering::Acquire)) };
    let index = block as u32 as usize;
    let written = index < GLOBAL_TABLE_WRITTEN[1].load(Ordering::Relaxed)
        // SAFETY: the title's array of a byte per block, in its image.
        && unsafe { ((GLOBAL_TABLE_WRITTEN[0].load(Ordering::Relaxed) + index) as *const u8).read_volatile() } & 1 != 0;
    if written || GLOBAL_TABLE_INSIDE.get() {
        return original(context, block);
    }
    let held = GLOBAL_TABLE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    // Lists written down (`LARP_DEFER_LISTS`): the tables the rewrite writes are kept from
    // the draws being translated until it ends.
    let drained = larp_gpu::list::thin_drain();
    GLOBAL_TABLE_INSIDE.set(true);
    let result = original(context, block);
    GLOBAL_TABLE_INSIDE.set(false);
    drop(drained);
    drop(held);
    result
}

extern "win64" fn global_table_bound_gfx(context: u64, block: u64) -> u64 {
    global_table_bound::<0>(context, block)
}

extern "win64" fn global_table_bound_compute(context: u64, block: u64) -> u64 {
    global_table_bound::<1>(context, block)
}

/// The two fill functions as they were (graphics, async compute).
static TABLE_FILLS: [AtomicUsize; 2] = [const { AtomicUsize::new(0) }; 2];

/// In place of a descriptor table fill `fn(binding block, layout, table)`: the function
/// fills the table, then larp-gpu is told the table and its layout, for the bind that
/// follows on this thread.
fn table_filled<const N: usize>(block: u64, layout: u64, table: u64) -> u64 {
    // SAFETY: the function as it was, three integer arguments; it returns nothing, and
    // `rax` is passed back as it comes.
    let original: extern "win64" fn(u64, u64, u64) -> u64 =
        unsafe { std::mem::transmute(TABLE_FILLS[N].load(Ordering::Acquire)) };
    let result = original(block, layout, table);
    larp_gpu::tablefill::filled(table, layout);
    result
}

extern "win64" fn table_filled_gfx(block: u64, layout: u64, table: u64) -> u64 {
    table_filled::<0>(block, layout, table)
}

extern "win64" fn table_filled_compute(block: u64, layout: u64, table: u64) -> u64 {
    table_filled::<1>(block, layout, table)
}

/// Places each `(name, hook)` over its function, storing the original in `originals`.
/// Errors name the functions not placed.
fn place(
    base: usize,
    functions: &[larp_game::hooks::Function; 2],
    hooks: [(&str, usize); 2],
    originals: &[AtomicUsize; 2],
) -> Result<(), String> {
    let mut refused = Vec::new();
    for (((name, hook), f), original) in hooks.into_iter().zip(functions).zip(originals) {
        // SAFETY: the table is for this exact image (its hash), mapped at `base`, and no
        // title code runs yet.
        match unsafe { patch::detour(base + f.rva, f.entry, f.rip_relative, hook) } {
            Ok(copy) => original.store(copy, Ordering::Release),
            Err(e) => refused.push(format!("{name} at title+{:#x}: {e}", f.rva)),
        }
    }
    if refused.is_empty() { Ok(()) } else { Err(refused.join("; ")) }
}

/// Detours the two functions that bind a global block's shared table. Call before the
/// title runs.
pub fn global_tables(hash: &str, base: usize) -> Result<(), String> {
    let t = larp_game::hooks::hooks(hash).and_then(|h| h.global_tables).ok_or("no table of its binds")?;
    GLOBAL_TABLE_WRITTEN[0].store(base + t.written, Ordering::Relaxed);
    GLOBAL_TABLE_WRITTEN[1].store(t.blocks, Ordering::Relaxed);
    place(
        base,
        &t.binds,
        [
            ("desc_global_table_bind_gfx_q", global_table_bound_gfx as *const () as usize),
            ("desc_global_table_bind_compute_q", global_table_bound_compute as *const () as usize),
        ],
        &GLOBAL_TABLE_BINDS,
    )
}

/// Detours the two functions that fill a transient descriptor table, and places the
/// title's array of persistent tables. Call before the title runs.
pub fn descriptor_tables(hash: &str, base: usize) -> Result<(), String> {
    let t = larp_game::hooks::hooks(hash).and_then(|h| h.descriptor_tables).ok_or("no table of its fills")?;
    larp_gpu::tablefill::persistent_tables(base + t.objects, t.count, base + t.made, t.layout_at, t.table_at);
    place(
        base,
        &t.fills,
        [
            ("descriptor_table_fill", table_filled_gfx as *const () as usize),
            ("cctx_descriptor_table_fill_impl", table_filled_compute as *const () as usize),
        ],
        &TABLE_FILLS,
    )
}
