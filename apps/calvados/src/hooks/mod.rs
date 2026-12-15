//! larp's title hooks (`apps/larp/src/hooks.rs`), applied by Calvados: changes to a known
//! build of a title, made before it runs, from `larp-game`'s tables for that build (found
//! by the BLAKE3 hash of the executable). Under larp a title never runs without them; the
//! paths they take out (the streaming pager's page pool, for one) are paths the layer
//! does not serve.
//!
//! Ported (2026-12-13): every hook larp's release build installs before the title runs
//! (`apps/larp/src/run.rs`), in its order, except `recording_threads` (more recording
//! threads than the title's five: larp's code relocation is not ported), `settings` and the
//! gameplay options (larp-hle's settings layer), the upscaler and Reflex hooks, and the
//! diagnostics-only `mip_counts` and `speech`. `memory`, `pieces`, `streamed`, `rest`,
//! `heap_events` and `weather` are larp's code moved over mechanically (`extern "win64"`,
//! [`crate::patch`], larp-gpu for larp-hle).

mod bvh;
mod copyback;
pub mod game_settings;
mod heap_events;
mod memory;
mod mips;
pub mod mouselook;
mod pager;
mod pieces;
pub mod population;
pub mod prompts;
mod rest;
mod streamed;
mod tables;
pub mod ultrawide;
pub mod upscaler;
mod watchdog;
mod weather;

/// Applies the hooks for the executable at `path` (mapped as `exe`), if it is a build
/// `larp-game` has tables for. Call before the title runs.
pub fn install(path: &std::path::Path, exe: &'static crate::modules::Module) {
    let base = exe.m.base;
    let image_size = exe.m.size;
    let hash = match hash(path) {
        Ok(h) => h,
        Err(e) => {
            eprintln!("calvados: hooks: the executable could not be hashed ({e}): none applied");
            return;
        }
    };
    let Some(_) = larp_game::hooks::hooks(&hash) else {
        eprintln!("calvados: hooks: no tables for this build (BLAKE3 {}…): it runs unchanged", &hash[..16]);
        return;
    };
    let mut applied = Vec::new();
    // In larp's order (`apps/larp/src/run.rs`). Not ported: `recording_threads` (more
    // recording threads than the title's five; needs larp's code relocation), the
    // gameplay options and `settings` (larp-hle's settings layer), the upscaler hooks.
    rest::constant_uploads(&hash, base);
    rest::fence_wait(&hash, base);
    applied.push("constant uploads, fence wait");
    match memory::capacities(&hash, base) {
        Ok(what) => applied.push(Box::leak(what.into_boxed_str()) as &str),
        Err(e) => eprintln!("calvados: hooks: capacities not applied ({e}): the console's heap and alias pool sizes"),
    }
    match ultrawide::install(base, image_size) {
        Ok(Some(what)) => applied.push(Box::leak(what.into_boxed_str()) as &str),
        Ok(None) => {}
        Err(e) => eprintln!("calvados: hooks: ultrawide patches not applied ({e})"),
    }
    match upscaler::install(&hash, exe) {
        Ok(Some(what)) => applied.push(Box::leak(what.into_boxed_str()) as &str),
        Ok(None) => {}
        Err(e) => eprintln!("calvados: hooks: upscaler not applied ({e}): title keeps its own upscaler"),
    }
    match game_settings::install(&hash, base) {
        Ok(Some(what)) => applied.push(Box::leak(what.into_boxed_str()) as &str),
        Ok(None) => {}
        Err(e) => eprintln!("calvados: hooks: native game settings not applied ({e})"),
    }
    match population::install(&hash, base) {
        Ok(Some(what)) => applied.push(Box::leak(what.into_boxed_str()) as &str),
        Ok(None) => {}
        Err(e) => eprintln!("calvados: hooks: population density not applied ({e})"),
    }
    match memory::range_allocator(&hash, base) {
        Ok(()) => applied.push("range allocator locked"),
        Err(e) => eprintln!("calvados: hooks: range allocator not locked ({e})"),
    }
    match pieces::install(&hash, base) {
        Ok(()) => applied.push("buffer pieces"),
        Err(e) => eprintln!("calvados: hooks: buffer pieces not applied ({e})"),
    }
    match bvh::install(&hash, base) {
        Ok(()) => applied.push("ray-tracing builder on the host"),
        Err(e) => eprintln!("calvados: hooks: ray-tracing builder not hooked ({e}): the title's structures are not built"),
    }
    match pager::stream_pager(&hash, base) {
        Ok(()) => applied.push("stream pager"),
        Err(e) => eprintln!("calvados: hooks: stream pager not applied: {e}"),
    }
    // After the stream pager, as larp: mip streaming served only under handles.
    match mips::install(&hash, base) {
        Ok(()) => applied.push("mip streaming"),
        Err(e) => eprintln!("calvados: hooks: mip streaming not applied: {e}"),
    }
    streamed::streamed_final(&hash, base);
    applied.push("streamed chunks final");
    match tables::global_tables(&hash, base) {
        Ok(()) => applied.push("global tables"),
        Err(e) => eprintln!("calvados: hooks: global tables not applied ({e}): threads may rewrite a shared table while another reads it"),
    }
    match tables::descriptor_tables(&hash, base) {
        Ok(()) => applied.push("descriptor tables"),
        Err(e) => eprintln!("calvados: hooks: descriptor tables not applied ({e}): every draw that reads a descriptor table is dropped"),
    }
    streamed::wcheap_final(&hash, base);
    applied.push("write-combined heap final");
    rest::view_pool_free(&hash, base);
    rest::stream_band_choice(&hash, base);
    weather::install(&hash, base);
    match copyback::install(&hash, base) {
        Ok(()) => applied.push("copies back (water & GPU readback)"),
        Err(e) => eprintln!("calvados: hooks: copies back not applied ({e}): CPU water/texture readbacks stay uncopied"),
    }
    rest::video_planes(&hash, base);
    heap_events::heap_events(&hash, base);
    applied.push("view pool frees, stream bands, weather, video planes, heap events");
    match watchdog::render_phases_create(&hash, base) {
        Ok(()) => applied.push("render phases held for their pipelines"),
        Err(e) => eprintln!("calvados: hooks: render phases not held ({e}): the world may start with pipelines unmade"),
    }
    match watchdog::heartbeat(&hash, base) {
        Ok(what) => applied.push(what),
        Err(e) => eprintln!("calvados: hooks: the title's watchdog is never fed ({e})"),
    }
    match mouselook::install(&hash, base) {
        Ok(Some(what)) => applied.push(Box::leak(what.into_boxed_str()) as &str),
        Ok(None) => {}
        Err(e) => eprintln!("calvados: hooks: 1:1 mouse look not applied ({e}): mouse uses right stick"),
    }
    match prompts::install(&hash, exe) {
        Ok(Some(what)) => applied.push(Box::leak(what.into_boxed_str()) as &str),
        Ok(None) => {}
        Err(e) => eprintln!("calvados: hooks: button prompt icons not applied ({e}): Xbox icons kept"),
    }
    eprintln!("calvados: hooks for this build (BLAKE3 {}…): {}", &hash[..16], applied.join(", "));
}

/// The BLAKE3 hash of the file at `path`, as lowercase hex.
fn hash(path: &std::path::Path) -> std::io::Result<String> {
    use std::io::Read;
    let mut file = std::fs::File::open(path)?;
    let mut hasher = blake3::Hasher::new();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hasher.finalize().to_hex().to_string())
}


/// The title's static TLS block of the calling thread (its slot in the thread's TLS array),
/// as larp's `title_tls_block`: code of ours doing what a title function does reads its
/// thread state there.
pub(crate) fn title_tls_block() -> usize {
    let array: usize;
    // SAFETY: reads the TEB's pointer to the calling thread's TLS array.
    unsafe { std::arch::asm!("mov {}, gs:[0x58]", out(reg) array, options(nostack, readonly, preserves_flags)) };
    let index = crate::modules::title_tls_index().unwrap_or(0);
    // SAFETY: the array has a slot for every TLS index of the process.
    unsafe { ((array + index * 8) as *const usize).read() }
}
