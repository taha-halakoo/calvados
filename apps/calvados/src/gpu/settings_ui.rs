//! C-ABI bridge between the native macOS Control Center overlay (`settings_ui.m`) and
//! Calvados' live settings (`crate::settings`), Mods Manager (`crate::mods`), MnK bindings
//! (`crate::host::mnk`), audio (`crate::host::wasapi`), controller rumble (`crate::host::gameinput`),
//! and `larp-gpu` telemetry.

use std::ffi::{CStr, CString, c_char};
use std::path::Path;
use std::process::Command;

use crate::settings::{self, Settings};

/// Flat C struct mirrored verbatim in `settings_ui.m`.
#[repr(C)]
pub struct CSettings {
    pub resolution: [c_char; 32],
    pub display_index: u32,
    pub scaling_mode: u32,
    pub ultrawide: i32,
    pub loading_art_fill: i32,
    pub fullscreen: i32,
    pub vsync: i32,
    pub max_drawables: u32,
    pub hdr: i32,
    pub fov_scale: f64,
    pub hud_scale: f64,
    pub hud_mode: u32,

    pub upscaler: u32,
    pub render_scale: f64,
    pub sharpen_strength: f64,
    pub sharpen_mode: u32,
    pub frame_gen: u32,

    pub game_motion_blur: i32,
    pub game_gi_quality: i32,
    pub game_reflection_quality: i32,
    pub game_shadow_quality: i32,
    pub game_rt_shadows: i32,
    pub game_volumetrics_quality: i32,
    pub game_lighting_quality: i32,
    pub game_bvh_quality: i32,
    pub game_hair_quality: i32,
    pub game_particles_quality: i32,
    pub game_decals_quality: i32,
    pub game_trees_quality: i32,
    pub game_tree_tessellation: i32,
    pub game_tessellation_quality: i32,
    pub game_water_quality: i32,
    pub game_subsurface_quality: i32,
    pub game_mirror_quality: i32,
    pub game_grass_shadows: i32,
    pub game_ssro_samples: i32,
    pub game_taa_mode: i32,
    pub game_mip_bias: f32,
    pub game_draw_scale: f32,
    pub game_crowd_density: f32,
    pub game_traffic_density: f32,
    pub game_title_scaling_mode: i32,
    pub game_frame_rate_cap: u32,

    pub rt_live_trace: i32,
    pub rt_update_rate: u32,
    pub rt_bvh_startup: i32,
    pub mesh_batch: i32,
    pub submit_ahead: i32,
    pub async_compute: i32,
    pub texture_mip_drop: u32,
    pub vram_budget_gb: u32,
    pub postfx_dof: i32,
    pub postfx_vignette: i32,
    pub postfx_dark_edges: i32,
    pub postfx_heat_haze: i32,

    pub overlay_visible: i32,
    pub overlay_mode: u32,
    pub overlay_corner: u32,

    pub master_volume: f32,
    pub muted: i32,

    pub mnk_enabled: i32,
    pub native_aim: i32,
    pub aim_sensitivity: f32,
    pub invert_y: i32,
    pub prompt_mode: u32,
    pub vibration_enabled: i32,
    pub vibration_intensity: f32,

    pub console_model: u32,
    pub watchdog_fed: i32,
    pub convert_check: i32,
    pub guard_mode: [c_char; 16],
    pub hitch_threshold_ms: u32,
    pub list_translation: u32,
    pub auto_tune_fps: u32,
}

/// Live runtime telemetry displayed in the Control Center.
#[repr(C)]
pub struct CLiveStats {
    pub audio_rate: u32,
    pub audio_callbacks: u64,
    pub audio_underruns: u64,
    pub mesh_pipelines: u64,
    pub mesh_dispatches: u64,
    pub mesh_batches: u64,
    pub rt_bvh_active: i32,
    pub cursor_unlocked: i32,
    pub mods_enabled: u32,
    pub mods_total: u32,
    pub monitor_w: u32,
    pub monitor_h: u32,
    pub monitor_hz: u32,
    pub cam_aspect: f32,
    pub cam_fov: f32,
    pub active_console: u32, // 0=Xbox Series X, 1=Xbox Series S
}

#[repr(C)]
pub struct CModEntry {
    pub id: [c_char; 96],
    pub name: [c_char; 96],
    pub kind: [c_char; 24],
    pub enabled: i32,
    pub file_count: u32,
}

fn write_cstr<const N: usize>(dst: &mut [c_char; N], s: &str) {
    dst.fill(0);
    let bytes = s.as_bytes();
    let len = bytes.len().min(N - 1);
    for (i, &b) in bytes[..len].iter().enumerate() {
        dst[i] = b as c_char;
    }
}

fn read_cstr(ptr: *const c_char) -> String {
    if ptr.is_null() {
        return String::new();
    }
    // SAFETY: caller passes a NUL-terminated UTF-8 C string.
    unsafe { CStr::from_ptr(ptr) }.to_string_lossy().into_owned()
}

fn to_c(s: &Settings) -> CSettings {
    let mut out = CSettings {
        resolution: [0; 32],
        display_index: s.display_index,
        scaling_mode: s.scaling_mode,
        ultrawide: i32::from(s.ultrawide),
        loading_art_fill: i32::from(s.loading_art_fill),
        fullscreen: i32::from(s.fullscreen),
        vsync: i32::from(s.vsync),
        max_drawables: s.max_drawables,
        hdr: i32::from(s.hdr),
        fov_scale: s.fov_scale,
        hud_scale: s.hud_scale,
        hud_mode: u32::from(s.hud_mode),

        upscaler: s.upscaler,
        render_scale: s.render_scale,
        sharpen_strength: s.sharpen_strength,
        sharpen_mode: s.sharpen_mode,
        frame_gen: s.frame_gen,

        game_motion_blur: i32::from(s.game_motion_blur),
        game_gi_quality: s.game_gi_quality,
        game_reflection_quality: s.game_reflection_quality,
        game_shadow_quality: s.game_shadow_quality,
        game_rt_shadows: s.game_rt_shadows,
        game_volumetrics_quality: s.game_volumetrics_quality,
        game_lighting_quality: s.game_lighting_quality,
        game_bvh_quality: s.game_bvh_quality,
        game_hair_quality: s.game_hair_quality,
        game_particles_quality: s.game_particles_quality,
        game_decals_quality: s.game_decals_quality,
        game_trees_quality: s.game_trees_quality,
        game_tree_tessellation: s.game_tree_tessellation,
        game_tessellation_quality: s.game_tessellation_quality,
        game_water_quality: s.game_water_quality,
        game_subsurface_quality: s.game_subsurface_quality,
        game_mirror_quality: s.game_mirror_quality,
        game_grass_shadows: s.game_grass_shadows,
        game_ssro_samples: s.game_ssro_samples,
        game_taa_mode: s.game_taa_mode,
        game_mip_bias: s.game_mip_bias,
        game_draw_scale: s.game_draw_scale,
        game_crowd_density: s.game_crowd_density,
        game_traffic_density: s.game_traffic_density,
        game_title_scaling_mode: s.game_title_scaling_mode,
        game_frame_rate_cap: s.game_frame_rate_cap,

        rt_live_trace: i32::from(s.rt_live_trace),
        rt_update_rate: s.rt_update_rate,
        rt_bvh_startup: i32::from(s.rt_bvh_startup),
        mesh_batch: i32::from(s.mesh_batch),
        submit_ahead: i32::from(s.submit_ahead),
        async_compute: i32::from(s.async_compute),
        texture_mip_drop: s.texture_mip_drop,
        vram_budget_gb: s.vram_budget_gb,
        postfx_dof: i32::from(s.postfx_dof),
        postfx_vignette: i32::from(s.postfx_vignette),
        postfx_dark_edges: i32::from(s.postfx_dark_edges),
        postfx_heat_haze: i32::from(s.postfx_heat_haze),

        overlay_visible: i32::from(s.overlay_visible),
        overlay_mode: s.overlay_mode,
        overlay_corner: s.overlay_corner,

        master_volume: s.master_volume,
        muted: i32::from(s.muted),

        mnk_enabled: i32::from(s.mnk_enabled),
        native_aim: i32::from(s.native_aim),
        aim_sensitivity: s.aim_sensitivity,
        invert_y: i32::from(s.invert_y),
        prompt_mode: s.prompt_mode,
        vibration_enabled: i32::from(s.vibration_enabled),
        vibration_intensity: s.vibration_intensity,

        console_model: s.console_model,
        watchdog_fed: i32::from(s.watchdog_fed),
        convert_check: i32::from(s.convert_check),
        guard_mode: [0; 16],
        hitch_threshold_ms: s.hitch_threshold_ms,
        list_translation: s.list_translation,
        auto_tune_fps: s.auto_tune_fps,
    };
    write_cstr(&mut out.resolution, &s.resolution);
    write_cstr(&mut out.guard_mode, &s.guard_mode);
    out
}

#[unsafe(no_mangle)]
pub extern "C" fn calvados_settings_get(out: *mut CSettings) {
    if out.is_null() {
        return;
    }
    let mut s = settings::snapshot();
    // Reflect any changes made via external hotkeys (F12, [, ], F6, fullscreen button).
    s.aim_sensitivity = crate::host::mnk::aim_sensitivity();
    s.vsync = crate::gpu::get_vsync();
    s.max_drawables = crate::gpu::get_max_drawables();
    s.fullscreen = crate::gpu::is_fullscreen();
    s.scaling_mode = crate::gpu::get_scaling_mode();
    s.hitch_threshold_ms = larp_gpu::hitch_threshold_ms();
    let (ov_vis, ov_mode, ov_corner) = crate::gpu::get_overlay_state();
    s.overlay_visible = ov_vis;
    s.overlay_mode = ov_mode;
    s.overlay_corner = ov_corner;
    // SAFETY: caller provides a valid writable `CSettings`.
    unsafe { out.write(to_c(&s)) };
}

#[unsafe(no_mangle)]
pub extern "C" fn calvados_settings_apply(in_s: *const CSettings) {
    if in_s.is_null() {
        return;
    }
    // SAFETY: caller provides a valid readable `CSettings`.
    let c = unsafe { &*in_s };
    let res = read_cstr(c.resolution.as_ptr());
    let guard = read_cstr(c.guard_mode.as_ptr());
    settings::update_and_apply(|s| {
        if !res.is_empty() {
            s.resolution = res;
        }
        s.display_index = c.display_index.min(16);
        s.scaling_mode = c.scaling_mode.min(2);
        s.ultrawide = c.ultrawide != 0;
        s.loading_art_fill = c.loading_art_fill != 0;
        s.fullscreen = c.fullscreen != 0;
        s.vsync = c.vsync != 0;
        s.max_drawables = c.max_drawables.clamp(2, 3);
        s.hdr = c.hdr != 0;
        s.fov_scale = c.fov_scale.clamp(0.5, 2.0);
        s.hud_scale = c.hud_scale.clamp(0.8, 2.0);
        s.hud_mode = if c.hud_mode == 1 { 1 } else { 0 };

        s.upscaler = if c.upscaler == 0 { 0 } else { 1 };
        s.render_scale = c.render_scale.clamp(0.50, 1.0);
        s.sharpen_strength = c.sharpen_strength.clamp(0.0, 1.0);
        s.sharpen_mode = c.sharpen_mode.min(1);
        s.frame_gen = c.frame_gen.min(1);

        s.game_motion_blur = c.game_motion_blur != 0;
        s.game_gi_quality = c.game_gi_quality.clamp(-1, 3);
        s.game_reflection_quality = c.game_reflection_quality.clamp(-1, 3);
        s.game_shadow_quality = c.game_shadow_quality.clamp(-1, 3);
        s.game_rt_shadows = c.game_rt_shadows.clamp(-1, 3);
        s.game_volumetrics_quality = c.game_volumetrics_quality.clamp(-1, 3);
        s.game_lighting_quality = c.game_lighting_quality.clamp(-1, 3);
        s.game_bvh_quality = c.game_bvh_quality.clamp(-1, 3);
        s.game_hair_quality = c.game_hair_quality.clamp(-1, 3);
        s.game_particles_quality = c.game_particles_quality.clamp(-1, 3);
        s.game_decals_quality = c.game_decals_quality.clamp(-1, 3);
        s.game_trees_quality = c.game_trees_quality.clamp(-1, 3);
        s.game_tree_tessellation = c.game_tree_tessellation.clamp(-1, 1);
        s.game_tessellation_quality = c.game_tessellation_quality.clamp(-1, 3);
        s.game_water_quality = c.game_water_quality.clamp(-1, 3);
        s.game_subsurface_quality = c.game_subsurface_quality.clamp(-1, 3);
        s.game_mirror_quality = c.game_mirror_quality.clamp(-1, 3);
        s.game_grass_shadows = c.game_grass_shadows.clamp(-1, 3);
        s.game_ssro_samples = c.game_ssro_samples.clamp(0, 8);
        s.game_taa_mode = c.game_taa_mode.clamp(-1, 2);
        s.game_mip_bias = c.game_mip_bias.clamp(-2.0, 1.0);
        s.game_draw_scale = c.game_draw_scale.clamp(0.20, 1.50);
        s.game_crowd_density = c.game_crowd_density.clamp(0.0, 1.50);
        s.game_traffic_density = c.game_traffic_density.clamp(0.0, 1.50);
        s.game_title_scaling_mode = c.game_title_scaling_mode.clamp(-1, 10);
        s.game_frame_rate_cap = c.game_frame_rate_cap.min(120);

        s.rt_live_trace = c.rt_live_trace != 0;
        s.rt_update_rate = c.rt_update_rate.clamp(1, 4);
        s.rt_bvh_startup = c.rt_bvh_startup != 0;
        s.mesh_batch = c.mesh_batch != 0;
        s.submit_ahead = c.submit_ahead != 0;
        s.async_compute = c.async_compute != 0;
        s.texture_mip_drop = c.texture_mip_drop.min(4);
        s.vram_budget_gb = c.vram_budget_gb.min(32);
        s.postfx_dof = c.postfx_dof != 0;
        s.postfx_vignette = c.postfx_vignette != 0;
        s.postfx_dark_edges = c.postfx_dark_edges != 0;
        s.postfx_heat_haze = c.postfx_heat_haze != 0;

        s.overlay_visible = c.overlay_visible != 0;
        s.overlay_mode = c.overlay_mode.min(2);
        s.overlay_corner = c.overlay_corner.min(3);

        s.master_volume = c.master_volume.clamp(0.0, 1.5);
        s.muted = c.muted != 0;

        s.mnk_enabled = c.mnk_enabled != 0;
        s.native_aim = c.native_aim != 0;
        s.aim_sensitivity = c.aim_sensitivity.clamp(0.0001, 0.01);
        s.invert_y = c.invert_y != 0;
        s.prompt_mode = c.prompt_mode.min(3);
        s.vibration_enabled = c.vibration_enabled != 0;
        s.vibration_intensity = c.vibration_intensity.clamp(0.0, 1.0);

        s.console_model = c.console_model.min(1);
        s.watchdog_fed = c.watchdog_fed != 0;
        s.convert_check = c.convert_check != 0;
        if matches!(guard.as_str(), "arena" | "off" | "all") {
            s.guard_mode = guard;
        }
        s.hitch_threshold_ms = c.hitch_threshold_ms.min(5000);
        s.list_translation = c.list_translation.min(2);
        s.auto_tune_fps = c.auto_tune_fps.min(120);
    });
}

#[unsafe(no_mangle)]
pub extern "C" fn calvados_settings_reset_defaults() {
    settings::reset_defaults();
}

/// One-click performance presets: `0` = Mac Open-World FPS, `1` = Balanced Ultrawide, `2` = High Quality (Stock).
/// All three presets default to GTA VI's built-in TAA2 (`upscaler = 0`, `frame_gen = 0`) and keep
/// untested engine quality knobs (`gi`, `shadows`, `volumetrics`, `lighting`, `trees`, `tessellation`,
/// `subsurface`, `taa_mode`, `title_scaling_mode`) at `-1` (Title Default) so lighting/shadows stay clean.
#[unsafe(no_mangle)]
pub extern "C" fn calvados_settings_apply_preset(preset: i32) {
    settings::update_and_apply(|s| match preset {
        0 => {
            // Mac Open-World FPS (Crisp & Smooth): Triple-buffered + LARP_SUBMIT_AHEAD=1 for
            // full CPU+GPU overlap, Game TAA2 stock scale (no 572p blurry/square lights),
            // Every-Frame RT BVH/TLAS updates (rt_update_rate=1 -> zero flashing black face dots),
            // Full-Res textures (texture_mip_drop=0; auto 12.16 GiB VRAM cap prevents swap),
            // stock reflections/mirrors/GI/shadows/volumetrics, Motion Blur OFF, 55% Draw Scale,
            // 50% Crowd/Traffic, Low BVH/RT Shadows/Hair/Grass/Particles/Decals, Tree Tess OFF.
            s.vsync = false;
            s.hdr = false;
            s.max_drawables = 3;
            s.upscaler = 0;
            s.render_scale = 0.50;
            s.sharpen_strength = 0.35;
            s.sharpen_mode = 0;
            s.frame_gen = 0;
            s.rt_live_trace = true;
            s.rt_update_rate = 1;
            s.mesh_batch = true;
            s.submit_ahead = true;
            s.texture_mip_drop = 0;
            s.game_motion_blur = false;
            s.game_gi_quality = -1;
            s.game_reflection_quality = -1;
            s.game_shadow_quality = -1;
            s.game_rt_shadows = 0;
            s.game_volumetrics_quality = -1;
            s.game_lighting_quality = -1;
            s.game_bvh_quality = 0;
            s.game_hair_quality = 0;
            s.game_particles_quality = 0;
            s.game_decals_quality = 0;
            s.game_trees_quality = -1;
            s.game_tree_tessellation = 0;
            s.game_tessellation_quality = -1;
            s.game_water_quality = -1;
            s.game_subsurface_quality = -1;
            s.game_mirror_quality = -1;
            s.game_grass_shadows = 0;
            s.game_ssro_samples = 0;
            s.game_taa_mode = -1;
            s.game_mip_bias = 0.0;
            s.game_draw_scale = 0.55;
            s.game_crowd_density = 0.50;
            s.game_traffic_density = 0.50;
            s.game_title_scaling_mode = -1;
            s.game_frame_rate_cap = 60;
        }
        1 => {
            // Balanced Ultrawide: Triple-buffered + Submit-Ahead, Every-Frame RT, stock lighting/shadows/volumetrics.
            s.vsync = false;
            s.hdr = false;
            s.max_drawables = 3;
            s.upscaler = 0;
            s.render_scale = 0.58;
            s.sharpen_strength = 0.35;
            s.sharpen_mode = 0;
            s.frame_gen = 0;
            s.rt_live_trace = true;
            s.rt_update_rate = 1;
            s.mesh_batch = true;
            s.submit_ahead = true;
            s.texture_mip_drop = 0;
            s.game_motion_blur = false;
            s.game_gi_quality = -1;
            s.game_reflection_quality = -1;
            s.game_shadow_quality = -1;
            s.game_rt_shadows = 0;
            s.game_volumetrics_quality = -1;
            s.game_lighting_quality = -1;
            s.game_bvh_quality = 1;
            s.game_hair_quality = -1;
            s.game_particles_quality = -1;
            s.game_decals_quality = -1;
            s.game_trees_quality = -1;
            s.game_tree_tessellation = -1;
            s.game_tessellation_quality = -1;
            s.game_water_quality = -1;
            s.game_subsurface_quality = -1;
            s.game_mirror_quality = -1;
            s.game_grass_shadows = -1;
            s.game_ssro_samples = 0;
            s.game_taa_mode = -1;
            s.game_mip_bias = 0.0;
            s.game_draw_scale = 0.80;
            s.game_crowd_density = 0.80;
            s.game_traffic_density = 0.80;
            s.game_title_scaling_mode = -1;
            s.game_frame_rate_cap = 60;
        }
        2 => {
            // High Quality (Console Stock engine quality + Game TAA2 + Motion Blur Off)
            s.vsync = false;
            s.max_drawables = 2;
            s.upscaler = 0;
            s.render_scale = 0.67;
            s.sharpen_strength = 0.25;
            s.sharpen_mode = 0;
            s.frame_gen = 0;
            s.rt_live_trace = true;
            s.rt_update_rate = 1;
            s.mesh_batch = true;
            s.texture_mip_drop = 0;
            s.game_motion_blur = false;
            s.game_gi_quality = -1;
            s.game_reflection_quality = -1;
            s.game_shadow_quality = -1;
            s.game_rt_shadows = -1;
            s.game_volumetrics_quality = -1;
            s.game_lighting_quality = -1;
            s.game_bvh_quality = -1;
            s.game_hair_quality = -1;
            s.game_particles_quality = -1;
            s.game_decals_quality = -1;
            s.game_trees_quality = -1;
            s.game_tree_tessellation = -1;
            s.game_tessellation_quality = -1;
            s.game_water_quality = -1;
            s.game_subsurface_quality = -1;
            s.game_mirror_quality = -1;
            s.game_grass_shadows = -1;
            s.game_ssro_samples = 0;
            s.game_taa_mode = -1;
            s.game_mip_bias = 0.0;
            s.game_draw_scale = 1.0;
            s.game_crowd_density = 1.0;
            s.game_traffic_density = 1.0;
            s.game_title_scaling_mode = -1;
            s.game_frame_rate_cap = 0;
        }
        _ => {}
    });
}

#[unsafe(no_mangle)]
pub extern "C" fn calvados_settings_live_stats(out: *mut CLiveStats) {
    if out.is_null() {
        return;
    }
    let (audio_rate, audio_callbacks, audio_underruns) = crate::host::wasapi::audio_stats();
    let (mesh_pipelines, mesh_dispatches, mesh_batches) = larp_gpu::meshfallback::stats();
    let mods = crate::mods::list();
    let mods_enabled = mods.iter().filter(|m| m.enabled).count() as u32;
    let (monitor_w, monitor_h, monitor_hz) = crate::gpu::main_display();
    let (cam_aspect, cam_fov) = crate::hooks::upscaler::live_camera_aspect_fov().unwrap_or((0.0, 0.0));
    // SAFETY: valid writable `CLiveStats`.
    unsafe {
        out.write(CLiveStats {
            audio_rate,
            audio_callbacks,
            audio_underruns,
            mesh_pipelines,
            mesh_dispatches,
            mesh_batches,
            rt_bvh_active: i32::from(larp_gpu::rt_bvh_enabled()),
            cursor_unlocked: i32::from(crate::host::mnk::user_unlocked()),
            mods_enabled,
            mods_total: mods.len() as u32,
            monitor_w,
            monitor_h,
            monitor_hz,
            cam_aspect,
            cam_fov,
            active_console: u32::from(larp_gpu::console::current() == larp_gpu::console::Console::SeriesS),
        });
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn calvados_settings_test_rumble() {
    crate::host::gameinput::test_rumble();
}

#[unsafe(no_mangle)]
pub extern "C" fn calvados_settings_toggle_cursor_lock() -> i32 {
    let next = !crate::host::mnk::user_unlocked();
    crate::host::mnk::set_user_unlocked(next);
    i32::from(next)
}

// ---- Keybindings (`bindings.ini`) ----

#[unsafe(no_mangle)]
pub extern "C" fn calvados_bindings_read(out: *mut c_char, cap: usize) -> usize {
    if out.is_null() || cap == 0 {
        return 0;
    }
    let text = crate::host::mnk::read_bindings_text();
    let bytes = text.as_bytes();
    let n = bytes.len().min(cap - 1);
    // SAFETY: caller owns `out` with `cap` writable bytes.
    unsafe {
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), out as *mut u8, n);
        *out.add(n) = 0;
    }
    n
}

#[unsafe(no_mangle)]
pub extern "C" fn calvados_bindings_save(text: *const c_char, err_out: *mut c_char, err_cap: usize) -> i32 {
    let s = read_cstr(text);
    match crate::host::mnk::save_bindings_text(&s) {
        Ok(()) => 1,
        Err(e) => {
            write_err(err_out, err_cap, &e);
            0
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn calvados_bindings_reload() -> i32 {
    i32::from(crate::host::mnk::reload_now().is_ok())
}

#[unsafe(no_mangle)]
pub extern "C" fn calvados_bindings_reset() -> i32 {
    i32::from(crate::host::mnk::reset_default_bindings().is_ok())
}

// ---- Mods Manager ----

#[unsafe(no_mangle)]
pub extern "C" fn calvados_mods_count() -> u32 {
    crate::mods::list().len() as u32
}

#[unsafe(no_mangle)]
pub extern "C" fn calvados_mods_get(index: u32, out: *mut CModEntry) -> i32 {
    if out.is_null() {
        return 0;
    }
    let list = crate::mods::list();
    let Some(m) = list.get(index as usize) else { return 0 };
    let mut c = CModEntry {
        id: [0; 96],
        name: [0; 96],
        kind: [0; 24],
        enabled: i32::from(m.enabled),
        file_count: m.file_count as u32,
    };
    write_cstr(&mut c.id, &m.id);
    write_cstr(&mut c.name, &m.name);
    write_cstr(&mut c.kind, m.kind.label());
    // SAFETY: caller owns writable `CModEntry`.
    unsafe { out.write(c) };
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn calvados_mods_rescan() -> u32 {
    crate::mods::rescan().len() as u32
}

#[unsafe(no_mangle)]
pub extern "C" fn calvados_mods_set_enabled(id: *const c_char, enabled: i32) -> i32 {
    i32::from(crate::mods::set_enabled(&read_cstr(id), enabled != 0).is_ok())
}

#[unsafe(no_mangle)]
pub extern "C" fn calvados_mods_move(id: *const c_char, delta: i32) -> i32 {
    let key = read_cstr(id);
    i32::from(if delta < 0 { crate::mods::move_up(&key) } else { crate::mods::move_down(&key) })
}

#[unsafe(no_mangle)]
pub extern "C" fn calvados_mods_remove(id: *const c_char) -> i32 {
    i32::from(crate::mods::remove(&read_cstr(id)).is_ok())
}

#[unsafe(no_mangle)]
pub extern "C" fn calvados_mods_install(path: *const c_char, err_out: *mut c_char, err_cap: usize) -> i32 {
    let p = read_cstr(path);
    match crate::mods::install_from_path(Path::new(&p)) {
        Ok(entry) => {
            eprintln!("calvados: mods: installed '{}' ({}, {} files)", entry.name, entry.kind.label(), entry.file_count);
            1
        }
        Err(e) => {
            write_err(err_out, err_cap, &e);
            0
        }
    }
}

// ---- Finder / Folder Shortcuts ----

/// Opens a Calvados folder or file in macOS Finder (`0`=data root, `1`=mods, `2`=shader-replace,
/// `3`=shader cache, `4`=convert-check, `5`=settings.ini, `6`=bindings.ini, `7`=last-run.log).
#[unsafe(no_mangle)]
pub extern "C" fn calvados_open_path(which: i32) {
    let root = settings::data_dir();
    let target = match which {
        0 => root,
        1 => crate::mods::mods_dir(),
        2 => root.join("shader-replace"),
        3 => root.join("cache"),
        4 => root.join("cache/convert-check"),
        5 => settings::settings_path(),
        6 => crate::host::mnk::config_path(),
        7 => root.join("last-run.log"),
        _ => return,
    };
    if target.extension().is_none() {
        let _ = std::fs::create_dir_all(&target);
    }
    if target.exists() {
        let _ = Command::new("/usr/bin/open").arg(&target).spawn();
    } else if let Some(parent) = target.parent() {
        let _ = std::fs::create_dir_all(parent);
        let _ = Command::new("/usr/bin/open").arg(parent).spawn();
    }
}

fn write_err(out: *mut c_char, cap: usize, msg: &str) {
    if out.is_null() || cap == 0 {
        return;
    }
    if let Ok(cs) = CString::new(msg.replace('\0', " ")) {
        let b = cs.as_bytes();
        let n = b.len().min(cap - 1);
        // SAFETY: caller owns `out` with `cap` bytes.
        unsafe {
            std::ptr::copy_nonoverlapping(b.as_ptr(), out as *mut u8, n);
            *out.add(n) = 0;
        }
    }
}
