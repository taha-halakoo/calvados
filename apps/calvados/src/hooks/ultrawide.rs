//! Ultrawide & arbitrary-resolution support (`crates/larp-ultrawide` / VI-Ultrawide v0.1.9)
//! applied directly to the mapped title image before title code runs.

use std::cell::Cell;
use std::sync::atomic::{AtomicUsize, Ordering};

/// Base address of the writable 16 KiB HUD data page (`tids[8]` at `+0x00`, scaled UI
/// `(w, h)` at `+0x20`, live switch byte at `+0x28`: `0`=scaled, `1`=native, `2`=HUD-only).
static HUD_DATA_ADDR: AtomicUsize = AtomicUsize::new(0);

/// Keeps the VI-Ultrawide HUD stub switch byte (`+0x28`) locked at `0` (all UI sites consistent).
/// Switching `+0x28` to `1` or `2` mid-run leaves the UI render target / Series S UI plane /
/// `menu_cave` / `pause_map` at the scaled size (5160x2160) while Scaleform menus lay out at
/// native size (3440x1440), shrinking menus to the top-left 2/3x2/3 corner. Instead, Native
/// 1:1 UI (`hud_mode = 1`) is applied consistently at startup via `native_ui = true`.
pub fn set_live_hud_mode(_mode: u8) -> bool {
    let base = HUD_DATA_ADDR.load(Ordering::Acquire);
    if base == 0 {
        return false;
    }
    // SAFETY: `base` is our 16 KiB RW `HUD_DATA_SIZE` page; `+0x28` stays 0 for consistent UI sizing.
    unsafe { ((base + 0x28) as *mut u8).write_volatile(0) };
    true
}

/// Returns the current live HUD scaling mode (`0..=2`), or `None` if ultrawide HUD stubs are not active.
pub fn live_hud_mode() -> Option<u8> {
    let base = HUD_DATA_ADDR.load(Ordering::Acquire);
    if base == 0 {
        return None;
    }
    // SAFETY: `base + 0x28` is our 16 KiB RW switch byte.
    Some(unsafe { ((base + 0x28) as *const u8).read_volatile() })
}

/// Applies VI-Ultrawide's resolution, aspect-ratio, camera FOV, and 4K-proportion HUD/menu
/// scaling patches to the title image mapped at `base` (size `image_size`) when the chosen
/// output size is not one of the title's stock 16:9 sizes (e.g. 3440x1440 21:9, 2560x1080)
/// or when `CALVADOS_FOV` / `CALVADOS_HUD_SCALE` is set.
pub fn install(base: usize, image_size: usize) -> Result<Option<String>, String> {
    if !crate::gpu::needs_ultrawide_patches() {
        return Ok(None);
    }
    let res = crate::gpu::output_size();
    let fov = crate::gpu::fov_scale();
    let hud_scale = crate::gpu::hud_scale();
    let loading_fill = std::env::var("CALVADOS_LOADING_ART")
        .is_ok_and(|v| v.trim().eq_ignore_ascii_case("fill"));

    // Remember any near RWX page allocated for HUD stubs so `read` and `write` accept RVAs
    // into it in addition to the mapped title image.
    let near_range: Cell<Option<(usize, usize)>> = Cell::new(None);
    let in_bounds = |rva: usize, n: usize| -> bool {
        if rva.checked_add(n).is_some_and(|end| end <= image_size) {
            return true;
        }
        if let Some((near_rva, near_len)) = near_range.get() {
            if rva >= near_rva && rva.checked_add(n).is_some_and(|end| end <= near_rva + near_len) {
                return true;
            }
        }
        false
    };
    let read = |rva: usize, n: usize| -> Option<Vec<u8>> {
        if !in_bounds(rva, n) {
            return None;
        }
        // SAFETY: `in_bounds` verified `[base + rva, base + rva + n)` lies within the mapped
        // title image or our near RWX page, and no title thread runs yet.
        let slice = unsafe { std::slice::from_raw_parts((base + rva) as *const u8, n) };
        Some(slice.to_vec())
    };
    let alloc_near = |bytes: usize| -> Option<usize> {
        // Split `HUD_MEM` on Apple Silicon's 16 KiB hardware page boundary:
        // `[0..HUD_DATA_SIZE)` is sealed `PROT_READ | PROT_WRITE` (holds runtime `tids`, `gs`,
        // `off`), while `[HUD_DATA_SIZE..bytes)` is sealed `PROT_READ | PROT_EXEC` (code only).
        let addr = if bytes == larp_ultrawide::HUD_MEM {
            crate::patch::near_split(
                base,
                larp_ultrawide::HUD_DATA_SIZE,
                bytes - larp_ultrawide::HUD_DATA_SIZE,
            )
            .ok()?
        } else {
            crate::patch::near(base, bytes).ok()?
        };
        let rva = addr.checked_sub(base)?;
        near_range.set(Some((rva, bytes.next_multiple_of(16))));
        if bytes == larp_ultrawide::HUD_MEM {
            HUD_DATA_ADDR.store(addr, Ordering::Release);
        }
        Some(addr)
    };
    let write = |rva: usize, old: &[u8], new: &[u8]| -> Result<(), String> {
        if !in_bounds(rva, new.len()) {
            return Err(format!("patch at +{rva:#x} ({} bytes) out of bounds", new.len()));
        }
        // SAFETY: verified in bounds of mapped image or our near RWX page, before title runs.
        unsafe { crate::patch::patch(base + rva, old, new) }.map_err(|e| e.to_string())
    };

    let saved_hud_mode = crate::settings::snapshot().hud_mode;
    let native_ui = saved_hud_mode == 1;
    let count = larp_ultrawide::apply_to_mapped_image(
        base,
        res,
        fov,
        hud_scale,
        loading_fill,
        true,
        native_ui,
        &read,
        &alloc_near,
        &write,
    )?;
    set_live_hud_mode(0);
    let ui = larp_ultrawide::ui_size_for(res, hud_scale, native_ui);
    let label = crate::gpu::aspect_label(res.0, res.1);
    let mode_tag = if native_ui { "native-1:1" } else { "scaled-4k" };
    Ok(Some(format!(
        "any-aspect {}x{} ({label}, UI {}x{}, hud={mode_tag}, {count} patches)",
        res.0, res.1, ui.0, ui.1
    )))
}
