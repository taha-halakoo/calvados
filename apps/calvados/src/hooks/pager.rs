//! The streaming pager replaced by larp-gpu's allocator (`larp_gpu::pager`), as larp's
//! `stream_pager` hook does (`apps/larp/src/hooks.rs`, ported with Calvados' XMem).
//!
//! The title's own pager reserves a 6.1 GiB pool of physical pages and registers it as a
//! page pool (`RegisterPagePoolX`, a device method the layer does not have): with its five
//! entry points replaced, streamed memory comes from the layer's allocator in an arena of
//! the window's size, and no pool is made.

#![allow(clippy::too_many_arguments)]

use std::sync::OnceLock;

use crate::patch;

/// Where the title keeps what the replacements read (offsets resolved to addresses).
struct Globals {
    window_a: usize,
    window_size: usize,
    window_b: usize,
    prereserved: usize,
    prereserved_size: usize,
    readback: larp_game::hooks::ReadbackCalls,
    base: usize,
}

static GLOBALS: OnceLock<Globals> = OnceLock::new();

fn globals() -> &'static Globals {
    GLOBALS.get().expect("set before the replacements are placed")
}

const MEM_RESERVE: u32 = 0x2000;
const PAGE_READWRITE: u32 = 4;
/// XMem flags: graphics memory from 4 GiB to 2^40, as the title's window.
const WINDOW_FLAGS: u64 = 0x21;

/// In place of `xmem_pager_init(window_size, pool_size)`: the arena of the layer's
/// allocator, of the window's size (the prereserved window's, which overrides the
/// argument as in the title's code), published as both windows; no pool, no pool view,
/// no queue. Beside it the range of the pieces' addresses (`larp_gpu::pieces`), of the
/// same size: reserved, never backed. 0 if the windows are set already, or the arena
/// cannot be reserved.
extern "win64" fn pager_init(window_size: u64, _pool_size: u64) -> u64 {
    let g = globals();
    // SAFETY: the title's globals, eight bytes each, in its mapped image.
    let read = |at: usize| unsafe { (at as *const u64).read_volatile() };
    if read(g.window_a) != 0 {
        return 0;
    }
    let (pre, pre_size) = (read(g.prereserved), read(g.prereserved_size));
    let size = if pre != 0 && pre_size != 0 { pre_size } else { window_size } as usize;
    let arena = crate::host::xbox::XMemVirtualAlloc(0, size, MEM_RESERVE, WINDOW_FLAGS, PAGE_READWRITE);
    if arena == 0 {
        larp_gpu::pager::not_reserved(size);
        return 0;
    }
    larp_gpu::pager::open(arena, size);
    // Streamed memory: guarded by larp-gpu, not copied whole each frame (`memory::is_xmem`).
    crate::host::memory::guard_range(arena, size);
    let pieces = crate::host::xbox::XMemVirtualAlloc(0, size, MEM_RESERVE, WINDOW_FLAGS, PAGE_READWRITE);
    if pieces == 0 {
        larp_gpu::pieces::not_reserved(size);
    } else {
        larp_gpu::pieces::open(pieces, size);
        crate::host::memory::guard_range(pieces, size);
    }
    // SAFETY: the title's globals, as above; no title thread reads them before the init
    // returns.
    unsafe {
        (g.window_size as *mut u64).write_volatile(size as u64);
        (g.window_b as *mut u64).write_volatile(arena as u64);
        (g.window_a as *mut u64).write_volatile(arena as u64);
    }
    eprintln!("calvados: streaming pager: larp-gpu's allocator over {} MiB at {arena:#x}", size >> 20);
    1
}

/// In place of `xmem_pager_alloc_resource_map(cmds, map)`.
extern "win64" fn pager_alloc_map(_cmds: usize, map: *mut u8) -> u64 {
    // SAFETY: the title's resource map, alive for the call.
    u64::from(unsafe { larp_gpu::pager::alloc_map(map) })
}

/// In place of `xmem_pager_free_resource_map(cmds, map)`.
extern "win64" fn pager_free_map(_cmds: usize, map: *mut u8) {
    // SAFETY: as above.
    unsafe { larp_gpu::pager::free_map(map) }
}

/// In place of `xmem_pager_span_encode(address, size)`: no span of pool pages, so every
/// read names its destination by address.
extern "win64" fn pager_span_encode(_address: u64, _size: u64) -> u64 {
    0
}

/// In place of `xmem_readback_item_alloc_dest_q(item)`: sizes the item and says where the
/// CPU reads the texture, as larp's replacement does (see its comment for the layouts).
extern "win64" fn readback_dest(item: *mut u8) -> u64 {
    let g = globals();
    let calls = &g.readback;
    let at = |rva: usize| g.base + rva;
    // SAFETY: the title's functions at their offsets in this build, with the signatures
    // larp read in their disassembly (Microsoft x64).
    let (substitute, blocks, bits, getter, set_getter, copy_wanted, new16, plain_size) = unsafe {
        (
            std::mem::transmute::<usize, extern "win64" fn(u32) -> u32>(at(calls.substitute)),
            std::mem::transmute::<usize, extern "win64" fn(u32, u32, u32) -> u32>(at(calls.blocks)),
            std::mem::transmute::<usize, extern "win64" fn(u32) -> u32>(at(calls.bits)),
            std::mem::transmute::<usize, extern "win64" fn(*mut u8) -> usize>(at(calls.getter)),
            std::mem::transmute::<usize, extern "win64" fn(*mut u8, usize)>(at(calls.set_getter)),
            std::mem::transmute::<usize, extern "win64" fn(usize, u8) -> u64>(at(calls.copy_wanted)),
            std::mem::transmute::<usize, extern "win64" fn(u64) -> u64>(at(calls.new16)),
            std::mem::transmute::<usize, extern "win64" fn(*mut u8) -> u32>(at(calls.plain_size)),
        )
    };
    // SAFETY: the item the title passed and its texture, alive for the call, at the
    // offsets larp documents.
    unsafe {
        let mut format = u32::from(item.add(0xF).read());
        if (format <= 0x37 && (0x0080_0100_0010_0000u64 >> format) & 1 != 0) || format == 0x76 {
            format = substitute(format);
            item.add(0xF).write(format as u8);
        }
        let texture = item.add(0x30).cast::<*mut u8>().read_unaligned();
        let bc = (format.wrapping_sub(0x46) as u8) < 0xF
            || (format.wrapping_sub(0x5E) as u8) < 6
            || (format.wrapping_sub(0x79) as u8) < 4;
        let shift = u32::from(bc) * 2;
        let width = blocks(u32::from(item.add(8).cast::<u16>().read_unaligned()), format, 0);
        let height = blocks(u32::from(item.add(0xA).cast::<u16>().read_unaligned()), format, 0);
        let row = (bits(format).wrapping_mul(width) >> ((shift ^ 3) & 31)).wrapping_add(0xFF) & 0xFFFF_FF00;
        let pitch = if row >= 0x101 { row } else { 0x100 };
        item.add(0x58).cast::<u32>().write_unaligned(pitch);
        let depth = if item.add(0xE).read() == 3 { u32::from(item.add(0xC).cast::<u16>().read_unaligned()) } else { 1 };
        item.add(0x24).cast::<u32>().write_unaligned(depth.wrapping_mul(height).wrapping_mul(pitch >> shift));
        item.add(0x50).cast::<u64>().write_unaligned(0);
        // Card-written texture (water heightfields, shallow-water targets, query items):
        // serve from larp-gpu's readback block in plain linear layout at the item's pitch.
        let resource = texture.add(0x20).cast::<usize>().read_unaligned();
        if super::copyback::card_written(resource) {
            let mut block = [0u64; 4];
            let b = block.as_mut_ptr().cast::<u8>();
            std::ptr::copy_nonoverlapping(item.add(8).cast_const(), b, 14);
            b.add(8).write(0);
            b.add(0xC).write(b.add(0xC).read() & !0x10);
            b.add(0xE).write(texture.add(0x10).read() & 3);
            b.add(0x18).cast::<u32>().write_unaligned(u32::from(texture.add(0xE).cast::<u16>().read_unaligned()));
            b.add(0x1C).write(item.add(0x48).read());
            let layout = getter(b);
            set_getter(item, layout);
            return super::copyback::item_block(item as usize, resource, layout);
        }
        let mut block = [0u64; 4];
        let b = block.as_mut_ptr().cast::<u8>();
        b.cast::<u64>().write_unaligned(texture.add(0x38).cast::<u64>().read_unaligned());
        b.add(6).cast::<u64>().write_unaligned(texture.add(0x3E).cast::<u64>().read_unaligned());
        b.add(0xE).write(texture.add(0x10).read() & 3);
        b.add(0x10).cast::<u64>().write_unaligned(item.add(0x40).cast::<u64>().read_unaligned());
        b.add(0x18).cast::<u32>().write_unaligned(u32::from(texture.add(0xE).cast::<u16>().read_unaligned()));
        b.add(0x1C).write(item.add(0x48).read());
        set_getter(item, getter(b));
        let mut memory = texture.add(0x18).cast::<u64>().read_unaligned();
        if memory == 0 {
            // The resource's GPU address (its vtable's +88).
            let resource = texture.add(0x20).cast::<*mut usize>().read_unaligned();
            let vtable = resource.read() as *const usize;
            let gpu_address: extern "win64" fn(*mut usize) -> u64 = std::mem::transmute(vtable.add(11).read());
            memory = gpu_address(resource);
        }
        let bytes = u32::from(texture.add(0xC).cast::<u16>().read_unaligned() & 0xFFF)
            .wrapping_mul(texture.add(8).cast::<u32>().read_unaligned());
        if copy_wanted(texture.add(0x30).cast::<usize>().read_unaligned(), texture.add(0x44).read()) != 0 {
            memory = new16(u64::from(bytes));
            item.add(0x50).cast::<u64>().write_unaligned(memory);
        }
        item.add(0x18).cast::<u64>().write_unaligned(memory);
        let size = if bytes != 0 { bytes } else { plain_size(item.add(8)) };
        item.add(0x24).cast::<u32>().write_unaligned(size);
        u64::from(size)
    }
}

/// Replaces the streaming pager's entry points in the image at `base` with larp-gpu's
/// allocator. All or none: every entry is compared before the first is written.
pub fn stream_pager(hash: &str, base: usize) -> Result<(), String> {
    let p = larp_game::hooks::hooks(hash).and_then(|h| h.stream_pager).ok_or("no table of the pager's entry points")?;
    let replacements = [
        ("xmem_pager_init", p.init, pager_init as *const () as usize),
        ("xmem_pager_alloc_resource_map", p.alloc_map, pager_alloc_map as *const () as usize),
        ("xmem_pager_free_resource_map", p.free_map, pager_free_map as *const () as usize),
        ("xmem_pager_span_encode", p.span_encode, pager_span_encode as *const () as usize),
        ("xmem_readback_item_alloc_dest_q", p.readback_dest, readback_dest as *const () as usize),
    ];
    // SAFETY: the image is mapped at `base`; each entry's bytes are read.
    let differs = replacements
        .iter()
        .find(|(_, f, _)| unsafe { std::slice::from_raw_parts((base + f.rva) as *const u8, f.entry.len()) } != f.entry);
    if let Some((name, f, _)) = differs {
        return Err(format!("{name} at title+{:#x} is not the code the table names", f.rva));
    }
    let _ = GLOBALS.set(Globals {
        window_a: base + p.window_a,
        window_size: base + p.window_size,
        window_b: base + p.window_b,
        prereserved: base + p.prereserved,
        prereserved_size: base + p.prereserved_size,
        readback: p.readback_calls,
        base,
    });
    larp_gpu::pager::install(
        larp_gpu::pager::Title {
            lock: base + p.lock,
            lock_fn: base + p.lock_fn,
            unlock_fn: base + p.unlock_fn,
            used: base + p.used,
            budget: base + p.budget,
            starved: base + p.starved,
            peak: base + p.peak,
            categories: base + p.categories,
        },
        crate::host::dstorage::destination_in_flight,
        None,
    );
    for (name, f, hook) in replacements {
        // SAFETY: the table is for this exact image (its hash), mapped at `base`, its
        // entries compared above, and no title code runs yet.
        if let Err(e) = unsafe { patch::replace(base + f.rva, f.entry, hook) } {
            // Half replaced, hand-outs and releases would go to two allocators.
            panic!("{name} at title+{:#x} not replaced after its entry was compared: {e}", f.rva);
        }
    }
    Ok(())
}
