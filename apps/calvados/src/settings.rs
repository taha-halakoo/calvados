//! Unified persistent & live settings store for the Calvados Control Center (`F10`).
//!
//! Persisted in `~/Games/calvados/settings.ini`. Explicit `CALVADOS_*` / `LARP_*` environment
//! variables passed on the command line take precedence over `settings.ini` at launch, while
//! changes made in the Control Center apply immediately (when live-supported) and save back
//! to `settings.ini`.
//!
//! Permanent rule (`AGENTS.md`): every new Calvados feature, toggle, or tunable parameter
//! MUST be registered here and exposed in the `F10` Control Center (`gpu/settings_ui.{rs,m}`).

use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

use crate::host::mnk::PromptMode;

/// Full settings snapshot for Calvados.
#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    // ---- Display & Graphics ----
    pub resolution: String,       // "auto", "native", or "WxH" (restart)
    pub display_index: u32,       // 0=Main display, 1..N=1-based macOS display index (live move + next launch auto-res)
    pub scaling_mode: u32,        // 0=Aspect Fit (no stretch), 1=Fill/Crop, 2=Stretch (live)
    pub ultrawide: bool,          // auto-enable any-aspect/ultrawide patches (restart)
    pub loading_art_fill: bool,   // false=Fit 16:9 pillarboxed, true=Fill zoomed (restart)
    pub fullscreen: bool,         // windowed by default (live)
    pub vsync: bool,              // CAMetalLayer displaySyncEnabled (live)
    pub max_drawables: u32,       // 2 (low latency) or 3 (smooth) (live)
    pub hdr: bool,                // HDR output (live)
    pub fov_scale: f64,           // 0.5..=2.0 (restart)
    pub hud_scale: f64,           // 0.8..=2.0 (restart)
    pub hud_mode: u8,             // 0=Scaled 4K (recommended), 1=Native 1:1 unscaled (restart)

    // ---- Upscaler & Frame Generation ----
    pub upscaler: u32,            // 0=Game TAA2, 1=MetalFX Temporal, 2=AMD FSR 3.1 (live)
    pub render_scale: f64,        // 0.50..=1.0 (live; MetalFX <= 2x)
    pub sharpen_strength: f64,    // 0.0..=1.0 (live)
    pub sharpen_mode: u32,        // 0=AMD RCAS, 1=AMD CAS (live)
    pub frame_gen: u32,           // 0=Off, 1=2x: AMD FSR 3.1 (LARP_FSR_PATH), else the built-in one (live)

    // ---- GTA VI Native Engine Graphics (`frame_settings_mgr_apply` + `population`, boot + live) ----
    pub game_motion_blur: bool,          // false=Off (kills low-FPS character smear)
    pub game_gi_quality: i32,            // -1=Default, 0=Low, 1=Med, 2=High, 3=Ultra
    pub game_reflection_quality: i32,    // -1..=3
    pub game_shadow_quality: i32,        // -1..=3 (sun + local + soft shadows)
    pub game_rt_shadows: i32,            // -1..=3 (RT sun + local + dynamic shadows)
    pub game_volumetrics_quality: i32,   // -1..=3
    pub game_lighting_quality: i32,      // -1..=3
    pub game_bvh_quality: i32,           // -1..=3
    pub game_hair_quality: i32,          // -1..=3
    pub game_particles_quality: i32,     // -1..=3
    pub game_decals_quality: i32,        // -1..=3
    pub game_trees_quality: i32,         // -1..=3
    pub game_tree_tessellation: i32,     // -1=Default, 0=Off, 1=On
    pub game_tessellation_quality: i32,  // -1..=3
    pub game_water_quality: i32,         // -1..=3
    pub game_subsurface_quality: i32,    // -1..=3
    pub game_mirror_quality: i32,        // -1..=3
    pub game_grass_shadows: i32,         // -1..=3
    pub game_ssro_samples: i32,          // 0=Default, else 1/2/4/8
    pub game_taa_mode: i32,              // -1=Default, 0=Off, 1=TAA1, 2=TAA2
    pub game_mip_bias: f32,              // -2.0..=1.0 (0.0 = default)
    pub game_draw_scale: f32,            // 0.20..=1.50 (1.0 = default)
    pub game_crowd_density: f32,         // 0.0..=1.50 (1.0 = default, live)
    pub game_traffic_density: f32,       // 0.0..=1.50 (1.0 = default, live)
    pub game_title_scaling_mode: i32,    // -1=Default, 0=1/1, 1=1/2, 2=2/3, 3=3/4
    pub game_frame_rate_cap: u32,        // 0=Default, else 30/40/60

    // ---- Ray Tracing, Shaders & Post-Processing ----
    pub rt_live_trace: bool,      // live ray-query toggle (empty TLAS when off) (live)
    pub rt_update_rate: u32,      // 1=Every frame, 2=Half (1/2), 3=Third (1/3), 4=Quarter (1/4) (live)
    pub rt_bvh_startup: bool,     // startup BVH building (CALVADOS_RT) (restart)
    pub mesh_batch: bool,         // LARP_MESH_BATCH (live)
    pub submit_ahead: bool,       // LARP_SUBMIT_AHEAD (restart; overlaps CPU & GPU submission)
    pub async_compute: bool,      // LARP_ASYNC_COMPUTE (restart)
    pub texture_mip_drop: u32,    // 0..=4 mip levels dropped (live)
    pub vram_budget_gb: u32,      // 0=Auto, else GiB cap (live)
    pub postfx_dof: bool,         // Depth of Field (restart)
    pub postfx_vignette: bool,    // Vignette (restart)
    pub postfx_dark_edges: bool,  // Dark Edges gradient (restart)
    pub postfx_heat_haze: bool,   // Heat Haze shimmer (restart)

    // ---- Performance HUD Overlay (F12) ----
    pub overlay_visible: bool,    // live
    pub overlay_mode: u32,        // 0=Bar, 1=Minimal Pill, 2=Detailed (live)
    pub overlay_corner: u32,      // 0=TL, 1=TR, 2=BL, 3=BR (live)

    // ---- Audio ----
    pub master_volume: f32,       // 0.0..=1.5 (live)
    pub muted: bool,              // live

    // ---- Input, Mouse, Keyboard, Prompts & Controller ----
    pub mnk_enabled: bool,        // live
    pub native_aim: bool,         // 1:1 raw mouse aiming (live)
    pub aim_sensitivity: f32,     // 0.0001..=0.01 (live)
    pub invert_y: bool,           // live
    pub prompt_mode: u32,         // 0=Auto, 1=Keys, 2=PlayStation, 3=Xbox (live)
    pub vibration_enabled: bool,  // controller rumble (live)
    pub vibration_intensity: f32, // 0.0..=1.0 (live)

    // ---- System / Advanced ----
    pub console_model: u32,       // 0=Xbox Series X, 1=Xbox Series S (High FPS profile) (restart)
    pub watchdog_fed: bool,       // CALVADOS_WATCHDOG=fed (restart)
    pub convert_check: bool,      // CALVADOS_CONVERT_CHECK (restart)
    pub guard_mode: String,       // "arena" | "off" | "all" (restart)
    pub hitch_threshold_ms: u32,  // 0=Off, else ms threshold for hitch WARN logs (live)
    pub list_translation: u32,    // 0=Auto (measured), 1=layer threads, 2=title threads (restart)
    pub auto_tune_fps: u32,       // 0=Off, else the raw fps the in-world auto-tuner aims for (it turns itself off when done)
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            resolution: "auto".to_owned(),
            display_index: 0,
            scaling_mode: 0,
            ultrawide: true,
            loading_art_fill: false,
            fullscreen: false,
            vsync: false,
            max_drawables: 2,
            hdr: false,
            fov_scale: 1.0,
            hud_scale: 1.0,
            hud_mode: 0,

            upscaler: 0,
            render_scale: 0.50,
            sharpen_strength: 0.35,
            sharpen_mode: 0,
            frame_gen: 0,

            game_motion_blur: false,
            game_gi_quality: -1,
            game_reflection_quality: -1,
            game_shadow_quality: -1,
            game_rt_shadows: -1,
            game_volumetrics_quality: -1,
            game_lighting_quality: -1,
            game_bvh_quality: -1,
            game_hair_quality: -1,
            game_particles_quality: -1,
            game_decals_quality: -1,
            game_trees_quality: -1,
            game_tree_tessellation: -1,
            game_tessellation_quality: -1,
            game_water_quality: -1,
            game_subsurface_quality: -1,
            game_mirror_quality: -1,
            game_grass_shadows: -1,
            game_ssro_samples: 0,
            game_taa_mode: -1,
            game_mip_bias: 0.0,
            game_draw_scale: 1.0,
            game_crowd_density: 1.0,
            game_traffic_density: 1.0,
            game_title_scaling_mode: -1,
            game_frame_rate_cap: 0,

            rt_live_trace: true,
            rt_update_rate: 1,
            rt_bvh_startup: true,
            mesh_batch: true,
            submit_ahead: true,
            async_compute: false,
            texture_mip_drop: 0,
            vram_budget_gb: 0,
            postfx_dof: true,
            postfx_vignette: true,
            postfx_dark_edges: true,
            postfx_heat_haze: true,

            overlay_visible: true,
            overlay_mode: 0,
            overlay_corner: 0,

            master_volume: 1.0,
            muted: false,

            mnk_enabled: true,
            native_aim: true,
            aim_sensitivity: 0.0015,
            invert_y: false,
            prompt_mode: 0,
            vibration_enabled: true,
            vibration_intensity: 1.0,

            console_model: 0,
            watchdog_fed: true,
            convert_check: true,
            guard_mode: "arena".to_owned(),
            hitch_threshold_ms: 150,
            list_translation: 0,
            auto_tune_fps: 0,
        }
    }
}

/// Root data directory (`~/Games/calvados`).
pub fn data_dir() -> PathBuf {
    let home = std::env::var("HOME").unwrap_or_else(|_| "/tmp".into());
    PathBuf::from(home).join("Games/calvados")
}

/// Persistent settings file (`~/Games/calvados/settings.ini`).
pub fn settings_path() -> PathBuf {
    data_dir().join("settings.ini")
}

fn store() -> &'static Mutex<Settings> {
    static STORE: OnceLock<Mutex<Settings>> = OnceLock::new();
    STORE.get_or_init(|| Mutex::new(Settings::default()))
}

fn parse_bool(v: &str) -> Option<bool> {
    match v.trim().to_ascii_lowercase().as_str() {
        "1" | "on" | "true" | "yes" => Some(true),
        "0" | "off" | "false" | "no" => Some(false),
        _ => None,
    }
}

/// The settings' upscaler as larp's: 0 the title's own (TAA2), 1 MetalFX (larp's DLSS
/// slot on macOS), 2 AMD FSR 3.1 (the FidelityFX runtime, `LARP_FSR_PATH`).
fn upscaler_of(setting: u32) -> u32 {
    match setting {
        0 => larp_gpu::dlss::OWN,
        2 => larp_gpu::dlss::FSR,
        _ => larp_gpu::dlss::DLSS,
    }
}

fn parse_console_model(v: &str) -> Option<u32> {
    match v.trim().to_ascii_lowercase().as_str() {
        "0" | "x" | "series-x" | "series_x" | "seriesx" | "xbox-series-x" => Some(0),
        "1" | "s" | "series-s" | "series_s" | "seriess" | "xbox-series-s" => Some(1),
        _ => None,
    }
}

impl Settings {
    pub fn parse_ini(text: &str) -> Self {
        let mut s = Self::default();
        for raw in text.lines() {
            let line = raw.split('#').next().unwrap_or("").trim();
            if line.is_empty() || line.starts_with('[') {
                continue;
            }
            let Some((k, v)) = line.split_once('=') else { continue };
            let key = k.trim().to_ascii_lowercase();
            let val = v.trim();
            match key.as_str() {
                "resolution" => if !val.is_empty() { s.resolution = val.to_owned(); },
                "display_index" => if let Ok(n) = val.parse::<u32>() { s.display_index = n.min(16); },
                "scaling_mode" => if let Ok(n) = val.parse::<u32>() { s.scaling_mode = n.min(2); },
                "ultrawide" => if let Some(b) = parse_bool(val) { s.ultrawide = b; },
                "loading_art_fill" => if let Some(b) = parse_bool(val) { s.loading_art_fill = b; },
                "fullscreen" => if let Some(b) = parse_bool(val) { s.fullscreen = b; },
                "vsync" => if let Some(b) = parse_bool(val) { s.vsync = b; },
                "max_drawables" => if let Ok(n) = val.parse::<u32>() { s.max_drawables = n.clamp(2, 3); },
                "hdr" => if let Some(b) = parse_bool(val) { s.hdr = b; },
                "fov_scale" => if let Ok(f) = val.parse::<f64>() { s.fov_scale = f.clamp(0.5, 2.0); },
                "hud_scale" => if let Ok(f) = val.parse::<f64>() { s.hud_scale = f.clamp(0.8, 2.0); },
                // Migrate retired `hud_mode = 2` ("HUD-only" debug switch that shrank non-HUD menus
                // to the top-left 2/3x2/3 corner) cleanly back to `0` (Scaled 4K Proportions).
                "hud_mode" => if let Ok(n) = val.parse::<u8>() { s.hud_mode = if n == 1 { 1 } else { 0 }; },

                "upscaler" => if let Ok(n) = val.parse::<u32>() { s.upscaler = n.min(2); },
                "render_scale" => if let Ok(f) = val.parse::<f64>() { s.render_scale = f.clamp(0.50, 1.0); },
                "sharpen_strength" => if let Ok(f) = val.parse::<f64>() { s.sharpen_strength = f.clamp(0.0, 1.0); },
                "sharpen_mode" => if let Ok(n) = val.parse::<u32>() { s.sharpen_mode = n.min(1); },
                "frame_gen" => if let Ok(n) = val.parse::<u32>() { s.frame_gen = n.min(1); },

                "game_motion_blur" => if let Some(b) = parse_bool(val) { s.game_motion_blur = b; },
                "game_gi_quality" => if let Ok(n) = val.parse::<i32>() { s.game_gi_quality = n.clamp(-1, 3); },
                "game_reflection_quality" => if let Ok(n) = val.parse::<i32>() { s.game_reflection_quality = n.clamp(-1, 3); },
                "game_shadow_quality" => if let Ok(n) = val.parse::<i32>() { s.game_shadow_quality = n.clamp(-1, 3); },
                "game_rt_shadows" => if let Ok(n) = val.parse::<i32>() { s.game_rt_shadows = n.clamp(-1, 3); },
                "game_volumetrics_quality" => if let Ok(n) = val.parse::<i32>() { s.game_volumetrics_quality = n.clamp(-1, 3); },
                "game_lighting_quality" => if let Ok(n) = val.parse::<i32>() { s.game_lighting_quality = n.clamp(-1, 3); },
                "game_bvh_quality" => if let Ok(n) = val.parse::<i32>() { s.game_bvh_quality = n.clamp(-1, 3); },
                "game_hair_quality" => if let Ok(n) = val.parse::<i32>() { s.game_hair_quality = n.clamp(-1, 3); },
                "game_particles_quality" => if let Ok(n) = val.parse::<i32>() { s.game_particles_quality = n.clamp(-1, 3); },
                "game_decals_quality" => if let Ok(n) = val.parse::<i32>() { s.game_decals_quality = n.clamp(-1, 3); },
                "game_trees_quality" => if let Ok(n) = val.parse::<i32>() { s.game_trees_quality = n.clamp(-1, 3); },
                "game_tree_tessellation" => if let Ok(n) = val.parse::<i32>() { s.game_tree_tessellation = n.clamp(-1, 1); },
                "game_tessellation_quality" => if let Ok(n) = val.parse::<i32>() { s.game_tessellation_quality = n.clamp(-1, 3); },
                "game_water_quality" => if let Ok(n) = val.parse::<i32>() { s.game_water_quality = n.clamp(-1, 3); },
                "game_subsurface_quality" => if let Ok(n) = val.parse::<i32>() { s.game_subsurface_quality = n.clamp(-1, 3); },
                "game_mirror_quality" => if let Ok(n) = val.parse::<i32>() { s.game_mirror_quality = n.clamp(-1, 3); },
                "game_grass_shadows" => if let Ok(n) = val.parse::<i32>() { s.game_grass_shadows = n.clamp(-1, 3); },
                "game_ssro_samples" => if let Ok(n) = val.parse::<i32>() { s.game_ssro_samples = n.clamp(0, 8); },
                "game_taa_mode" => if let Ok(n) = val.parse::<i32>() { s.game_taa_mode = n.clamp(-1, 2); },
                "game_mip_bias" => if let Ok(f) = val.parse::<f32>() { s.game_mip_bias = f.clamp(-2.0, 1.0); },
                "game_draw_scale" => if let Ok(f) = val.parse::<f32>() { s.game_draw_scale = f.clamp(0.20, 1.50); },
                "game_crowd_density" => if let Ok(f) = val.parse::<f32>() { s.game_crowd_density = f.clamp(0.0, 1.50); },
                "game_traffic_density" => if let Ok(f) = val.parse::<f32>() { s.game_traffic_density = f.clamp(0.0, 1.50); },
                "game_title_scaling_mode" => if let Ok(n) = val.parse::<i32>() { s.game_title_scaling_mode = n.clamp(-1, 10); },
                "game_frame_rate_cap" => if let Ok(n) = val.parse::<u32>() { s.game_frame_rate_cap = n.min(120); },

                "rt_live_trace" => if let Some(b) = parse_bool(val) { s.rt_live_trace = b; },
                "rt_update_rate" => if let Ok(n) = val.parse::<u32>() { s.rt_update_rate = n.clamp(1, 4); },
                "rt_bvh_startup" => if let Some(b) = parse_bool(val) { s.rt_bvh_startup = b; },
                "mesh_batch" => if let Some(b) = parse_bool(val) { s.mesh_batch = b; },
                "submit_ahead" => if let Some(b) = parse_bool(val) { s.submit_ahead = b; },
                "async_compute" => if let Some(b) = parse_bool(val) { s.async_compute = b; },
                "texture_mip_drop" => if let Ok(n) = val.parse::<u32>() { s.texture_mip_drop = n.min(4); },
                "vram_budget_gb" => if let Ok(n) = val.parse::<u32>() { s.vram_budget_gb = n.min(32); },
                "postfx_dof" => if let Some(b) = parse_bool(val) { s.postfx_dof = b; },
                "postfx_vignette" => if let Some(b) = parse_bool(val) { s.postfx_vignette = b; },
                "postfx_dark_edges" => if let Some(b) = parse_bool(val) { s.postfx_dark_edges = b; },
                "postfx_heat_haze" => if let Some(b) = parse_bool(val) { s.postfx_heat_haze = b; },

                "overlay_visible" => if let Some(b) = parse_bool(val) { s.overlay_visible = b; },
                "overlay_mode" => if let Ok(n) = val.parse::<u32>() { s.overlay_mode = n.min(2); },
                "overlay_corner" => if let Ok(n) = val.parse::<u32>() { s.overlay_corner = n.min(3); },

                "master_volume" => if let Ok(f) = val.parse::<f32>() { s.master_volume = f.clamp(0.0, 1.5); },
                "muted" => if let Some(b) = parse_bool(val) { s.muted = b; },

                "mnk_enabled" => if let Some(b) = parse_bool(val) { s.mnk_enabled = b; },
                "native_aim" => if let Some(b) = parse_bool(val) { s.native_aim = b; },
                "aim_sensitivity" => if let Ok(f) = val.parse::<f32>() { s.aim_sensitivity = f.clamp(0.0001, 0.01); },
                "invert_y" => if let Some(b) = parse_bool(val) { s.invert_y = b; },
                "prompt_mode" => if let Ok(n) = val.parse::<u32>() { s.prompt_mode = n.min(3); },
                "vibration_enabled" => if let Some(b) = parse_bool(val) { s.vibration_enabled = b; },
                "vibration_intensity" => if let Ok(f) = val.parse::<f32>() { s.vibration_intensity = f.clamp(0.0, 1.0); },

                "console_model" => {
                    if let Some(m) = parse_console_model(val) {
                        s.console_model = m;
                    }
                }
                "watchdog_fed" => if let Some(b) = parse_bool(val) { s.watchdog_fed = b; },
                "convert_check" => if let Some(b) = parse_bool(val) { s.convert_check = b; },
                "guard_mode" => {
                    let g = val.to_ascii_lowercase();
                    if matches!(g.as_str(), "arena" | "off" | "all") {
                        s.guard_mode = g;
                    }
                }
                "hitch_threshold_ms" => if let Ok(n) = val.parse::<u32>() { s.hitch_threshold_ms = n.min(5000); },
                "auto_tune_fps" => if let Ok(n) = val.parse::<u32>() { s.auto_tune_fps = n.min(120); },
                "list_translation" => {
                    s.list_translation = match val.to_ascii_lowercase().as_str() {
                        "layer" | "ours" | "1" => 1,
                        "title" | "game" | "2" => 2,
                        _ => 0,
                    };
                }
                _ => {}
            }
        }
        s
    }

    pub fn to_ini(&self) -> String {
        let b = |v: bool| if v { "1" } else { "0" };
        format!(
            "\
# Calvados Control Center settings (F10 overlay).
# Explicit CALVADOS_* / LARP_* environment variables override these values on launch.

[Display]
resolution = {}
display_index = {}
scaling_mode = {}
ultrawide = {}
loading_art_fill = {}
fullscreen = {}
vsync = {}
max_drawables = {}
hdr = {}
fov_scale = {:.2}
hud_scale = {:.2}
hud_mode = {}

[Upscaler]
upscaler = {}
render_scale = {:.2}
sharpen_strength = {:.2}
sharpen_mode = {}
frame_gen = {}

[Graphics]
game_motion_blur = {}
game_gi_quality = {}
game_reflection_quality = {}
game_shadow_quality = {}
game_rt_shadows = {}
game_volumetrics_quality = {}
game_lighting_quality = {}
game_bvh_quality = {}
game_hair_quality = {}
game_particles_quality = {}
game_decals_quality = {}
game_trees_quality = {}
game_tree_tessellation = {}
game_tessellation_quality = {}
game_water_quality = {}
game_subsurface_quality = {}
game_mirror_quality = {}
game_grass_shadows = {}
game_ssro_samples = {}
game_taa_mode = {}
game_mip_bias = {:.2}
game_draw_scale = {:.2}
game_crowd_density = {:.2}
game_traffic_density = {:.2}
game_title_scaling_mode = {}
game_frame_rate_cap = {}
rt_live_trace = {}
rt_update_rate = {}
rt_bvh_startup = {}
mesh_batch = {}
submit_ahead = {}
async_compute = {}
texture_mip_drop = {}
vram_budget_gb = {}
postfx_dof = {}
postfx_vignette = {}
postfx_dark_edges = {}
postfx_heat_haze = {}

[Overlay]
overlay_visible = {}
overlay_mode = {}
overlay_corner = {}

[Audio]
master_volume = {:.2}
muted = {}

[Input]
mnk_enabled = {}
native_aim = {}
aim_sensitivity = {:.5}
invert_y = {}
prompt_mode = {}
vibration_enabled = {}
vibration_intensity = {:.2}

[System]
console_model = {}
watchdog_fed = {}
convert_check = {}
guard_mode = {}
hitch_threshold_ms = {}
list_translation = {}
auto_tune_fps = {}
",
            self.resolution,
            self.display_index,
            self.scaling_mode,
            b(self.ultrawide),
            b(self.loading_art_fill),
            b(self.fullscreen),
            b(self.vsync),
            self.max_drawables,
            b(self.hdr),
            self.fov_scale,
            self.hud_scale,
            self.hud_mode,
            self.upscaler,
            self.render_scale,
            self.sharpen_strength,
            self.sharpen_mode,
            self.frame_gen,
            b(self.game_motion_blur),
            self.game_gi_quality,
            self.game_reflection_quality,
            self.game_shadow_quality,
            self.game_rt_shadows,
            self.game_volumetrics_quality,
            self.game_lighting_quality,
            self.game_bvh_quality,
            self.game_hair_quality,
            self.game_particles_quality,
            self.game_decals_quality,
            self.game_trees_quality,
            self.game_tree_tessellation,
            self.game_tessellation_quality,
            self.game_water_quality,
            self.game_subsurface_quality,
            self.game_mirror_quality,
            self.game_grass_shadows,
            self.game_ssro_samples,
            self.game_taa_mode,
            self.game_mip_bias,
            self.game_draw_scale,
            self.game_crowd_density,
            self.game_traffic_density,
            self.game_title_scaling_mode,
            self.game_frame_rate_cap,
            b(self.rt_live_trace),
            self.rt_update_rate,
            b(self.rt_bvh_startup),
            b(self.mesh_batch),
            b(self.submit_ahead),
            b(self.async_compute),
            self.texture_mip_drop,
            self.vram_budget_gb,
            b(self.postfx_dof),
            b(self.postfx_vignette),
            b(self.postfx_dark_edges),
            b(self.postfx_heat_haze),
            b(self.overlay_visible),
            self.overlay_mode,
            self.overlay_corner,
            self.master_volume,
            b(self.muted),
            b(self.mnk_enabled),
            b(self.native_aim),
            self.aim_sensitivity,
            b(self.invert_y),
            self.prompt_mode,
            b(self.vibration_enabled),
            self.vibration_intensity,
            if self.console_model == 1 { "series-s" } else { "series-x" },
            b(self.watchdog_fed),
            b(self.convert_check),
            self.guard_mode,
            self.hitch_threshold_ms,
            ["auto", "layer", "title"][self.list_translation.min(2) as usize],
            self.auto_tune_fps,
        )
    }
}

fn set_env_if_unset(key: &str, val: &str) {
    if std::env::var_os(key).is_none() {
        // SAFETY: called once during single-threaded startup before title threads spawn.
        unsafe { std::env::set_var(key, val) };
    }
}

/// Loads `~/Games/calvados/settings.ini` at startup (before `gpu_caches` and `hooks::install`),
/// applying saved settings unless explicitly overridden by command-line environment variables.
pub fn init_early() {
    let path = settings_path();
    let mut s = match std::fs::read_to_string(&path) {
        Ok(text) => Settings::parse_ini(&text),
        Err(_) => {
            let def = Settings::default();
            if let Some(parent) = path.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            let _ = std::fs::write(&path, def.to_ini());
            def
        }
    };

    // Respect explicit command-line env vars by mirroring them into the active snapshot.
    if let Ok(v) = std::env::var("CALVADOS_CONSOLE").or_else(|_| std::env::var("LARP_CONSOLE"))
        && let Some(m) = parse_console_model(&v)
    {
        s.console_model = m;
    }
    let active_console = if s.console_model == 1 {
        larp_gpu::console::Console::SeriesS
    } else {
        larp_gpu::console::Console::SeriesX
    };
    larp_gpu::console::set(active_console);

    if let Ok(v) = std::env::var("CALVADOS_RESOLUTION") { s.resolution = v; }
    if let Ok(v) = std::env::var("CALVADOS_DISPLAY") && let Ok(n) = v.trim().parse::<u32>() { s.display_index = n.min(16); }
    if let Ok(v) = std::env::var("CALVADOS_ULTRAWIDE") && let Some(b) = parse_bool(&v) { s.ultrawide = b; }
    if let Ok(v) = std::env::var("CALVADOS_LOADING_ART") { s.loading_art_fill = v.trim().eq_ignore_ascii_case("fill"); }
    if let Ok(v) = std::env::var("LARP_HITCH_MS") && let Ok(n) = v.trim().parse::<u32>() { s.hitch_threshold_ms = n.min(5000); }
    // Windowed by default (`AGENTS.md`): never auto-trap the desktop in fullscreen on launch
    // from a prior session's live toggle unless `CALVADOS_FULLSCREEN=1` is explicitly passed.
    s.fullscreen = std::env::var("CALVADOS_FULLSCREEN")
        .ok()
        .and_then(|v| parse_bool(&v))
        .unwrap_or(false);
    if let Ok(v) = std::env::var("LARP_VSYNC") && let Some(b) = parse_bool(&v) { s.vsync = b; }
    if let Ok(v) = std::env::var("CALVADOS_FOV") && let Ok(f) = v.trim().parse::<f64>() { s.fov_scale = f.clamp(0.5, 2.0); }
    if let Ok(v) = std::env::var("CALVADOS_HUD_SCALE") && let Ok(f) = v.trim().parse::<f64>() { s.hud_scale = f.clamp(0.8, 2.0); }
    if let Ok(v) = std::env::var("CALVADOS_RENDER_SCALE") {
        if v.trim().eq_ignore_ascii_case("off") {
            s.upscaler = 0;
        } else if let Ok(f) = v.trim().parse::<f64>() {
            s.render_scale = f.clamp(0.50, 1.0);
        }
    }
    if let Ok(v) = std::env::var("CALVADOS_MOTION_BLUR") && let Some(b) = parse_bool(&v) { s.game_motion_blur = b; }
    if let Ok(v) = std::env::var("LARP_DRAW_SCALE") && let Ok(f) = v.trim().parse::<f32>() { s.game_draw_scale = f.clamp(0.20, 1.50); }
    if let Ok(v) = std::env::var("LARP_CROWD_DENSITY") && let Ok(f) = v.trim().parse::<f32>() { s.game_crowd_density = f.clamp(0.0, 1.50); }
    if let Ok(v) = std::env::var("LARP_TRAFFIC_DENSITY") && let Ok(f) = v.trim().parse::<f32>() { s.game_traffic_density = f.clamp(0.0, 1.50); }
    if let Ok(v) = std::env::var("LARP_FRAME_RATE") && let Ok(n) = v.trim().parse::<u32>() { s.game_frame_rate_cap = n.min(120); }
    if let Ok(v) = std::env::var("CALVADOS_SHARPEN") && let Ok(f) = v.trim().parse::<f64>() { s.sharpen_strength = f.clamp(0.0, 1.0); }
    if let Ok(v) = std::env::var("CALVADOS_FRAME_GEN") && let Some(b) = parse_bool(&v) { s.frame_gen = u32::from(b); }
    if let Ok(v) = std::env::var("CALVADOS_RT") && v.trim().eq_ignore_ascii_case("off") {
        s.rt_bvh_startup = false;
        s.rt_live_trace = false;
    }
    if let Ok(v) = std::env::var("LARP_MESH_BATCH") && let Some(b) = parse_bool(&v) { s.mesh_batch = b; }
    if let Ok(v) = std::env::var("LARP_SUBMIT_AHEAD") && let Some(b) = parse_bool(&v) { s.submit_ahead = b; }
    if let Ok(v) = std::env::var("LARP_ASYNC_COMPUTE") && let Some(b) = parse_bool(&v) { s.async_compute = b; }
    if let Ok(v) = std::env::var("CALVADOS_OVERLAY") && let Some(b) = parse_bool(&v) { s.overlay_visible = b; }
    if let Ok(v) = std::env::var("CALVADOS_MNK") && let Some(b) = parse_bool(&v) { s.mnk_enabled = b; }
    if let Ok(v) = std::env::var("CALVADOS_PROMPTS") && let Some(pm) = PromptMode::parse(&v) {
        s.prompt_mode = prompt_to_u32(pm);
    }
    if let Ok(v) = std::env::var("CALVADOS_CONVERT_CHECK") && let Some(b) = parse_bool(&v) { s.convert_check = b; }
    if let Ok(v) = std::env::var("CALVADOS_GUARD") { s.guard_mode = v; }

    // Push startup-time settings into env vars only if not explicitly set on CLI.
    crate::gpu::set_target_display(s.display_index);
    crate::gpu::set_scaling_mode(s.scaling_mode);
    if !s.resolution.eq_ignore_ascii_case("auto") {
        set_env_if_unset("CALVADOS_RESOLUTION", &s.resolution);
    }
    if !s.ultrawide {
        set_env_if_unset("CALVADOS_ULTRAWIDE", "0");
    }
    if s.loading_art_fill {
        set_env_if_unset("CALVADOS_LOADING_ART", "fill");
    }
    set_env_if_unset("LARP_HITCH_MS", &s.hitch_threshold_ms.to_string());
    if s.fullscreen {
        set_env_if_unset("CALVADOS_FULLSCREEN", "1");
    }
    if s.vsync {
        set_env_if_unset("LARP_VSYNC", "1");
    }
    if (s.fov_scale - 1.0).abs() > 1e-3 {
        set_env_if_unset("CALVADOS_FOV", &format!("{:.2}", s.fov_scale));
    }
    if (s.hud_scale - 1.0).abs() > 1e-3 {
        set_env_if_unset("CALVADOS_HUD_SCALE", &format!("{:.2}", s.hud_scale));
    }
    if s.upscaler == 0 {
        set_env_if_unset("CALVADOS_RENDER_SCALE", "off");
    } else {
        set_env_if_unset("CALVADOS_RENDER_SCALE", &format!("{:.2}", s.render_scale));
    }
    set_env_if_unset("CALVADOS_SHARPEN", &format!("{:.2}", s.sharpen_strength));
    set_env_if_unset("CALVADOS_FRAME_GEN", &s.frame_gen.to_string());
    if !s.rt_bvh_startup {
        set_env_if_unset("CALVADOS_RT", "off");
        set_env_if_unset("LARP_RT", "off");
    }
    set_env_if_unset("LARP_MESH_BATCH", if s.mesh_batch { "1" } else { "0" });
    set_env_if_unset("LARP_SUBMIT_AHEAD", if s.submit_ahead { "1" } else { "0" });
    set_env_if_unset("LARP_ASYNC_COMPUTE", if s.async_compute { "1" } else { "0" });
    if !s.overlay_visible {
        set_env_if_unset("CALVADOS_OVERLAY", "0");
    }
    if !s.mnk_enabled {
        set_env_if_unset("CALVADOS_MNK", "0");
    }
    if s.watchdog_fed {
        set_env_if_unset("CALVADOS_WATCHDOG", "fed");
    }
    if !s.convert_check {
        set_env_if_unset("CALVADOS_CONVERT_CHECK", "0");
    }
    if s.guard_mode != "arena" {
        set_env_if_unset("CALVADOS_GUARD", &s.guard_mode);
    }
    // Who translates the title's list calls (larp-gpu `list/thin.rs`): measured while it
    // runs (auto), always larp-gpu's threads, or always the title's own.
    set_env_if_unset("LARP_DEFER_LISTS", ["auto", "1", "0"][s.list_translation.min(2) as usize]);

    // Apply pre-entry larp-gpu & host settings immediately.
    push_game_settings(&s);
    larp_gpu::dlss::ask_upscaler(Some(upscaler_of(s.upscaler)));
    larp_gpu::shader_cache::ask_depth_of_field(s.postfx_dof);
    larp_gpu::shader_cache::ask_vignette(s.postfx_vignette);
    larp_gpu::shader_cache::ask_dark_edges(s.postfx_dark_edges);
    larp_gpu::shader_cache::ask_heat_haze(s.postfx_heat_haze);
    larp_gpu::sharpen::ask(s.sharpen_strength);
    larp_gpu::sharpen::ask_mode(s.sharpen_mode);
    larp_gpu::hdr::ask_hdr(s.hdr);
    larp_gpu::cardmem::ask_texture_drop(s.texture_mip_drop);
    if s.vram_budget_gb > 0 {
        larp_gpu::cardmem::ask(Some(u64::from(s.vram_budget_gb) << 30));
    }
    if let Ok(v) = std::env::var("LARP_RT_THROTTLE") && let Ok(n) = v.trim().parse::<u32>() {
        s.rt_update_rate = n.clamp(1, 4);
    }
    larp_gpu::rt_set_live_trace(s.rt_live_trace);
    larp_gpu::rt_set_update_rate(s.rt_update_rate);
    larp_gpu::meshfallback::set_batch_enabled(s.mesh_batch);
    larp_gpu::set_hitch_threshold_ms(s.hitch_threshold_ms);
    crate::host::wasapi::set_master_volume(s.master_volume);
    crate::host::wasapi::set_muted(s.muted);
    crate::host::gameinput::set_vibration_enabled(s.vibration_enabled);
    crate::host::gameinput::set_vibration_intensity(s.vibration_intensity);

    *store().lock().unwrap_or_else(|e| e.into_inner()) = s;
    eprintln!(
        "calvados: settings loaded ({}; console={}; press Home / Ins / Cmd+, / F10 for Control Center)",
        path.display(),
        active_console.name()
    );
}

pub fn prompt_to_u32(m: PromptMode) -> u32 {
    match m {
        PromptMode::Auto => 0,
        PromptMode::Keys => 1,
        PromptMode::PlayStation => 2,
        PromptMode::Xbox => 3,
    }
}

pub fn u32_to_prompt(v: u32) -> PromptMode {
    match v {
        1 => PromptMode::Keys,
        2 => PromptMode::PlayStation,
        3 => PromptMode::Xbox,
        _ => PromptMode::Auto,
    }
}

/// Returns a cloned snapshot of current settings.
pub fn snapshot() -> Settings {
    store().lock().unwrap_or_else(|e| e.into_inner()).clone()
}

/// Saves the current snapshot to `~/Games/calvados/settings.ini`.
pub fn save() -> Result<(), String> {
    let s = snapshot();
    let path = settings_path();
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    std::fs::write(&path, s.to_ini()).map_err(|e| format!("write {}: {e}", path.display()))
}

/// Mutates settings, applies every live-supported subsystem immediately, and persists to disk.
pub fn update_and_apply(f: impl FnOnce(&mut Settings)) {
    let s = {
        let mut g = store().lock().unwrap_or_else(|e| e.into_inner());
        f(&mut g);
        g.clone()
    };
    apply_live(&s);
    let _ = save();
}

/// Resets all settings to defaults, applies live ones, and saves `settings.ini`.
pub fn reset_defaults() {
    update_and_apply(|s| *s = Settings::default());
}

/// Pushes all live-adjustable fields of `s` into the active runtime subsystems.
pub fn apply_live(s: &Settings) {
    // Display (AppKit CAMetalLayer & window)
    crate::gpu::set_target_display(s.display_index);
    crate::gpu::set_scaling_mode(s.scaling_mode);
    crate::gpu::set_vsync(s.vsync);
    crate::gpu::set_max_drawables(s.max_drawables);
    crate::gpu::set_fullscreen(s.fullscreen);
    larp_gpu::hdr::ask_hdr(s.hdr);
    crate::hooks::ultrawide::set_live_hud_mode(s.hud_mode);
    larp_gpu::set_hitch_threshold_ms(s.hitch_threshold_ms);

    // Upscaler & Frame Generation
    larp_gpu::dlss::ask_upscaler(Some(upscaler_of(s.upscaler)));
    larp_gpu::dlss::ask_scale(s.render_scale);
    larp_gpu::sharpen::ask(s.sharpen_strength);
    larp_gpu::sharpen::ask_mode(s.sharpen_mode);
    larp_gpu::dlssfg::ask(s.frame_gen);

    // GTA VI Native Engine Graphics (`frame_settings_mgr_apply` + live `needs_update`)
    push_game_settings(s);

    // Ray Tracing, Shaders & Memory
    larp_gpu::rt_set_live_trace(s.rt_live_trace);
    larp_gpu::rt_set_update_rate(s.rt_update_rate);
    larp_gpu::meshfallback::set_batch_enabled(s.mesh_batch);
    larp_gpu::set_hitch_threshold_ms(s.hitch_threshold_ms);
    larp_gpu::cardmem::ask_texture_drop(s.texture_mip_drop);
    larp_gpu::cardmem::ask(if s.vram_budget_gb == 0 {
        None
    } else {
        Some(u64::from(s.vram_budget_gb) << 30)
    });
    larp_gpu::shader_cache::ask_depth_of_field(s.postfx_dof);
    larp_gpu::shader_cache::ask_vignette(s.postfx_vignette);
    larp_gpu::shader_cache::ask_dark_edges(s.postfx_dark_edges);
    larp_gpu::shader_cache::ask_heat_haze(s.postfx_heat_haze);

    // Performance HUD Overlay (F12)
    crate::gpu::set_overlay_state(s.overlay_visible, s.overlay_mode, s.overlay_corner);

    // Audio
    crate::host::wasapi::set_master_volume(s.master_volume);
    crate::host::wasapi::set_muted(s.muted);

    // Input, Mouse, Keyboard, Prompts & Controller Vibration
    crate::host::mnk::set_enabled(s.mnk_enabled);
    crate::host::mnk::set_native_aim(s.native_aim);
    crate::host::mnk::set_aim_sensitivity(s.aim_sensitivity);
    crate::host::mnk::set_invert_y(s.invert_y);
    crate::hooks::prompts::set_live_mode(u32_to_prompt(s.prompt_mode));
    crate::host::gameinput::set_vibration_enabled(s.vibration_enabled);
    crate::host::gameinput::set_vibration_intensity(s.vibration_intensity);
}

fn push_game_settings(s: &Settings) {
    crate::hooks::population::set_crowd_density(s.game_crowd_density);
    crate::hooks::population::set_traffic_density(s.game_traffic_density);
    crate::hooks::game_settings::set_config(crate::hooks::game_settings::NativeGraphics {
        motion_blur: s.game_motion_blur,
        gi_quality: s.game_gi_quality,
        reflection_quality: s.game_reflection_quality,
        shadow_quality: s.game_shadow_quality,
        rt_shadows: s.game_rt_shadows,
        volumetrics_quality: s.game_volumetrics_quality,
        lighting_quality: s.game_lighting_quality,
        bvh_quality: s.game_bvh_quality,
        hair_quality: s.game_hair_quality,
        particles_quality: s.game_particles_quality,
        decals_quality: s.game_decals_quality,
        trees_quality: s.game_trees_quality,
        tree_tessellation: s.game_tree_tessellation,
        tessellation_quality: s.game_tessellation_quality,
        water_quality: s.game_water_quality,
        subsurface_quality: s.game_subsurface_quality,
        mirror_quality: s.game_mirror_quality,
        grass_shadows: s.game_grass_shadows,
        ssro_samples: s.game_ssro_samples,
        taa_mode: s.game_taa_mode,
        mip_bias: s.game_mip_bias,
        draw_scale: s.game_draw_scale,
        title_scaling_mode: s.game_title_scaling_mode,
        frame_rate_cap: s.game_frame_rate_cap,
    });
}

#[cfg(test)]
mod tests {
    use super::Settings;

    #[test]
    fn ini_roundtrip_preserves_every_field() {
        let orig = Settings {
            resolution: "2560x1080".to_owned(),
            display_index: 2,
            scaling_mode: 1,
            ultrawide: false,
            loading_art_fill: true,
            fullscreen: true,
            vsync: true,
            max_drawables: 3,
            hdr: true,
            fov_scale: 1.15,
            hud_scale: 0.90,
            hud_mode: 1,
            upscaler: 0,
            render_scale: 0.67,
            sharpen_strength: 0.55,
            sharpen_mode: 1,
            frame_gen: 1,
            game_motion_blur: true,
            game_gi_quality: 0,
            game_reflection_quality: 1,
            game_shadow_quality: 2,
            game_rt_shadows: 0,
            game_volumetrics_quality: 1,
            game_lighting_quality: 0,
            game_bvh_quality: 1,
            game_hair_quality: 0,
            game_particles_quality: 1,
            game_decals_quality: 0,
            game_trees_quality: 1,
            game_tree_tessellation: 0,
            game_tessellation_quality: 0,
            game_water_quality: 1,
            game_subsurface_quality: 0,
            game_mirror_quality: 0,
            game_grass_shadows: 0,
            game_ssro_samples: 2,
            game_taa_mode: 1,
            game_mip_bias: -0.5,
            game_draw_scale: 0.65,
            game_crowd_density: 0.50,
            game_traffic_density: 0.45,
            game_title_scaling_mode: 1,
            game_frame_rate_cap: 60,
            rt_live_trace: false,
            rt_update_rate: 3,
            rt_bvh_startup: false,
            mesh_batch: false,
            submit_ahead: false,
            async_compute: true,
            texture_mip_drop: 2,
            vram_budget_gb: 16,
            postfx_dof: false,
            postfx_vignette: false,
            postfx_dark_edges: false,
            postfx_heat_haze: false,
            overlay_visible: false,
            overlay_mode: 2,
            overlay_corner: 3,
            master_volume: 0.75,
            muted: true,
            mnk_enabled: false,
            native_aim: false,
            aim_sensitivity: 0.0025,
            invert_y: true,
            prompt_mode: 2,
            vibration_enabled: false,
            vibration_intensity: 0.40,
            console_model: 1,
            watchdog_fed: false,
            convert_check: false,
            guard_mode: "off".to_owned(),
            hitch_threshold_ms: 250,
            list_translation: 2,
            auto_tune_fps: 40,
        };
        let ini = orig.to_ini();
        let parsed = Settings::parse_ini(&ini);
        assert_eq!(parsed.resolution, orig.resolution);
        assert_eq!(parsed.display_index, orig.display_index);
        assert_eq!(parsed.scaling_mode, orig.scaling_mode);
        assert_eq!(parsed.ultrawide, orig.ultrawide);
        assert_eq!(parsed.loading_art_fill, orig.loading_art_fill);
        assert_eq!(parsed.fullscreen, orig.fullscreen);
        assert_eq!(parsed.vsync, orig.vsync);
        assert_eq!(parsed.max_drawables, orig.max_drawables);
        assert_eq!(parsed.hdr, orig.hdr);
        assert!((parsed.fov_scale - orig.fov_scale).abs() < 1e-3);
        assert!((parsed.hud_scale - orig.hud_scale).abs() < 1e-3);
        assert_eq!(parsed.hud_mode, orig.hud_mode);
        // Legacy broken `hud_mode = 2` (HUD-only debug switch) auto-migrates to `0` (Scaled 4K).
        assert_eq!(Settings::parse_ini("hud_mode = 2\n").hud_mode, 0);
        assert_eq!(parsed.upscaler, orig.upscaler);
        assert!((parsed.render_scale - orig.render_scale).abs() < 1e-3);
        assert!((parsed.sharpen_strength - orig.sharpen_strength).abs() < 1e-3);
        assert_eq!(parsed.sharpen_mode, orig.sharpen_mode);
        assert_eq!(parsed.frame_gen, orig.frame_gen);
        assert_eq!(parsed.game_motion_blur, orig.game_motion_blur);
        assert_eq!(parsed.game_gi_quality, orig.game_gi_quality);
        assert_eq!(parsed.game_reflection_quality, orig.game_reflection_quality);
        assert_eq!(parsed.game_shadow_quality, orig.game_shadow_quality);
        assert_eq!(parsed.game_rt_shadows, orig.game_rt_shadows);
        assert_eq!(parsed.game_volumetrics_quality, orig.game_volumetrics_quality);
        assert_eq!(parsed.game_lighting_quality, orig.game_lighting_quality);
        assert_eq!(parsed.game_bvh_quality, orig.game_bvh_quality);
        assert_eq!(parsed.game_hair_quality, orig.game_hair_quality);
        assert_eq!(parsed.game_particles_quality, orig.game_particles_quality);
        assert_eq!(parsed.game_decals_quality, orig.game_decals_quality);
        assert_eq!(parsed.game_trees_quality, orig.game_trees_quality);
        assert_eq!(parsed.game_tree_tessellation, orig.game_tree_tessellation);
        assert_eq!(parsed.game_tessellation_quality, orig.game_tessellation_quality);
        assert_eq!(parsed.game_water_quality, orig.game_water_quality);
        assert_eq!(parsed.game_subsurface_quality, orig.game_subsurface_quality);
        assert_eq!(parsed.game_mirror_quality, orig.game_mirror_quality);
        assert_eq!(parsed.game_grass_shadows, orig.game_grass_shadows);
        assert_eq!(parsed.game_ssro_samples, orig.game_ssro_samples);
        assert_eq!(parsed.game_taa_mode, orig.game_taa_mode);
        assert!((parsed.game_mip_bias - orig.game_mip_bias).abs() < 1e-3);
        assert!((parsed.game_draw_scale - orig.game_draw_scale).abs() < 1e-3);
        assert!((parsed.game_crowd_density - orig.game_crowd_density).abs() < 1e-3);
        assert!((parsed.game_traffic_density - orig.game_traffic_density).abs() < 1e-3);
        assert_eq!(parsed.game_title_scaling_mode, orig.game_title_scaling_mode);
        assert_eq!(parsed.game_frame_rate_cap, orig.game_frame_rate_cap);
        assert_eq!(parsed.rt_live_trace, orig.rt_live_trace);
        assert_eq!(parsed.rt_update_rate, orig.rt_update_rate);
        assert_eq!(parsed.rt_bvh_startup, orig.rt_bvh_startup);
        assert_eq!(parsed.mesh_batch, orig.mesh_batch);
        assert_eq!(parsed.submit_ahead, orig.submit_ahead);
        assert_eq!(parsed.async_compute, orig.async_compute);
        assert_eq!(parsed.texture_mip_drop, orig.texture_mip_drop);
        assert_eq!(parsed.vram_budget_gb, orig.vram_budget_gb);
        assert_eq!(parsed.postfx_dof, orig.postfx_dof);
        assert_eq!(parsed.postfx_vignette, orig.postfx_vignette);
        assert_eq!(parsed.postfx_dark_edges, orig.postfx_dark_edges);
        assert_eq!(parsed.postfx_heat_haze, orig.postfx_heat_haze);
        assert_eq!(parsed.overlay_visible, orig.overlay_visible);
        assert_eq!(parsed.overlay_mode, orig.overlay_mode);
        assert_eq!(parsed.overlay_corner, orig.overlay_corner);
        assert!((parsed.master_volume - orig.master_volume).abs() < 1e-3);
        assert_eq!(parsed.muted, orig.muted);
        assert_eq!(parsed.mnk_enabled, orig.mnk_enabled);
        assert_eq!(parsed.native_aim, orig.native_aim);
        assert!((parsed.aim_sensitivity - orig.aim_sensitivity).abs() < 1e-5);
        assert_eq!(parsed.invert_y, orig.invert_y);
        assert_eq!(parsed.prompt_mode, orig.prompt_mode);
        assert_eq!(parsed.vibration_enabled, orig.vibration_enabled);
        assert!((parsed.vibration_intensity - orig.vibration_intensity).abs() < 1e-3);
        assert_eq!(parsed.console_model, orig.console_model);
        assert_eq!(parsed.watchdog_fed, orig.watchdog_fed);
        assert_eq!(parsed.convert_check, orig.convert_check);
        assert_eq!(parsed.guard_mode, orig.guard_mode);
        assert_eq!(parsed.hitch_threshold_ms, orig.hitch_threshold_ms);
    }
}
