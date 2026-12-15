// Ported from larp (`apps/larp/src/hooks.rs` `population` & `crates/larp-hle/src/population.rs`).
//! Live ambient pedestrian crowd density & road/parked vehicle traffic density hooks.
//!
//! Detours GTA VI's 5 population density getters so Control Center sliders (`0%..150%`)
//! scale open-world AI, animation, physics, and draw-call overhead live without restarting.

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};

static ORIG_PED_DESIRED_SCALE: AtomicUsize = AtomicUsize::new(0);
static ORIG_PED_DENSITY: AtomicUsize = AtomicUsize::new(0);
static ORIG_PED_SCENARIO_DENSITY: AtomicUsize = AtomicUsize::new(0);
static ORIG_VEHICLE_DENSITY: AtomicUsize = AtomicUsize::new(0);
static ORIG_VEHICLE_PARKED_DENSITY: AtomicUsize = AtomicUsize::new(0);

static HOOK_CROWD_CAP: AtomicU32 = AtomicU32::new(1.0_f32.to_bits());
static HOOK_CROWD: AtomicU32 = AtomicU32::new(1.0_f32.to_bits());
static HOOK_TRAFFIC: AtomicU32 = AtomicU32::new(1.0_f32.to_bits());

static CROWD_HOOKED: AtomicBool = AtomicBool::new(false);
static TRAFFIC_HOOKED: AtomicBool = AtomicBool::new(false);

macro_rules! pop_density_hook {
    ($name:ident, $orig:ident, $scale:ident) => {
        #[unsafe(naked)]
        extern "C" fn $name() {
            core::arch::naked_asm!(
                "pushfq",
                "sub rsp, 0x20",
                "call qword ptr [rip + {orig}]",
                "mulss xmm0, dword ptr [rip + {scale}]",
                "add rsp, 0x20",
                "popfq",
                "ret",
                orig = sym $orig,
                scale = sym $scale,
            )
        }
    };
}

pop_density_hook!(ped_desired_scale_hook, ORIG_PED_DESIRED_SCALE, HOOK_CROWD_CAP);
pop_density_hook!(ped_density_hook, ORIG_PED_DENSITY, HOOK_CROWD);
pop_density_hook!(ped_scenario_density_hook, ORIG_PED_SCENARIO_DENSITY, HOOK_CROWD);
pop_density_hook!(vehicle_density_hook, ORIG_VEHICLE_DENSITY, HOOK_TRAFFIC);
pop_density_hook!(vehicle_parked_density_hook, ORIG_VEHICLE_PARKED_DENSITY, HOOK_TRAFFIC);

/// Sets live pedestrian crowd density multiplier (`0.0..=1.5`, default `1.0`).
/// Keeps `ped_desired_scale` at `>= 0.25` when `scale > 0` so story/scripted peds still spawn.
pub fn set_crowd_density(scale: f32) {
    let s = if scale.is_finite() { scale.clamp(0.0, 1.5) } else { 1.0 };
    let cap = if s == 0.0 { 0.0 } else { s.max(0.25) };
    HOOK_CROWD_CAP.store(cap.to_bits(), Ordering::Relaxed);
    HOOK_CROWD.store(s.to_bits(), Ordering::Relaxed);
}

/// Sets live road & parked vehicle traffic density multiplier (`0.0..=1.5`, default `1.0`).
pub fn set_traffic_density(scale: f32) {
    let s = if scale.is_finite() { scale.clamp(0.0, 1.5) } else { 1.0 };
    HOOK_TRAFFIC.store(s.to_bits(), Ordering::Relaxed);
}

#[allow(dead_code)]
pub fn crowd_hooked() -> bool {
    CROWD_HOOKED.load(Ordering::Relaxed)
}

#[allow(dead_code)]
pub fn traffic_hooked() -> bool {
    TRAFFIC_HOOKED.load(Ordering::Relaxed)
}

/// Detours GTA VI's 5 population density getters before title execution starts.
pub fn install(hash: &str, base: usize) -> Result<Option<String>, String> {
    let Some(p) = larp_game::hooks::hooks(hash).and_then(|h| h.population.as_ref()) else {
        CROWD_HOOKED.store(false, Ordering::Relaxed);
        TRAFFIC_HOOKED.store(false, Ordering::Relaxed);
        return Ok(None);
    };
    let place = |name: &str, f: &larp_game::hooks::Function, hook: usize, slot: &AtomicUsize| -> bool {
        // SAFETY: verified prologues in mapped image `base` before title execution starts.
        match unsafe { crate::patch::detour(base + f.rva, f.entry, f.rip_relative, hook) } {
            Ok(orig) => {
                slot.store(orig, Ordering::Release);
                tracing::debug!("hook: {name} at title+{:#x}", f.rva);
                true
            }
            Err(e) => {
                eprintln!("calvados: hooks: population {name} at title+{:#x} not placed: {e}", f.rva);
                false
            }
        }
    };
    let crowd_specs = [
        ("ped desired scale", &p.ped_desired_scale, ped_desired_scale_hook as *const () as usize, &ORIG_PED_DESIRED_SCALE),
        ("ped density", &p.ped_density, ped_density_hook as *const () as usize, &ORIG_PED_DENSITY),
        ("ped scenario density", &p.ped_scenario_density, ped_scenario_density_hook as *const () as usize, &ORIG_PED_SCENARIO_DENSITY),
    ];
    let traffic_specs = [
        ("vehicle density", &p.vehicle_density, vehicle_density_hook as *const () as usize, &ORIG_VEHICLE_DENSITY),
        ("vehicle parked density", &p.vehicle_parked_density, vehicle_parked_density_hook as *const () as usize, &ORIG_VEHICLE_PARKED_DENSITY),
    ];
    let crowd_placed = crowd_specs.iter().filter(|&&(n, f, h, s)| place(n, f, h, s)).count();
    let traffic_placed = traffic_specs.iter().filter(|&&(n, f, h, s)| place(n, f, h, s)).count();
    let crowd_ok = crowd_placed == crowd_specs.len();
    let traffic_ok = traffic_placed == traffic_specs.len();
    CROWD_HOOKED.store(crowd_ok, Ordering::Relaxed);
    TRAFFIC_HOOKED.store(traffic_ok, Ordering::Relaxed);
    if !crowd_ok && !traffic_ok {
        return Err("no population getters matched".into());
    }
    let crowd_pct = (f32::from_bits(HOOK_CROWD.load(Ordering::Relaxed)) * 100.0).round() as u32;
    let traffic_pct = (f32::from_bits(HOOK_TRAFFIC.load(Ordering::Relaxed)) * 100.0).round() as u32;
    Ok(Some(format!(
        "population density (crowd {}%, traffic {}%, {}/5 hooks)",
        crowd_pct,
        traffic_pct,
        crowd_placed + traffic_placed
    )))
}
