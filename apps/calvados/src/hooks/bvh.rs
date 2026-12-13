//! The console's ray-tracing structure builder (`XboxBvhBuilder.dll`) answered by larp-gpu's
//! host ray tracing, as larp (`apps/larp/src/run.rs` `bvh_builder`, `hooks.rs` `bvh_memory`):
//! the title's four calls into the DLL (prebuild, build, rehydrate, copy) go to `larp_gpu::bvh`,
//! and the two title functions its structure memory comes from and goes back through are
//! detoured so that memory is the layer's buffers on the card. All or nothing: without it the
//! console builder's own programs are dispatched and dropped, nothing builds the title's
//! structures, and the programs that trace rays are dropped too (in-game log: "ray-tracing
//! structure builder: a stage of the console's is dispatched (its calls are not hooked)").

use std::sync::atomic::{AtomicUsize, Ordering};

static BVH_ALLOC: AtomicUsize = AtomicUsize::new(0);
static BVH_FREE: AtomicUsize = AtomicUsize::new(0);

/// In place of `xmem_alloc_wc_256_or_break(size)`: a host buffer's card address, or what the
/// function as it was makes.
extern "win64" fn bvh_alloc(size: u64) -> u64 {
    larp_gpu::bvh::structure_block(size, |size| {
        // SAFETY: the function as it was, which takes the size and returns the address.
        let original: extern "win64" fn(u64) -> u64 = unsafe { std::mem::transmute(BVH_ALLOC.load(Ordering::Acquire)) };
        original(size)
    })
}

/// In place of `xmem_free_bvh(memory)`: the layer ends what it holds there, then the
/// function as it was gives the memory back unless it was a buffer of the layer's.
extern "win64" fn bvh_freed(memory: u64) -> u64 {
    if !larp_gpu::bvh::structure_freed(memory) {
        return 0;
    }
    // SAFETY: the function as it was, which takes the address.
    let original: extern "win64" fn(u64) -> u64 = unsafe { std::mem::transmute(BVH_FREE.load(Ordering::Acquire)) };
    original(memory)
}

/// Detours the two structure-memory functions (both or neither). True when both are placed.
fn bvh_memory(hash: &str, base: usize) -> Result<(), String> {
    let hooks = larp_game::hooks::hooks(hash);
    let (Some(alloc), Some(free), Some(arena)) =
        (hooks.and_then(|h| h.bvh_alloc), hooks.and_then(|h| h.bvh_free), hooks.and_then(|h| h.bvh_arena))
    else {
        return Err("no table for this build".into());
    };
    for (name, f) in [("xmem_alloc_wc_256_or_break", alloc), ("xmem_free_bvh", free)] {
        // SAFETY: the mapped image; the entry's bytes are read.
        if unsafe { std::slice::from_raw_parts((base + f.rva) as *const u8, f.entry.len()) } != f.entry {
            return Err(format!("{name} at title+{:#x} is not the code the table names", f.rva));
        }
    }
    larp_gpu::bvh::arena_at(base + arena, hooks.and_then(|h| h.bvh_alloc_fail).map(|rva| base + rva));
    for (name, f, hook, original) in [
        ("xmem_alloc_wc_256_or_break", alloc, bvh_alloc as *const () as usize, &BVH_ALLOC),
        ("xmem_free_bvh", free, bvh_freed as *const () as usize, &BVH_FREE),
    ] {
        // SAFETY: the table is for this exact image, its entry compared above; no title code
        // runs yet. A detour placed runs the function as it was until the imports are hooked.
        unsafe { crate::patch::detour_into(base + f.rva, f.entry, f.rip_relative, hook, original) }
            .map_err(|e| format!("{name} not placed: {e}"))?;
    }
    Ok(())
}

const DLL: &str = "xboxbvhbuilder";
const PREBUILD: &str = "?GetRaytracingAccelerationStructurePrebuildInfo@XboxBvhBuilder@@";

/// The title's builder calls to `larp_gpu::bvh`, its structure memory to the layer's buffers.
/// Before the title runs.
pub fn install(hash: &str, base: usize) -> Result<(), String> {
    let exe = crate::modules::module_at(base).ok_or("no title module")?;
    let imports = [
        (PREBUILD, larp_gpu::bvh::prebuild as *const () as usize),
        ("?BuildRaytracingAccelerationStructureBatched2X@XboxBvhBuilder@@", larp_gpu::bvh::build as *const () as usize),
        ("?RehydrateRaytracingAccelerationStructureBatched2X@XboxBvhBuilder@@", larp_gpu::bvh::rehydrate as *const () as usize),
        ("?CopyRaytracingAccelerationStructure@XboxBvhBuilder@@", larp_gpu::bvh::copy as *const () as usize),
    ];
    if let Some((missing, _)) = imports.iter().find(|(s, _)| crate::modules::bound_import(exe, DLL, s).is_none_or(|v| v == 0)) {
        return Err(format!("no bound import {missing}"));
    }
    bvh_memory(hash, base)?;
    let mut console_prebuild = 0;
    for (symbol, entry) in imports {
        let was = crate::modules::hook_import(exe, DLL, symbol, entry).ok_or_else(|| format!("{symbol} not hooked"))?;
        if symbol == PREBUILD {
            console_prebuild = was;
        }
    }
    larp_gpu::bvh::now_hooked(console_prebuild);
    Ok(())
}
