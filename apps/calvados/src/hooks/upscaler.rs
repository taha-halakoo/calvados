//! Upscaler (Apple MetalFX Temporal Scaler via D3DMetal NGX) and Frame Generation
//! (Apple MetalFX Frame Interpolation via D3DMetal NGX Feature 11), ported from
//! `apps/larp/src/hooks.rs` (`upscaler_mode`, `camera_source`, `reflex`) and
//! `apps/larp/src/run.rs` (`dlss`).

use std::sync::OnceLock;
use std::sync::atomic::{AtomicUsize, Ordering};

static PICK_MODE: AtomicUsize = AtomicUsize::new(0);
static UPSCALER_CAPS: AtomicUsize = AtomicUsize::new(0);
static FSR_RENDER_SIZE: AtomicUsize = AtomicUsize::new(0);
static RESET_SIZES: AtomicUsize = AtomicUsize::new(0);
static RENDER_BEGIN: AtomicUsize = AtomicUsize::new(0);
static VIEWPORTS: OnceLock<(larp_game::hooks::Viewports, usize, usize)> = OnceLock::new();
static LIVE_CAM_ASPECT_BITS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
static LIVE_CAM_FOV_BITS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// Returns `(aspect, fov_degrees)` last read from GTA VI's live viewport table, if in-world.
pub fn live_camera_aspect_fov() -> Option<(f32, f32)> {
    let a = f32::from_bits(LIVE_CAM_ASPECT_BITS.load(Ordering::Relaxed));
    let f = f32::from_bits(LIVE_CAM_FOV_BITS.load(Ordering::Relaxed));
    (a > 0.1 && a.is_finite() && f > 1.0 && f.is_finite()).then_some((a, f))
}

/// Parses `CALVADOS_RENDER_SCALE` / `LARP_RENDER_SCALE`: preset name or float in `0.50..=1.0` (below 0.5 MetalFX stretches over 2x: 870x368 on 21:9 looked broken).
/// Default on macOS: `0.50` (Performance, e.g. 1720x720 -> 3440x1440 via MetalFX).
/// `CALVADOS_RENDER_SCALE=off` (`upscaler = 0`): the title's own upscaler.
fn upscaler_off() -> bool {
    std::env::var("CALVADOS_RENDER_SCALE").is_ok_and(|v| v.trim().eq_ignore_ascii_case("off"))
}

fn render_scale_env() -> f64 {
    let raw = std::env::var("CALVADOS_RENDER_SCALE")
        .or_else(|_| std::env::var("LARP_RENDER_SCALE"))
        .unwrap_or_default();
    let t = raw.trim().to_ascii_lowercase();
    match t.as_str() {
        "" | "performance" | "perf" => 0.50,
        "ultra-performance" | "ultra_performance" | "ultraperf" | "up" => 0.50,
        "balanced" | "bal" => 0.58,
        "quality" | "qual" => 0.67,
        "ultra-quality" | "ultra_quality" | "uq" => 0.77,
        "native" | "dlaa" => 1.0,
        // `upscaler = 0`: the title's own upscaler (TAA2) at its own scale; larp scales
        // nothing (this was read as 0.50 before, and reported so).
        "off" => 1.0,
        _ => t.parse::<f64>().ok().filter(|v| v.is_finite()).map(|v| v.clamp(0.50, 1.0)).unwrap_or(0.50),
    }
}

/// Parses `CALVADOS_SHARPEN` (`0.0..=1.0`, default `0.35` AMD RCAS).
fn sharpen_env() -> f64 {
    std::env::var("CALVADOS_SHARPEN")
        .ok()
        .and_then(|v| v.trim().parse::<f64>().ok())
        .filter(|v| v.is_finite())
        .map(|v| v.clamp(0.0, 1.0))
        .unwrap_or(0.35)
}

/// Parses `CALVADOS_FRAME_GEN` (`1`/`on`/`2x`/`metalfx` enables 2x FG; default `0` on macOS
/// to keep input-to-photon latency minimal at low base FPS and save GPU compute time).
fn frame_gen_env() -> u32 {
    match std::env::var("CALVADOS_FRAME_GEN").ok().as_deref().map(str::trim) {
        Some(v) if matches!(v.to_ascii_lowercase().as_str(), "1" | "on" | "true" | "yes" | "2x" | "metalfx") => 1,
        _ => 0,
    }
}

extern "win64" fn upscaler_mode_picked() -> u32 {
    // SAFETY: trampoline written before this detour can run.
    let original: extern "win64" fn() -> u32 = unsafe { std::mem::transmute(PICK_MODE.load(Ordering::Acquire)) };
    let picked = original();
    // SAFETY: mapped title global byte.
    let caps = unsafe { (UPSCALER_CAPS.load(Ordering::Relaxed) as *const u8).read_volatile() };
    let answered = if picked == 6 && caps & 0x40 != 0 && larp_gpu::dlss::answers() {
        7
    } else if picked == 7 && !larp_gpu::dlss::answers() {
        6
    } else {
        picked
    };
    larp_gpu::dlss::mode_picked(picked, answered);
    answered
}

extern "win64" fn reset_sizes() {
    larp_gpu::dlss::resetting();
    // SAFETY: trampoline written before this detour can run.
    let original: extern "win64" fn() = unsafe { std::mem::transmute(RESET_SIZES.load(Ordering::Acquire)) };
    original();
}

extern "win64" fn fsr_render_size(fsr: usize, width: *mut i32, height: *mut i32, out_width: i32, out_height: i32) -> i32 {
    type Original = extern "win64" fn(usize, *mut i32, *mut i32, i32, i32) -> i32;
    // SAFETY: trampoline written before this detour can run.
    let original: Original = unsafe { std::mem::transmute(FSR_RENDER_SIZE.load(Ordering::Acquire)) };
    original(fsr, width, height, out_width, out_height);
    let (w, h) = larp_gpu::dlss::render_size(out_width, out_height);
    // SAFETY: output pointers just written by `original`.
    unsafe {
        width.write(w);
        height.write(h);
    }
    h
}

extern "win64" fn render_frame_begin(token: u64) -> u64 {
    larp_gpu::dlss::render_frame_begins();
    type Original = extern "win64" fn(u64) -> u64;
    // SAFETY: trampoline written before this detour can run.
    let original: Original = unsafe { std::mem::transmute(RENDER_BEGIN.load(Ordering::Acquire)) };
    original(token)
}

fn camera() -> Option<larp_gpu::dlssfg::Camera> {
    let &(v, base, tls_index) = VIEWPORTS.get()?;
    let array: usize;
    // SAFETY: reads TEB's ThreadLocalStoragePointer.
    unsafe { std::arch::asm!("mov {}, gs:[0x58]", out(reg) array, options(nostack, readonly, preserves_flags)) };
    if array == 0 {
        return None;
    }
    // SAFETY: title's TLS block and mapped viewport table, bounds-checked.
    unsafe {
        let block = ((array + 8 * tls_index) as *const usize).read();
        if block == 0 {
            return None;
        }
        let flags = ((block + v.thread_flags) as *const u32).read_unaligned();
        let index = ((base + v.index[usize::from(flags & v.thread_mask != 0)]) as *const i32).read_volatile();
        if !(0..16).contains(&index) {
            return None;
        }
        let record = base + v.table + index as usize * v.record;
        let matrix = ((record + v.camera) as *const [[f32; 4]; 4]).read_volatile();
        let [near, far, fov_degrees, aspect] = ((record + v.perspective) as *const [f32; 4]).read_volatile();
        if aspect > 0.1 && aspect.is_finite() {
            LIVE_CAM_ASPECT_BITS.store(aspect.to_bits(), Ordering::Relaxed);
            LIVE_CAM_FOV_BITS.store(fov_degrees.to_bits(), Ordering::Relaxed);
            static LOGGED_CAM: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
            if !LOGGED_CAM.swap(true, Ordering::Relaxed) {
                let (ow, oh) = crate::gpu::output_size();
                let out_aspect = f64::from(ow) / f64::from(oh.max(1));
                eprintln!(
                    "calvados: camera: live projection aspect={aspect:.4} fov={fov_degrees:.1} deg (output {ow}x{oh} = {out_aspect:.4})"
                );
            }
        }
        Some(larp_gpu::dlssfg::Camera { matrix, near, far, fov_degrees, aspect })
    }
}

/// Installs MetalFX Temporal Upscaling + MetalFX Frame Generation hooks on `exe`.
pub fn install(hash: &str, exe: &'static crate::modules::Module) -> Result<Option<String>, String> {
    let base = exe.m.base;
    let Some(hooks) = larp_game::hooks::hooks(hash) else {
        return Ok(None);
    };
    let Some(mode) = hooks.upscaler_mode else {
        return Ok(None);
    };
    if !larp_gpu::dlss::wanted() {
        return Ok(None);
    }

    const DLL: &str = "amd_fidelityfx_loader_xbox";
    let imports = [
        ("ffxCreateContext", larp_gpu::dlss::create_context as *const () as usize),
        ("ffxDestroyContext", larp_gpu::dlss::destroy_context as *const () as usize),
        ("ffxDispatch", larp_gpu::dlss::dispatch as *const () as usize),
        ("ffxQuery", larp_gpu::dlss::query as *const () as usize),
    ];
    if let Some((missing, _)) = imports.iter().find(|(sym, _)| crate::modules::bound_import(exe, DLL, sym).is_none()) {
        return Err(format!("missing import {DLL}!{missing}"));
    }

    let scale = render_scale_env();
    let sharpen = sharpen_env();
    let fg_want = frame_gen_env();
    larp_gpu::dlss::ask_scale(scale);
    larp_gpu::sharpen::ask(sharpen);

    // Avoid initializing D3DMetal GPU device during `CALVADOS_LOAD_ONLY=1`.
    if std::env::var_os("CALVADOS_LOAD_ONLY").is_some() {
        return Ok(Some(format!(
            "upscaler hooks verified ({}, sharpen {:.2}, FG {}x; skipped GPU init in LOAD_ONLY)",
            if upscaler_off() { "the title's own upscaler".to_owned() } else { format!("scale {:.0}%", scale * 100.0) },
            sharpen,
            fg_want + 1
        )));
    }

    let prepared = larp_gpu::dlss::prepare().map_err(|why| {
        larp_gpu::dlss::missing(larp_gpu::dlss::DLSS, &why);
        larp_gpu::dlss::not_used(&why);
        why
    })?;
    eprintln!("calvados: upscaler: MetalFX/NGX ready ({prepared})");

    for (sym, entry) in imports {
        crate::modules::hook_import(exe, DLL, sym, entry)
            .ok_or_else(|| format!("could not hook import {DLL}!{sym}"))?;
    }

    UPSCALER_CAPS.store(base + mode.caps, Ordering::Relaxed);
    // SAFETY: verified table for this image hash, before any title thread runs.
    let orig_rs = unsafe {
        crate::patch::detour(
            base + mode.render_size.rva,
            mode.render_size.entry,
            mode.render_size.rip_relative,
            fsr_render_size as *const () as usize,
        )
    }
    .map_err(|e| format!("render_size detour: {e}"))?;
    FSR_RENDER_SIZE.store(orig_rs, Ordering::Release);

    let orig_pick = unsafe {
        crate::patch::detour(
            base + mode.pick.rva,
            mode.pick.entry,
            mode.pick.rip_relative,
            upscaler_mode_picked as *const () as usize,
        )
    }
    .map_err(|e| format!("pick_mode detour: {e}"))?;
    PICK_MODE.store(orig_pick, Ordering::Release);

    if let Ok(orig_reset) = unsafe {
        crate::patch::detour(
            base + mode.reset_sizes.rva,
            mode.reset_sizes.entry,
            mode.reset_sizes.rip_relative,
            reset_sizes as *const () as usize,
        )
    } {
        RESET_SIZES.store(orig_reset, Ordering::Release);
        larp_gpu::dlss::reset_hooked(base + mode.reset_request);
    }

    if let Some(post_token) = hooks.post_frame_token {
        if let Ok(orig_begin) = unsafe {
            crate::patch::detour(
                base + post_token.rva,
                post_token.entry,
                post_token.rip_relative,
                render_frame_begin as *const () as usize,
            )
        } {
            RENDER_BEGIN.store(orig_begin, Ordering::Release);
            larp_gpu::dlss::render_thread_hooked();
        }
    }

    // Wire camera source + MetalFX Frame Interpolation (`dlssfg`).
    let mut fg_label = "FG off".to_owned();
    if let (Some(viewports), Some(tls_index)) = (hooks.viewports, crate::modules::title_tls_index()) {
        let _ = VIEWPORTS.set((viewports, base, tls_index));
        larp_gpu::dlssfg::set_camera_source(camera);
        for line in larp_gpu::dlssfg::prepare() {
            eprintln!("calvados: frame gen: {line}");
        }
        let active_fg = larp_gpu::dlssfg::ask(fg_want);
        if active_fg > 0 {
            fg_label = format!("frame generation {}x", active_fg + 1);
        }
    }

    match crate::settings::snapshot().upscaler {
        0 => Ok(Some(format!("Game TAA2 ({fg_label}; frame generation gets no inputs from TAA2)"))),
        2 => Ok(Some(format!(
            "AMD FSR 3.1 (readied on the title's thread; scale {:.0}%, RCAS {:.2}, {fg_label})",
            scale * 100.0,
            sharpen
        ))),
        _ => Ok(Some(format!(
            "MetalFX Temporal Scaler (scale {:.0}%, RCAS {:.2}, {fg_label})",
            scale * 100.0,
            sharpen
        ))),
    }
}
