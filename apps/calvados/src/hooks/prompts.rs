//! Live in-game button prompt icon replacement (PC keyboard key caps, PlayStation DualSense
//! symbols, or stock Xbox icons), using `crates/larp-game/src/prompts` with macOS CoreText
//! glyph outlines.

use larp_game::prompts::Style;

use crate::host::mnk::PromptMode;

/// Installs the live icon-movie prompt replacement hook on `exe`.
pub fn install(hash: &str, exe: &'static crate::modules::Module) -> Result<Option<String>, String> {
    let Some(build) = larp_game::identify(hash) else {
        return Ok(None);
    };
    let mode = crate::host::mnk::prompt_mode();
    if mode == PromptMode::Xbox {
        return Ok(None);
    }
    if crate::host::mnk::enabled() {
        larp_game::prompts::use_bound_keys(crate::host::mnk::bound_keys());
    }

    let (styles, pick, label): (Vec<Style>, larp_game::prompts::hook::Pick, &str) = match mode {
        PromptMode::Keys => (
            vec![Style::KeyCaps],
            Box::new(|| Some(Style::KeyCaps)),
            "PC keyboard key caps",
        ),
        PromptMode::PlayStation => (
            vec![Style::PlayStation],
            Box::new(|| Some(Style::PlayStation)),
            "PlayStation symbols",
        ),
        PromptMode::Auto => (
            vec![Style::KeyCaps, Style::PlayStation],
            Box::new(|| crate::host::gameinput::active_prompt_style()),
            "live auto prompts (KBM / PlayStation / Xbox)",
        ),
        PromptMode::Xbox => return Ok(None),
    };

    let base = exe.m.base;
    let image_size = exe.m.size;
    // SAFETY: mapped title image for this exact build hash, before any title thread runs.
    unsafe {
        larp_game::prompts::hook::install_mapped(
            base,
            image_size,
            build.key_prompts,
            styles,
            pick,
            |slot_addr, old_ptr, new_ptr| {
                crate::patch::patch(slot_addr, &(old_ptr as u64).to_le_bytes(), &(new_ptr as u64).to_le_bytes())
                    .map_err(|e| e.to_string())
            },
            |at, entry, hook| crate::patch::detour(at, entry, &[], hook).map_err(|e| e.to_string()),
        )
    }
    .map_err(|e| e.to_string())?;

    Ok(Some(label.to_owned()))
}
