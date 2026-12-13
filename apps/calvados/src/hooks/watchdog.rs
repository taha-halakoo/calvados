//! The title's watchdog and the render phases' pipelines, as larp (`apps/larp/src/run.rs`,
//! `hooks.rs` `render_phases_create`; `larp_loader::watchdog_heartbeat`).
//!
//! The watchdog: a thread of the title's looks once a second at a heartbeat the title
//! stores a time in as it advances (title+0x71b6338 in build 1.0.2.1) and ends the process
//! when it has not changed for 30 looks in a row (it writes to address 0: the crash its
//! reporter shows). larp-gpu feeds it (adds to it) while pipelines are queued or a title
//! thread waits for one (`larp_gpu::pipeline::feed_watchdog_at`); told where it is, it
//! also has draws wait for a pipeline being made instead of dropping them.
//! `CALVADOS_WATCHDOG=fed` feeds it all the time, to see whether a long stall ends.
//!
//! `frame_render_phases_create`: builds the render phases after the start is pressed, and
//! creates the title's second batch of pipelines; the title then waits there for the
//! layer's host pipelines too, so its world starts with them made.

use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

/// First 16 hex digits of the BLAKE3 of the Series X 1.0.2.1 executable (larp's).
const BUILD_1_0_2_1: &str = "b99f876b74d4a77f";
/// The watchdog's heartbeat in that build.
const HEARTBEAT: usize = 0x71b_6338;

/// Tells larp-gpu where the heartbeat is, and with `CALVADOS_WATCHDOG=fed` feeds it twice a
/// second for the whole run. Before the title runs.
pub fn heartbeat(hash: &str, base: usize) -> Result<&'static str, String> {
    if !hash.starts_with(BUILD_1_0_2_1) {
        return Err("no heartbeat known for this build".into());
    }
    let at = base + HEARTBEAT;
    larp_gpu::pipeline::feed_watchdog_at(at);
    if std::env::var("CALVADOS_WATCHDOG").is_ok_and(|v| v == "fed") {
        let _ = std::thread::Builder::new().name("calvados: watchdog fed".into()).spawn(move || loop {
            std::thread::sleep(std::time::Duration::from_millis(500));
            // SAFETY: the heartbeat of this build, an aligned 8-byte value in the title's
            // mapped data; the title only stores times there and compares them.
            unsafe { (*(at as *const AtomicU64)).fetch_add(1, Ordering::Relaxed) };
        });
        return Ok("watchdog fed all the time (CALVADOS_WATCHDOG=fed)");
    }
    Ok("watchdog fed while pipelines are made")
}

/// `frame_render_phases_create` as it was.
static PHASES_CREATE: AtomicUsize = AtomicUsize::new(0);

/// In place of `frame_render_phases_create()`: the function, then the layer's wait for the
/// host pipelines of what it created.
extern "win64" fn phases_created() -> u64 {
    // SAFETY: the function as it was; it takes no argument.
    let original: extern "win64" fn() -> u64 = unsafe { std::mem::transmute(PHASES_CREATE.load(Ordering::Acquire)) };
    let result = original();
    let began = std::time::Instant::now();
    larp_gpu::pipeline::wait_until_all_made();
    eprintln!(
        "calvados: the title's render phases are built (after the start press); held {:.1} s for their pipelines",
        began.elapsed().as_secs_f64()
    );
    result
}

/// Detours `frame_render_phases_create`. Before the title runs.
pub fn render_phases_create(hash: &str, base: usize) -> Result<(), String> {
    let f = larp_game::hooks::hooks(hash)
        .and_then(|h| h.render_phases_create)
        .ok_or("no table for this build")?;
    // SAFETY: the table is for this exact image (its hash), mapped at `base`, and no title
    // code runs yet.
    let original = unsafe { crate::patch::detour(base + f.rva, f.entry, f.rip_relative, phases_created as *const () as usize) }
        .map_err(|e| e.to_string())?;
    PHASES_CREATE.store(original, Ordering::Release);
    Ok(())
}
