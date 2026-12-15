//! GTA VI native graphics settings hook (`frame_settings_mgr_apply` and
//! `frame_settings_mgr_needs_update`), ported from `apps/larp/src/hooks.rs`
//! (`settings`) and `crates/larp-hle/src/settings.rs`.
//!
//! Injects Calvados' native GTA VI engine overrides (Motion Blur, Global Illumination,
//! Reflections, Shadows, RT Shadows, Volumetrics, Lighting, BVH Quality, Hair Quality,
//! Draw Distance / LOD Scale, Title Render Scale for TAA2, and Frame-Rate Cap) into
//! GTA VI's `0x6F8`-byte settings block at boot and live in-world via the Control Center.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use larp_game::hooks::SettingsManager;
use larp_game::settings::BLOCK_SIZE;

// Offsets into GTA VI's 0x6F8-byte settings block (`crates/larp-game/src/settings.rs`).
const OFF_DIR_SHADOW: usize = 0x4A0; // i32 0..=3 (Reset)
const OFF_GI: usize = 0x4A8; // i32 0..=3 (Reset)
const OFF_LIGHTING: usize = 0x4B4; // i32 0..=3 (Now)
const OFF_LOCAL_SHADOW: usize = 0x4B8; // i32 0..=3 (Reset)
const OFF_MIRROR: usize = 0x4BC; // i32 0..=3 (Reset)
const OFF_PARTICLES: usize = 0x4C0; // i32 0..=3 (Now)
const OFF_REFLECTION: usize = 0x4C4; // i32 0..=3 (Reset)
const OFF_SUBSURFACE: usize = 0x4C8; // i32 0..=3 (Reset)
const OFF_TAA: usize = 0x4CC; // i32 0..=2 (Reset)
const OFF_TESSELLATION: usize = 0x4D0; // i32 0..=3 (Now)
const OFF_VOLUMETRICS: usize = 0x4D8; // i32 0..=3 (Now)
const OFF_WATER: usize = 0x4DC; // i32 0..=3 (Now)
const OFF_BVH: usize = 0x4F8; // i32 0..=3 (Now)
const OFF_DECALS: usize = 0x500; // i32 0..=3 (Now)
const OFF_GRASS_LOD: usize = 0x518; // f32 (Now)
const OFF_HAIR_SIM: usize = 0x520; // i32 0..=3 (Now)
const OFF_LOD_SCALE: usize = 0x524; // f32 (Now)
const OFF_SMALL_CULL: usize = 0x55C; // f32 (Now)
const OFF_MOTION_BLUR: usize = 0x56C; // bool (Reset)
const OFF_MOTION_BLUR_LIMIT: usize = 0x570; // f32 (Now)
const OFF_MOTION_BLUR_SCALE: usize = 0x574; // f32 (Now)
const OFF_RT_DIR_SHADOW: usize = 0x588; // i32 0..=3 (Now)
const OFF_RT_LOCAL_SHADOW: usize = 0x58C; // i32 0..=3 (Now)
const OFF_RT_LOD_SHADOW: usize = 0x590; // bool (Now)
const OFF_RT_DYN_SHADOW: usize = 0x591; // bool (Now)
const OFF_SCALING_MODE: usize = 0x594; // i32 0..=10 (Reset; 0=1/1, 1=1/2, 2=2/3, 3=3/4)
const OFF_GRASS_SHADOWS: usize = 0x5A4; // i32 0..=3 (Now)
const OFF_SOFT_SHADOW: usize = 0x5AC; // i32 0..=3 (Reset)
const OFF_SSRO_SAMPLES: usize = 0x5B8; // i32 1/2/4/8 (Now)
const OFF_TREES: usize = 0x5C8; // i32 0..=3 (Now)
const OFF_TREE_TESS: usize = 0x5CC; // bool (Now)
const OFF_VOL_LIGHTING: usize = 0x5E0; // i32 0..=3 (Reset)
const OFF_WATER_SSR: usize = 0x5F8; // bool (Now)
const OFF_MIP_BIAS: usize = 0x620; // f32 -2.0..=1.0 (Now)
const OFF_FRAME_RATE: usize = 0x660; // u32 (Now)

/// Native GTA VI graphics overrides controlled by Calvados (`-1` = keep title default).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NativeGraphics {
    pub motion_blur: bool,
    pub gi_quality: i32,           // -1=default, 0=low, 1=med, 2=high, 3=ultra
    pub reflection_quality: i32,   // -1..=3
    pub shadow_quality: i32,       // -1..=3 (sun + local + soft shadows)
    pub rt_shadows: i32,           // -1..=3 (rt sun + rt local + dynamic/lod flags)
    pub volumetrics_quality: i32,  // -1..=3 (volumetrics + volumetric lighting)
    pub lighting_quality: i32,     // -1..=3
    pub bvh_quality: i32,          // -1..=3
    pub hair_quality: i32,         // -1..=3
    pub particles_quality: i32,    // -1..=3
    pub decals_quality: i32,       // -1..=3
    pub trees_quality: i32,        // -1..=3
    pub tree_tessellation: i32,    // -1=default, 0=off, 1=on
    pub tessellation_quality: i32, // -1..=3
    pub water_quality: i32,        // -1..=3
    pub subsurface_quality: i32,   // -1..=3
    pub mirror_quality: i32,       // -1..=3
    pub grass_shadows: i32,        // -1..=3
    pub ssro_samples: i32,         // 0=default, else 1/2/4/8
    pub taa_mode: i32,             // -1=default, 0=off, 1=TAA1, 2=TAA2
    pub mip_bias: f32,             // -2.0..=1.0 (0.0 = default)
    pub draw_scale: f32,           // 0.20..=1.50 (1.0 = title default)
    pub title_scaling_mode: i32,   // -1=default, 0=1/1, 1=1/2, 2=2/3, 3=3/4
    pub frame_rate_cap: u32,       // 0=default, else 20..=120
}

impl Default for NativeGraphics {
    fn default() -> Self {
        Self {
            motion_blur: false,
            gi_quality: -1,
            reflection_quality: -1,
            shadow_quality: -1,
            rt_shadows: -1,
            volumetrics_quality: -1,
            lighting_quality: -1,
            bvh_quality: -1,
            hair_quality: -1,
            particles_quality: -1,
            decals_quality: -1,
            trees_quality: -1,
            tree_tessellation: -1,
            tessellation_quality: -1,
            water_quality: -1,
            subsurface_quality: -1,
            mirror_quality: -1,
            grass_shadows: -1,
            ssro_samples: 0,
            taa_mode: -1,
            mip_bias: 0.0,
            draw_scale: 1.0,
            title_scaling_mode: -1,
            frame_rate_cap: 0,
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
struct TitleDefaults {
    captured: bool,
    motion_blur: bool,
    motion_blur_limit: f32,
    motion_blur_scale: f32,
    dir_shadow: i32,
    local_shadow: i32,
    soft_shadow: i32,
    gi: i32,
    lighting: i32,
    reflection: i32,
    volumetrics: i32,
    vol_lighting: i32,
    bvh: i32,
    hair_sim: i32,
    particles: i32,
    decals: i32,
    trees: i32,
    tree_tess: bool,
    tessellation: i32,
    water: i32,
    water_ssr: bool,
    subsurface: i32,
    mirror: i32,
    grass_shadows: i32,
    ssro_samples: i32,
    taa: i32,
    mip_bias: f32,
    lod_scale: f32,
    grass_lod: f32,
    small_cull: f32,
    rt_dir_shadow: i32,
    rt_local_shadow: i32,
    rt_lod_shadow: bool,
    rt_dyn_shadow: bool,
    scaling_mode: i32,
    frame_rate: u32,
}

struct State {
    cfg: NativeGraphics,
    defaults: TitleDefaults,
    manager: Option<&'static SettingsManager>,
    live_hooked: bool,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);
static DIRTY: AtomicBool = AtomicBool::new(false);
static SETTINGS_APPLY: AtomicUsize = AtomicUsize::new(0);
static SETTINGS_ASK: AtomicUsize = AtomicUsize::new(0);

fn with_state<R>(f: impl FnOnce(&mut State) -> R) -> R {
    let mut g = STATE.lock().unwrap_or_else(|e| e.into_inner());
    let s = g.get_or_insert_with(|| State {
        cfg: NativeGraphics::default(),
        defaults: TitleDefaults::default(),
        manager: None,
        live_hooked: false,
    });
    f(s)
}

/// Updates the desired native GTA VI graphics settings; takes effect at boot or live on the next frame.
pub fn set_config(cfg: NativeGraphics) {
    let changed = with_state(|s| {
        if s.cfg == cfg {
            false
        } else {
            s.cfg = cfg;
            true
        }
    });
    if changed {
        DIRTY.store(true, Ordering::Release);
    }
}

/// True when `frame_settings_mgr_needs_update` is hooked and live updates are supported.
#[allow(dead_code)]
pub fn is_live() -> bool {
    with_state(|s| s.live_hooked)
}

#[inline]
unsafe fn read_bool(block: *const u8, off: usize) -> bool {
    unsafe { block.add(off).read_unaligned() != 0 }
}
#[inline]
unsafe fn write_bool(block: *mut u8, off: usize, v: bool) {
    unsafe { block.add(off).write_unaligned(u8::from(v)) }
}
#[inline]
unsafe fn read_i32(block: *const u8, off: usize) -> i32 {
    unsafe { block.add(off).cast::<i32>().read_unaligned() }
}
#[inline]
unsafe fn write_i32(block: *mut u8, off: usize, v: i32) {
    unsafe { block.add(off).cast::<i32>().write_unaligned(v) }
}
#[inline]
unsafe fn read_u32(block: *const u8, off: usize) -> u32 {
    unsafe { block.add(off).cast::<u32>().read_unaligned() }
}
#[inline]
unsafe fn write_u32(block: *mut u8, off: usize, v: u32) {
    unsafe { block.add(off).cast::<u32>().write_unaligned(v) }
}
#[inline]
unsafe fn read_f32(block: *const u8, off: usize) -> f32 {
    unsafe { block.add(off).cast::<f32>().read_unaligned() }
}
#[inline]
unsafe fn write_f32(block: *mut u8, off: usize, v: f32) {
    unsafe { block.add(off).cast::<f32>().write_unaligned(v) }
}

/// Captures GTA VI's stock defaults from `block` once on first apply.
unsafe fn capture_defaults(block: *const u8, d: &mut TitleDefaults) {
    if d.captured {
        return;
    }
    unsafe {
        d.motion_blur = read_bool(block, OFF_MOTION_BLUR);
        d.motion_blur_limit = read_f32(block, OFF_MOTION_BLUR_LIMIT);
        d.motion_blur_scale = read_f32(block, OFF_MOTION_BLUR_SCALE);
        d.dir_shadow = read_i32(block, OFF_DIR_SHADOW);
        d.local_shadow = read_i32(block, OFF_LOCAL_SHADOW);
        d.soft_shadow = read_i32(block, OFF_SOFT_SHADOW);
        d.gi = read_i32(block, OFF_GI);
        d.lighting = read_i32(block, OFF_LIGHTING);
        d.reflection = read_i32(block, OFF_REFLECTION);
        d.volumetrics = read_i32(block, OFF_VOLUMETRICS);
        d.vol_lighting = read_i32(block, OFF_VOL_LIGHTING);
        d.bvh = read_i32(block, OFF_BVH);
        d.hair_sim = read_i32(block, OFF_HAIR_SIM);
        d.particles = read_i32(block, OFF_PARTICLES);
        d.decals = read_i32(block, OFF_DECALS);
        d.trees = read_i32(block, OFF_TREES);
        d.tree_tess = read_bool(block, OFF_TREE_TESS);
        d.tessellation = read_i32(block, OFF_TESSELLATION);
        d.water = read_i32(block, OFF_WATER);
        d.water_ssr = read_bool(block, OFF_WATER_SSR);
        d.subsurface = read_i32(block, OFF_SUBSURFACE);
        d.mirror = read_i32(block, OFF_MIRROR);
        d.grass_shadows = read_i32(block, OFF_GRASS_SHADOWS);
        d.ssro_samples = read_i32(block, OFF_SSRO_SAMPLES);
        d.taa = read_i32(block, OFF_TAA);
        d.mip_bias = read_f32(block, OFF_MIP_BIAS);
        d.lod_scale = read_f32(block, OFF_LOD_SCALE);
        d.grass_lod = read_f32(block, OFF_GRASS_LOD);
        d.small_cull = read_f32(block, OFF_SMALL_CULL);
        d.rt_dir_shadow = read_i32(block, OFF_RT_DIR_SHADOW);
        d.rt_local_shadow = read_i32(block, OFF_RT_LOCAL_SHADOW);
        d.rt_lod_shadow = read_bool(block, OFF_RT_LOD_SHADOW);
        d.rt_dyn_shadow = read_bool(block, OFF_RT_DYN_SHADOW);
        d.scaling_mode = read_i32(block, OFF_SCALING_MODE);
        d.frame_rate = read_u32(block, OFF_FRAME_RATE);
    }
    d.captured = true;
}

/// Writes `cfg` into `block` (restoring `defaults` wherever an override is `-1` / `0` / `1.0`).
unsafe fn write_overrides(block: *mut u8, cfg: &NativeGraphics, d: &TitleDefaults) -> Vec<String> {
    let mut notes = Vec::new();
    unsafe {
        // Motion blur: turning off zeroes both the bool and the per-frame scale/limit so
        // low-FPS character velocity smear disappears immediately even before a frame reset.
        write_bool(block, OFF_MOTION_BLUR, cfg.motion_blur);
        if cfg.motion_blur {
            write_f32(block, OFF_MOTION_BLUR_LIMIT, d.motion_blur_limit);
            write_f32(block, OFF_MOTION_BLUR_SCALE, d.motion_blur_scale);
        } else {
            write_f32(block, OFF_MOTION_BLUR_LIMIT, 0.0);
            write_f32(block, OFF_MOTION_BLUR_SCALE, 0.0);
            notes.push("motion_blur=off".into());
        }

        let put_q = |off: usize, val: i32, def: i32, name: &str, notes: &mut Vec<String>| {
            if val >= 0 {
                write_i32(block, off, val.clamp(0, 3));
                notes.push(format!("{name}={}", val.clamp(0, 3)));
            } else if d.captured {
                write_i32(block, off, def);
            }
        };

        put_q(OFF_GI, cfg.gi_quality, d.gi, "gi", &mut notes);
        put_q(OFF_REFLECTION, cfg.reflection_quality, d.reflection, "refl", &mut notes);
        put_q(OFF_LIGHTING, cfg.lighting_quality, d.lighting, "lighting", &mut notes);
        put_q(OFF_BVH, cfg.bvh_quality, d.bvh, "bvh", &mut notes);
        put_q(OFF_HAIR_SIM, cfg.hair_quality, d.hair_sim, "hair", &mut notes);
        put_q(OFF_PARTICLES, cfg.particles_quality, d.particles, "particles", &mut notes);
        put_q(OFF_DECALS, cfg.decals_quality, d.decals, "decals", &mut notes);
        put_q(OFF_TREES, cfg.trees_quality, d.trees, "trees", &mut notes);
        put_q(OFF_TESSELLATION, cfg.tessellation_quality, d.tessellation, "tess", &mut notes);
        put_q(OFF_SUBSURFACE, cfg.subsurface_quality, d.subsurface, "sss", &mut notes);
        put_q(OFF_MIRROR, cfg.mirror_quality, d.mirror, "mirror", &mut notes);
        put_q(OFF_GRASS_SHADOWS, cfg.grass_shadows, d.grass_shadows, "grass_sh", &mut notes);

        if cfg.tree_tessellation >= 0 {
            let on = cfg.tree_tessellation != 0;
            write_bool(block, OFF_TREE_TESS, on);
            notes.push(format!("tree_tess={}", if on { "on" } else { "off" }));
        } else if d.captured {
            write_bool(block, OFF_TREE_TESS, d.tree_tess);
        }

        if cfg.water_quality >= 0 {
            let q = cfg.water_quality.clamp(0, 3);
            write_i32(block, OFF_WATER, q);
            write_bool(block, OFF_WATER_SSR, q >= 1);
            notes.push(format!("water={q}"));
        } else if d.captured {
            write_i32(block, OFF_WATER, d.water);
            write_bool(block, OFF_WATER_SSR, d.water_ssr);
        }

        if cfg.ssro_samples > 0 {
            let s = match cfg.ssro_samples {
                1 => 1,
                2 => 2,
                3..=4 => 4,
                _ => 8,
            };
            write_i32(block, OFF_SSRO_SAMPLES, s);
            notes.push(format!("ssro={s}"));
        } else if d.captured {
            write_i32(block, OFF_SSRO_SAMPLES, d.ssro_samples);
        }

        if cfg.taa_mode >= 0 {
            let m = cfg.taa_mode.clamp(0, 2);
            write_i32(block, OFF_TAA, m);
            notes.push(format!("taa={m}"));
        } else if d.captured {
            write_i32(block, OFF_TAA, d.taa);
        }

        if cfg.mip_bias.abs() > 1e-3 {
            let b = cfg.mip_bias.clamp(-2.0, 1.0);
            write_f32(block, OFF_MIP_BIAS, b);
            notes.push(format!("mip_bias={b:+.2}"));
        } else if d.captured {
            write_f32(block, OFF_MIP_BIAS, d.mip_bias);
        }

        if cfg.shadow_quality >= 0 {
            let q = cfg.shadow_quality.clamp(0, 3);
            write_i32(block, OFF_DIR_SHADOW, q);
            write_i32(block, OFF_LOCAL_SHADOW, q);
            write_i32(block, OFF_SOFT_SHADOW, q);
            notes.push(format!("shadows={q}"));
        } else if d.captured {
            write_i32(block, OFF_DIR_SHADOW, d.dir_shadow);
            write_i32(block, OFF_LOCAL_SHADOW, d.local_shadow);
            write_i32(block, OFF_SOFT_SHADOW, d.soft_shadow);
        }

        if cfg.rt_shadows >= 0 {
            let q = cfg.rt_shadows.clamp(0, 3);
            write_i32(block, OFF_RT_DIR_SHADOW, q);
            write_i32(block, OFF_RT_LOCAL_SHADOW, q);
            write_bool(block, OFF_RT_LOD_SHADOW, q >= 2);
            write_bool(block, OFF_RT_DYN_SHADOW, q >= 1);
            notes.push(format!("rt_shadows={q}"));
        } else if d.captured {
            write_i32(block, OFF_RT_DIR_SHADOW, d.rt_dir_shadow);
            write_i32(block, OFF_RT_LOCAL_SHADOW, d.rt_local_shadow);
            write_bool(block, OFF_RT_LOD_SHADOW, d.rt_lod_shadow);
            write_bool(block, OFF_RT_DYN_SHADOW, d.rt_dyn_shadow);
        }

        if cfg.volumetrics_quality >= 0 {
            let q = cfg.volumetrics_quality.clamp(0, 3);
            write_i32(block, OFF_VOLUMETRICS, q);
            write_i32(block, OFF_VOL_LIGHTING, q);
            notes.push(format!("vol={q}"));
        } else if d.captured {
            write_i32(block, OFF_VOLUMETRICS, d.volumetrics);
            write_i32(block, OFF_VOL_LIGHTING, d.vol_lighting);
        }

        // Draw distance / LOD scale (matches `larp-hle::settings::apply_draw_scale`).
        let s = cfg.draw_scale.clamp(0.20, 1.50);
        if (s - 1.0).abs() > 1e-3 && d.captured {
            if d.lod_scale > 0.0 {
                write_f32(block, OFF_LOD_SCALE, (d.lod_scale * s).clamp(0.15, 4.0));
            }
            if d.grass_lod > 0.0 {
                write_f32(block, OFF_GRASS_LOD, (d.grass_lod * s).clamp(0.10, 4.0));
            }
            if s < 1.0 {
                let cull = if d.small_cull > 0.0 {
                    (d.small_cull / s).min(4.0)
                } else {
                    ((1.0 - s) * 2.5).clamp(0.0, 4.0)
                };
                write_f32(block, OFF_SMALL_CULL, cull);
            } else {
                write_f32(block, OFF_SMALL_CULL, d.small_cull);
            }
            notes.push(format!("draw_scale={:.0}%", s * 100.0));
        } else if d.captured {
            write_f32(block, OFF_LOD_SCALE, d.lod_scale);
            write_f32(block, OFF_GRASS_LOD, d.grass_lod);
            write_f32(block, OFF_SMALL_CULL, d.small_cull);
        }

        if cfg.title_scaling_mode >= 0 {
            let m = cfg.title_scaling_mode.clamp(0, 10);
            write_i32(block, OFF_SCALING_MODE, m);
            notes.push(format!("title_scale_mode={m}"));
        } else if d.captured {
            write_i32(block, OFF_SCALING_MODE, d.scaling_mode);
        }

        if cfg.frame_rate_cap > 0 {
            let fps = cfg.frame_rate_cap.clamp(20, 120);
            write_u32(block, OFF_FRAME_RATE, fps);
            notes.push(format!("fps_cap={fps}"));
        } else if d.captured {
            write_u32(block, OFF_FRAME_RATE, d.frame_rate);
        }
    }
    notes
}

extern "win64" fn settings_applied(manager: usize, settings: usize, flag: u32) -> u64 {
    if settings != 0 {
        let block = settings as *mut u8;
        let (first, defaults, notes) = with_state(|s| {
            let first = !s.defaults.captured;
            // SAFETY: `frame_settings_mgr_apply` receives a writable 0x6F8-byte settings block.
            unsafe { capture_defaults(block, &mut s.defaults) };
            let notes = unsafe { write_overrides(block, &s.cfg, &s.defaults) };
            (first, s.defaults, notes)
        });
        if first {
            eprintln!(
                "calvados: game settings: title defaults (motion_blur={} gi={} refl={} shadow={}/{} rt_shadow={}/{} vol={} bvh={} lod={:.2} scale_mode={} fps={}); applied: {}",
                defaults.motion_blur,
                defaults.gi,
                defaults.reflection,
                defaults.dir_shadow,
                defaults.local_shadow,
                defaults.rt_dir_shadow,
                defaults.rt_local_shadow,
                defaults.volumetrics,
                defaults.bvh,
                defaults.lod_scale,
                defaults.scaling_mode,
                defaults.frame_rate,
                if notes.is_empty() { "defaults".to_owned() } else { notes.join(", ") }
            );
        }
    }
    // SAFETY: trampoline written before this detour can run.
    let original: extern "win64" fn(usize, usize, u32) -> u64 =
        unsafe { std::mem::transmute(SETTINGS_APPLY.load(Ordering::Acquire)) };
    original(manager, settings, flag)
}

extern "win64" fn settings_asked(manager: usize) -> u64 {
    if DIRTY.load(Ordering::Acquire) && manager != 0 {
        let work = with_state(|s| {
            let m = s.manager?;
            // SAFETY: manager's pending/restart flags per verified `larp-game` table.
            let busy = unsafe {
                ((manager + m.pending_flag_at) as *const u8).read() != 0
                    || ((manager + m.restart_flag_at) as *const u8).read() != 0
            };
            if busy || !s.defaults.captured {
                return None;
            }
            DIRTY.store(false, Ordering::Release);
            Some((m, s.cfg, s.defaults))
        });
        if let Some((m, cfg, defaults)) = work {
            let mut copy = vec![0u128; BLOCK_SIZE.div_ceil(16)];
            let block = copy.as_mut_ptr().cast::<u8>();
            // SAFETY: manager's current block is BLOCK_SIZE bytes, read on the update thread.
            let notes = unsafe {
                std::ptr::copy_nonoverlapping((manager + m.current_at) as *const u8, block, BLOCK_SIZE);
                write_overrides(block, &cfg, &defaults)
            };
            if cfg.frame_rate_cap > 0 {
                larp_gpu::frame::apply_live_fps(Some(cfg.frame_rate_cap));
            } else {
                larp_gpu::frame::apply_live_fps(None);
            }
            // SAFETY: manager's vtable `set_slot` copies `block` into pending / restart-pending.
            let changed = unsafe {
                let vtable = *(manager as *const usize);
                let set: extern "win64" fn(usize, usize) -> u8 =
                    std::mem::transmute(*((vtable + m.set_slot) as *const usize));
                set(manager, block as usize)
            };
            eprintln!(
                "calvados: game settings: live apply ({}): {}",
                if changed & 1 != 0 { "committed" } else { "unchanged" },
                if notes.is_empty() { "title defaults".to_owned() } else { notes.join(", ") }
            );
            drop(copy);
        }
    }
    // SAFETY: trampoline written before this detour can run.
    let original: extern "win64" fn(usize) -> u64 =
        unsafe { std::mem::transmute(SETTINGS_ASK.load(Ordering::Acquire)) };
    original(manager)
}

/// Installs GTA VI's `frame_settings_mgr_apply` and `frame_settings_mgr_needs_update` hooks.
pub fn install(hash: &str, base: usize) -> Result<Option<String>, String> {
    let Some(m) = larp_game::hooks::hooks(hash).and_then(|h| h.settings.as_ref()) else {
        return Ok(None);
    };
    // SAFETY: verified table for this exact executable hash, before any title thread runs.
    let orig_apply = unsafe {
        crate::patch::detour(
            base + m.apply.rva,
            m.apply.entry,
            m.apply.rip_relative,
            settings_applied as *const () as usize,
        )
    }
    .map_err(|e| format!("frame_settings_mgr_apply: {e}"))?;
    SETTINGS_APPLY.store(orig_apply, Ordering::Release);

    let live = match unsafe {
        crate::patch::detour(
            base + m.needs_update.rva,
            m.needs_update.entry,
            m.needs_update.rip_relative,
            settings_asked as *const () as usize,
        )
    } {
        Ok(orig_ask) => {
            SETTINGS_ASK.store(orig_ask, Ordering::Release);
            true
        }
        Err(e) => {
            eprintln!("calvados: game settings: needs_update not hooked ({e}); startup apply only");
            false
        }
    };

    with_state(|s| {
        s.manager = Some(m);
        s.live_hooked = live;
    });

    Ok(Some(if live {
        "native game settings (boot + live)".to_owned()
    } else {
        "native game settings (boot only)".to_owned()
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overrides_write_and_restore_block_offsets() {
        let mut block = vec![0u8; BLOCK_SIZE];
        let ptr = block.as_mut_ptr();
        unsafe {
            write_bool(ptr, OFF_MOTION_BLUR, true);
            write_f32(ptr, OFF_MOTION_BLUR_LIMIT, 16.0);
            write_f32(ptr, OFF_MOTION_BLUR_SCALE, 1.0);
            write_i32(ptr, OFF_GI, 2);
            write_i32(ptr, OFF_REFLECTION, 2);
            write_i32(ptr, OFF_DIR_SHADOW, 2);
            write_i32(ptr, OFF_LOCAL_SHADOW, 2);
            write_i32(ptr, OFF_SOFT_SHADOW, 2);
            write_i32(ptr, OFF_RT_DIR_SHADOW, 2);
            write_i32(ptr, OFF_RT_LOCAL_SHADOW, 2);
            write_bool(ptr, OFF_RT_LOD_SHADOW, true);
            write_bool(ptr, OFF_RT_DYN_SHADOW, true);
            write_f32(ptr, OFF_LOD_SCALE, 1.0);
            write_f32(ptr, OFF_GRASS_LOD, 1.0);
            write_f32(ptr, OFF_SMALL_CULL, 0.5);
            write_i32(ptr, OFF_SCALING_MODE, 2);
            write_u32(ptr, OFF_FRAME_RATE, 30);
        }
        let mut d = TitleDefaults::default();
        unsafe { capture_defaults(ptr, &mut d) };
        assert!(d.captured);
        assert!(d.motion_blur);
        assert_eq!(d.gi, 2);

        let perf = NativeGraphics {
            motion_blur: false,
            gi_quality: 0,
            reflection_quality: 0,
            shadow_quality: 0,
            rt_shadows: 0,
            volumetrics_quality: 0,
            lighting_quality: 0,
            bvh_quality: 0,
            hair_quality: 0,
            particles_quality: 0,
            decals_quality: 0,
            trees_quality: 0,
            tree_tessellation: 0,
            tessellation_quality: 0,
            water_quality: 0,
            subsurface_quality: 0,
            mirror_quality: 0,
            grass_shadows: 0,
            ssro_samples: 1,
            taa_mode: 1,
            mip_bias: -0.5,
            draw_scale: 0.50,
            title_scaling_mode: 1,
            frame_rate_cap: 60,
        };
        let notes = unsafe { write_overrides(ptr, &perf, &d) };
        assert!(notes.iter().any(|n| n == "motion_blur=off"));
        assert!(notes.iter().any(|n| n == "gi=0"));
        unsafe {
            assert!(!read_bool(ptr, OFF_MOTION_BLUR));
            assert_eq!(read_f32(ptr, OFF_MOTION_BLUR_SCALE), 0.0);
            assert_eq!(read_i32(ptr, OFF_GI), 0);
            assert_eq!(read_i32(ptr, OFF_RT_DIR_SHADOW), 0);
            assert!(!read_bool(ptr, OFF_RT_DYN_SHADOW));
            assert!((read_f32(ptr, OFF_LOD_SCALE) - 0.5).abs() < 1e-5);
            assert!((read_f32(ptr, OFF_SMALL_CULL) - 1.0).abs() < 1e-5);
            assert_eq!(read_i32(ptr, OFF_SCALING_MODE), 1);
            assert_eq!(read_u32(ptr, OFF_FRAME_RATE), 60);
        }

        // Restoring title defaults (-1 / 1.0 / 0) brings back captured stock values.
        let restore = NativeGraphics { motion_blur: true, ..NativeGraphics::default() };
        unsafe { write_overrides(ptr, &restore, &d) };
        unsafe {
            assert!(read_bool(ptr, OFF_MOTION_BLUR));
            assert_eq!(read_f32(ptr, OFF_MOTION_BLUR_LIMIT), 16.0);
            assert_eq!(read_i32(ptr, OFF_GI), 2);
            assert_eq!(read_i32(ptr, OFF_SCALING_MODE), 2);
            assert_eq!(read_u32(ptr, OFF_FRAME_RATE), 30);
        }
    }
}
