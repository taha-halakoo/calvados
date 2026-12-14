//! Native 1:1 mouse aiming (`look_pull` hook) and GTA VI menu/pause detection for automatic
//! cursor capture/release, ported from VODKA (`crates/larp-hle/src/mouselook.rs`).

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::time::Instant;

const BUILD: &str = "b99f876b74d4a77f03af5f878223b27bd647b5c35a79d5decd9f716504239e93";
const LOOK_PULL: usize = 0x00e4_e3d0;
const LOOK_PULL_PROLOGUE: [u8; 8] = [0x41, 0x57, 0x41, 0x56, 0x56, 0x57, 0x55, 0x53];
const ENGINE_TIME_MS: usize = 0x0abb_ef40;
const UI_FRONTEND_ACTIVE: usize = 0x0984_8c01;
const USER_PAUSE: usize = 0x0abb_e2e0;
const MENU_PAUSE: usize = 0x0abb_e2e1;
const SYS_PAUSE: usize = 0x0744_6278;
const EXTRA_PAUSE: usize = 0x0745_3ed0;
const UI_MODAL_MGR: usize = 0x09e2_4df8;
const LOCAL_PLAYER: usize = 0x0ab5_6e38;
const DEFAULT_SENS: f32 = 0.0015;
const STALE_US: u64 = 500_000;

struct AtomicPair(AtomicU64);

impl AtomicPair {
    const fn new() -> Self {
        Self(AtomicU64::new(0))
    }

    #[inline]
    fn pack(dx: i32, dy: i32) -> u64 {
        u64::from(dx as u32) | (u64::from(dy as u32) << 32)
    }

    #[inline]
    fn unpack(bits: u64) -> (i32, i32) {
        (bits as u32 as i32, (bits >> 32) as u32 as i32)
    }

    fn add(&self, dx: i32, dy: i32) {
        if dx == 0 && dy == 0 {
            return;
        }
        let mut cur = self.0.load(Ordering::Relaxed);
        loop {
            let (cx, cy) = Self::unpack(cur);
            let next = Self::pack(cx.wrapping_add(dx), cy.wrapping_add(dy));
            match self.0.compare_exchange_weak(cur, next, Ordering::Release, Ordering::Relaxed) {
                Ok(_) => return,
                Err(actual) => cur = actual,
            }
        }
    }

    fn take(&self) -> (i32, i32) {
        Self::unpack(self.0.swap(0, Ordering::AcqRel))
    }

    fn clear(&self) {
        self.0.store(0, Ordering::Relaxed);
    }
}

static BASE: AtomicUsize = AtomicUsize::new(0);
static LOOK_ORIG: AtomicUsize = AtomicUsize::new(0);
static ENABLED: AtomicBool = AtomicBool::new(true);
static SENS_BITS: AtomicU32 = AtomicU32::new(0);
static INVERT_Y: AtomicBool = AtomicBool::new(false);
static RAW_DELTA16: AtomicPair = AtomicPair::new();
static LAST_LOOK_US: AtomicU64 = AtomicU64::new(0);
static START: OnceLock<Instant> = OnceLock::new();

fn now_us() -> u64 {
    START.get_or_init(Instant::now).elapsed().as_micros() as u64 + 1
}

pub fn installed() -> bool {
    BASE.load(Ordering::Acquire) != 0
}

pub fn set_enabled(on: bool) {
    ENABLED.store(on, Ordering::Relaxed);
    if !on {
        RAW_DELTA16.clear();
    }
}

pub fn is_enabled() -> bool {
    ENABLED.load(Ordering::Relaxed)
}

pub fn set_sensitivity(rad: f32) {
    let c = if rad.is_finite() { rad } else { DEFAULT_SENS }.clamp(0.00005, 0.05);
    SENS_BITS.store(c.to_bits(), Ordering::Relaxed);
}

pub fn sensitivity() -> f32 {
    let bits = SENS_BITS.load(Ordering::Relaxed);
    if bits == 0 { DEFAULT_SENS } else { f32::from_bits(bits) }
}

pub fn set_invert_y(invert: bool) {
    INVERT_Y.store(invert, Ordering::Relaxed);
}

pub fn invert_y() -> bool {
    INVERT_Y.load(Ordering::Relaxed)
}

/// Pushes raw 1/16-point mouse deltas from AppKit into the 1:1 native look accumulator.
pub fn push_raw_delta16(dx16: i64, dy16: i64) {
    if !installed() {
        return;
    }
    let dx = dx16.clamp(i32::MIN as i64, i32::MAX as i64) as i32;
    let dy = dy16.clamp(i32::MIN as i64, i32::MAX as i64) as i32;
    RAW_DELTA16.add(dx, dy);
}

pub fn discard_raw() {
    RAW_DELTA16.clear();
}

/// True when GTA VI is actively in the 3D world (local player exists, not paused, not on
/// frontend/title screen, not in a modal) so the cursor should be locked and 1:1 aiming active.
pub fn should_capture() -> bool {
    let base = BASE.load(Ordering::Acquire);
    if base == 0 {
        return false;
    }
    // SAFETY: fixed-offset globals inside the verified `BUILD` image.
    unsafe {
        let frontend = ((base + UI_FRONTEND_ACTIVE) as *const u8).read_volatile() != 0;
        let user_pause = ((base + USER_PAUSE) as *const u8).read_volatile() != 0;
        let menu_pause = ((base + MENU_PAUSE) as *const u8).read_volatile() != 0;
        let sys_pause = ((base + SYS_PAUSE) as *const u32).read_volatile() != 0;
        let extra_pause = ((base + EXTRA_PAUSE) as *const u32).read_volatile() != 0;
        let local_player = ((base + LOCAL_PLAYER) as *const usize).read_volatile() != 0;
        let modal_mgr = ((base + UI_MODAL_MGR) as *const usize).read_volatile();
        let modal_open = modal_mgr >= 0x1_0000
            && (modal_mgr >> 47) == 0
            && ((modal_mgr + 0x20) as *const u32).read_volatile() != 0;
        local_player && !frontend && !user_pause && !menu_pause && !sys_pause && !extra_pause && !modal_open
    }
}

/// True when 1:1 mouse aiming is actively consuming mouse deltas (so `mnk` does not also inject
/// right-stick movement).
pub fn native_look_active() -> bool {
    installed() && ENABLED.load(Ordering::Relaxed) && !crate::host::mnk::user_unlocked() && should_capture()
}

/// Detour around `look_pull` (`title+0xe4e3d0`): runs the title's own look function first,
/// then injects 1:1 raw mouse radians into `LookInputBlock` (`+0x00` heading, `+0x04` pitch).
extern "win64" fn look_pull_hook(block: usize, a1: usize, a2: usize, a3: usize, a4: usize, a5: usize) -> usize {
    type Original = extern "win64" fn(usize, usize, usize, usize, usize, usize) -> usize;
    // SAFETY: trampoline written before detour can execute.
    let original: Original = unsafe { std::mem::transmute(LOOK_ORIG.load(Ordering::Acquire)) };
    let ret = original(block, a1, a2, a3, a4, a5);

    if block < 0x1_0000 || (block >> 47) != 0 || (block & 3) != 0 {
        return ret;
    }
    let now = now_us();
    let prev = LAST_LOOK_US.swap(now, Ordering::Relaxed);
    if prev == 0 || now.saturating_sub(prev) > STALE_US {
        RAW_DELTA16.clear();
        return ret;
    }

    // Respect GTA VI's own look-block disablement (cutscenes, locked minigames).
    let block_locked = unsafe {
        let count = (block as *const u8).add(0x34c).cast::<u32>().read_unaligned();
        let s20 = (block as *const u8).add(0x20).cast::<f32>().read_unaligned();
        let s24 = (block as *const u8).add(0x24).cast::<f32>().read_unaligned();
        let s30 = (block as *const u8).add(0x30).cast::<f32>().read_unaligned();
        let s34 = (block as *const u8).add(0x34).cast::<f32>().read_unaligned();
        count == 0 || (s20 == 0.0 && s24 == 0.0) || (s30 == 0.0 && s34 == 0.0)
    };
    if block_locked || !ENABLED.load(Ordering::Relaxed) || crate::host::mnk::user_unlocked() {
        RAW_DELTA16.clear();
        return ret;
    }

    let (dx16, dy16) = RAW_DELTA16.take();
    if dx16 == 0 && dy16 == 0 {
        return ret;
    }

    let dx = (dx16 as f32) / 16.0;
    let dy = (dy16 as f32) / 16.0;
    let sens = {
        let bits = SENS_BITS.load(Ordering::Relaxed);
        if bits == 0 { DEFAULT_SENS } else { f32::from_bits(bits) }
    };
    let zoom = |off: usize| -> f32 {
        let z = unsafe { (block as *const u8).add(off).cast::<f32>().read_unaligned() };
        if z.is_finite() && (0.02..=2.0).contains(&z) { z } else { 1.0 }
    };
    let (sx, sy) = (zoom(0x30), zoom(0x34));
    let inv_y = INVERT_Y.load(Ordering::Relaxed);
    let dh = -dx * sens * sx;
    let dp = (if inv_y { dy } else { -dy }) * sens * sy;
    let base = BASE.load(Ordering::Relaxed);
    let now_ms = if base != 0 {
        unsafe { ((base + ENGINE_TIME_MS) as *const u32).read_unaligned() }
    } else {
        0
    };

    // SAFETY: `block` is the live `LookInputBlock` just filled by `look_pull`.
    unsafe {
        let heading = (block as *mut u8).cast::<f32>();
        let pitch = (block as *mut u8).add(0x04).cast::<f32>();
        let (h, p) = (heading.read_unaligned(), pitch.read_unaligned());
        heading.write_unaligned(if h.is_finite() { h + dh } else { dh });
        pitch.write_unaligned(if p.is_finite() { p + dp } else { dp });
        (block as *mut u8).add(0x8c).cast::<f32>().write_unaligned(1.0);
        (block as *mut u8).add(0x90).cast::<u32>().write_unaligned(now_ms);
        (block as *mut u8).add(0x94).write(1);
    }
    ret
}

/// Installs the 1:1 native mouse aiming hook for build `b99f876b` so it can be toggled
/// live from the Control Center even if initially disabled.
pub fn install(hash: &str, base: usize) -> Result<Option<String>, String> {
    if hash != BUILD {
        return Ok(None);
    }
    let on = crate::host::mnk::enabled() && crate::host::mnk::native_aim();
    ENABLED.store(on, Ordering::Relaxed);
    let sens = crate::host::mnk::aim_sensitivity();
    set_sensitivity(sens);
    INVERT_Y.store(crate::host::mnk::invert_y(), Ordering::Relaxed);
    // SAFETY: verified prologue for `BUILD`, no title thread runs yet.
    let orig = unsafe {
        crate::patch::detour(
            base + LOOK_PULL,
            &LOOK_PULL_PROLOGUE,
            &[],
            look_pull_hook as *const () as usize,
        )
    }
    .map_err(|e| format!("look_pull detour: {e}"))?;
    LOOK_ORIG.store(orig, Ordering::Release);
    BASE.store(base, Ordering::Release);
    Ok(Some(format!("1:1 mouse look (sens {sens:.4}, F6 cursor unlock)")))
}
