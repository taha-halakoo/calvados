//! Ultrawide & arbitrary-resolution support (`crates/larp-ultrawide` / VI-Ultrawide v0.1.9)
//! applied directly to the mapped title image before title code runs.

use std::cell::Cell;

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
        let addr = crate::patch::near(base, bytes).ok()?;
        let rva = addr.checked_sub(base)?;
        near_range.set(Some((rva, bytes.next_multiple_of(16))));
        Some(addr)
    };
    let write = |rva: usize, old: &[u8], new: &[u8]| -> Result<(), String> {
        if !in_bounds(rva, new.len()) {
            return Err(format!("patch at +{rva:#x} ({} bytes) out of bounds", new.len()));
        }
        // SAFETY: verified in bounds of mapped image or our near RWX page, before title runs.
        unsafe { crate::patch::patch(base + rva, old, new) }.map_err(|e| e.to_string())
    };

    let count = larp_ultrawide::apply_to_mapped_image(
        base,
        res,
        fov,
        hud_scale,
        loading_fill,
        true,
        &read,
        &alloc_near,
        &write,
    )?;
    let ui = larp_ultrawide::ui_size(res);
    Ok(Some(format!("ultrawide {}x{} (UI {}x{}, {count} patches)", res.0, res.1, ui.0, ui.1)))
}
