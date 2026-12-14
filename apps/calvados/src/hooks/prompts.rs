//! Live in-game button prompt icon replacement (PC keyboard key caps, PlayStation DualSense
//! symbols, or stock Xbox icons), using `crates/larp-game/src/prompts` with macOS CoreText
//! glyph outlines.

use std::sync::atomic::{AtomicU8, Ordering};

use larp_game::prompts::Style;

use crate::host::mnk::PromptMode;

/// Live prompt mode (`0`=Auto, `1`=Keys, `2`=PlayStation, `3`=Xbox), switchable in real time
/// from the Control Center overlay.
static LIVE_MODE: AtomicU8 = AtomicU8::new(0);

fn mode_to_u8(m: PromptMode) -> u8 {
    match m {
        PromptMode::Auto => 0,
        PromptMode::Keys => 1,
        PromptMode::PlayStation => 2,
        PromptMode::Xbox => 3,
    }
}

fn u8_to_mode(v: u8) -> PromptMode {
    match v {
        1 => PromptMode::Keys,
        2 => PromptMode::PlayStation,
        3 => PromptMode::Xbox,
        _ => PromptMode::Auto,
    }
}

/// Switches the active Scaleform button prompt icon set live without restarting.
pub fn set_live_mode(mode: PromptMode) {
    LIVE_MODE.store(mode_to_u8(mode), Ordering::Relaxed);
}

/// Returns the current live button prompt mode.
pub fn live_mode() -> PromptMode {
    u8_to_mode(LIVE_MODE.load(Ordering::Relaxed))
}

/// Installs the live icon-movie prompt replacement hook on `exe`, loading both keyboard
/// key caps and PlayStation glyphs so the Control Center can switch between Auto, Key Caps,
/// PlayStation, and stock Xbox prompts in real time.
pub fn install(hash: &str, exe: &'static crate::modules::Module) -> Result<Option<String>, String> {
    let Some(build) = larp_game::identify(hash) else {
        return Ok(None);
    };
    let mode = crate::host::mnk::prompt_mode();
    set_live_mode(mode);
    if crate::host::mnk::enabled() {
        larp_game::prompts::use_bound_keys(crate::host::mnk::bound_keys());
    }

    let styles = vec![Style::KeyCaps, Style::PlayStation];
    let pick: larp_game::prompts::hook::Pick = Box::new(|| match live_mode() {
        PromptMode::Auto => crate::host::gameinput::active_prompt_style(),
        PromptMode::Keys => Some(Style::KeyCaps),
        PromptMode::PlayStation => Some(Style::PlayStation),
        PromptMode::Xbox => None,
    });
    let label = match mode {
        PromptMode::Keys => "live prompts (PC keyboard key caps)",
        PromptMode::PlayStation => "live prompts (PlayStation symbols)",
        PromptMode::Auto => "live auto prompts (KBM / PlayStation / Xbox)",
        PromptMode::Xbox => "live prompts (Xbox default, switchable in F10)",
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
