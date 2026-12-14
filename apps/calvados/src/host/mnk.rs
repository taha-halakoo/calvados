//! Full Mouse & Keyboard emulation ported from VODKA (`crates/larp-hle/src/modules/gameinput/mnk.rs`).
//!
//! Reads (and auto-creates) `~/Games/calvados/bindings.ini` (or `CALVADOS_MNK_BINDINGS` /
//! `LARP_MNK_BINDINGS`), live-reloading whenever the file changes on disk. Maps keys,
//! Mouse1..Mouse5, scroll wheel notches, and relative mouse movement into the Xbox GameInput
//! pad state + 1:1 native mouse aim (`crate::hooks::mouselook`), and exports the bound key
//! map (`bound_keys()`) for live in-game keyboard prompt replacement (`crate::hooks::prompts`).
//!
//! Live hotkeys:
//! - `F6`: toggle cursor lock (free the mouse anytime to reach the macOS desktop)
//! - `[` / `]`: decrease / increase 1:1 mouse aim sensitivity by 10%

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Instant, SystemTime};

use larp_core::pad::PadControl;

use super::gameinput::{
    A, B, DOWN, KeyState, LEFT, LEFT_SHOULDER, LEFT_STICK, MENU, PadState, RIGHT, RIGHT_SHOULDER, RIGHT_STICK, UP,
    VIEW, X, Y,
};

const WHEEL_UP: u8 = 0x0E;
const WHEEL_DOWN: u8 = 0x0F;
const WHEEL_DELTA: i32 = 120;
const WHEEL_PULSE_MS: u64 = 70;
const WHEEL_GAP_MS: u64 = 40;
const WHEEL_QUEUE_MAX: usize = 16;

/// VODKA's exact default `bindings.ini` for GTA VI.
pub const DEFAULT_BINDINGS_INI: &str = "\
# Calvados Mouse & Keyboard bindings (ported from VODKA).
# Save this file to reload bindings live while playing.
# Live hotkeys: F6 = toggle cursor lock, [ / ] = adjust AimSensitivity.
Enabled = 1
Sensitivity = 0.135
NativeAim = 1
AimSensitivity = 0.0015
InvertY = 0
Prompts = auto
Focus = CapsLock, Mouse4
MoveUp = W
MoveDown = S
MoveLeft = A
MoveRight = D
RT = Mouse1
LT = Mouse2
A = Shift, Enter
B = R, Backspace
X = Space, X
Y = F
LB = Tab
RB = Q, Mouse5
LS = Ctrl
RS = C, Mouse3
Menu = Esc
View = V
DpadUp = Up
DpadDown = Down
DpadLeft = Left
DpadRight = E, Right
LookUp = I
LookDown = K
LookLeft = J
LookRight = L
";

/// On-screen button prompt style (`Prompts` in `bindings.ini` or `CALVADOS_PROMPTS`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PromptMode {
    #[default]
    Auto,
    Keys,
    Xbox,
    PlayStation,
}

impl PromptMode {
    pub fn parse(s: &str) -> Option<Self> {
        Some(match s.trim().to_ascii_lowercase().as_str() {
            "auto" => Self::Auto,
            "keys" | "keycaps" | "keyboard" | "kb" | "kbm" => Self::Keys,
            "xbox" => Self::Xbox,
            "playstation" | "ps" | "dualsense" | "dualshock" => Self::PlayStation,
            _ => return None,
        })
    }
}

const BUTTONS: &[(&str, u32)] = &[
    ("A", A),
    ("B", B),
    ("X", X),
    ("Y", Y),
    ("LB", LEFT_SHOULDER),
    ("RB", RIGHT_SHOULDER),
    ("LS", LEFT_STICK),
    ("RS", RIGHT_STICK),
    ("Menu", MENU),
    ("View", VIEW),
    ("DpadUp", UP),
    ("DpadDown", DOWN),
    ("DpadLeft", LEFT),
    ("DpadRight", RIGHT),
];

const AXES: [&str; 10] = [
    "LT", "RT", "MoveLeft", "MoveRight", "MoveDown", "MoveUp", "LookLeft", "LookRight", "LookDown", "LookUp",
];

#[derive(Clone, Debug)]
struct Bindings {
    enabled: bool,
    buttons: Vec<(u8, u32)>,
    axes: [Vec<u8>; 10],
    focus: Vec<u8>,
    sensitivity: f32,
    native_aim: bool,
    aim_sensitivity: f32,
    invert_y: bool,
    prompts: PromptMode,
}

impl Default for Bindings {
    fn default() -> Self {
        parse(DEFAULT_BINDINGS_INI).expect("DEFAULT_BINDINGS_INI must parse")
    }
}

fn flag(s: &str) -> Option<bool> {
    match s.trim().to_ascii_lowercase().as_str() {
        "1" | "on" | "true" | "yes" => Some(true),
        "0" | "off" | "false" | "no" => Some(false),
        _ => None,
    }
}

fn is_unbound(s: &str) -> bool {
    matches!(s.trim().to_ascii_lowercase().as_str(), "" | "none" | "unbound" | "off")
}

/// Parses a key name from `bindings.ini` into a Windows virtual-key code (`1..=6` for Mouse1..5,
/// `0x0E`/`0x0F` for WheelUp/WheelDown).
pub fn parse_key(name: &str) -> Option<u8> {
    let t = name.trim();
    if t.len() == 1 {
        let b = t.as_bytes()[0].to_ascii_uppercase();
        if b.is_ascii_uppercase() || b.is_ascii_digit() {
            return Some(b);
        }
    }
    Some(match t.to_ascii_uppercase().as_str() {
        "MOUSE1" | "LMB" | "LEFTMOUSE" | "MOUSELEFT" => 1,
        "MOUSE2" | "RMB" | "RIGHTMOUSE" | "MOUSERIGHT" => 2,
        "MOUSE3" | "MMB" | "MIDDLEMOUSE" | "MOUSEMIDDLE" => 4,
        "MOUSE4" | "XBUTTON1" | "MB4" | "MOUSEBACK" => 5,
        "MOUSE5" | "XBUTTON2" | "MB5" | "MOUSEFORWARD" => 6,
        "WHEELUP" | "SCROLLUP" | "MWHEELUP" => WHEEL_UP,
        "WHEELDOWN" | "SCROLLDOWN" | "MWHEELDOWN" => WHEEL_DOWN,
        "BACKSPACE" | "BACK" => 0x08,
        "TAB" => 0x09,
        "ENTER" | "RETURN" => 0x0D,
        "SHIFT" => 0x10,
        "LSHIFT" | "LEFTSHIFT" => 0xA0,
        "RSHIFT" | "RIGHTSHIFT" => 0xA1,
        "CTRL" | "CONTROL" => 0x11,
        "LCTRL" | "LEFTCTRL" | "LEFTCONTROL" => 0xA2,
        "RCTRL" | "RIGHTCTRL" | "RIGHTCONTROL" => 0xA3,
        "ALT" | "OPTION" => 0x12,
        "LALT" | "LEFTALT" | "LOPTION" => 0xA4,
        "RALT" | "RIGHTALT" | "ROPTION" => 0xA5,
        "CAPSLOCK" | "CAPS" => 0x14,
        "ESC" | "ESCAPE" => 0x1B,
        "SPACE" | "SPACEBAR" => 0x20,
        "PAGEUP" | "PGUP" => 0x21,
        "PAGEDOWN" | "PGDN" => 0x22,
        "END" => 0x23,
        "HOME" => 0x24,
        "LEFT" => 0x25,
        "UP" => 0x26,
        "RIGHT" => 0x27,
        "DOWN" => 0x28,
        "INSERT" | "INS" => 0x2D,
        "DELETE" | "DEL" => 0x2E,
        "NUM0" | "NUMPAD0" => 0x60,
        "NUM1" | "NUMPAD1" => 0x61,
        "NUM2" | "NUMPAD2" => 0x62,
        "NUM3" | "NUMPAD3" => 0x63,
        "NUM4" | "NUMPAD4" => 0x64,
        "NUM5" | "NUMPAD5" => 0x65,
        "NUM6" | "NUMPAD6" => 0x66,
        "NUM7" | "NUMPAD7" => 0x67,
        "NUM8" | "NUMPAD8" => 0x68,
        "NUM9" | "NUMPAD9" => 0x69,
        "F1" => 0x70,
        "F2" => 0x71,
        "F3" => 0x72,
        "F4" => 0x73,
        "F5" => 0x74,
        "F6" => 0x75,
        "F7" => 0x76,
        "F8" => 0x77,
        "F9" => 0x78,
        "F10" => 0x79,
        "F11" => 0x7A,
        "F12" => 0x7B,
        "SEMICOLON" => 0xBA,
        "EQUALS" | "PLUS" => 0xBB,
        "COMMA" => 0xBC,
        "MINUS" => 0xBD,
        "PERIOD" | "DOT" => 0xBE,
        "SLASH" => 0xBF,
        "GRAVE" | "TILDE" => 0xC0,
        "LBRACKET" => 0xDB,
        "BACKSLASH" => 0xDC,
        "RBRACKET" => 0xDD,
        "QUOTE" | "APOSTROPHE" => 0xDE,
        _ => return None,
    })
}

fn parse(text: &str) -> Result<Bindings, String> {
    let mut enabled = true;
    let mut buttons = Vec::new();
    let mut axes: [Vec<u8>; 10] = Default::default();
    let mut focus = Vec::new();
    let mut sensitivity = 0.135f32;
    let mut native_aim = true;
    let mut aim_sensitivity = 0.0015f32;
    let mut invert_y = false;
    let mut prompts = PromptMode::Auto;

    for raw in text.trim_start_matches('\u{FEFF}').lines() {
        let line = raw.split('#').next().unwrap_or("").trim();
        if line.is_empty() || line.starts_with('[') || line.starts_with(';') {
            continue;
        }
        let Some((lhs, rhs)) = line.split_once('=') else { continue };
        let k = lhs.trim();
        let v = rhs.trim();
        if k.eq_ignore_ascii_case("Enabled") {
            if let Some(b) = flag(v) {
                enabled = b;
            }
        } else if k.eq_ignore_ascii_case("Sensitivity") {
            if let Ok(f) = v.parse::<f32>()
                && f.is_finite()
                && f > 0.0
            {
                sensitivity = f.clamp(0.005, 5.0);
            }
        } else if k.eq_ignore_ascii_case("NativeAim") {
            if let Some(b) = flag(v) {
                native_aim = b;
            }
        } else if k.eq_ignore_ascii_case("AimSensitivity") {
            if let Ok(f) = v.parse::<f32>()
                && f.is_finite()
                && f > 0.0
            {
                aim_sensitivity = f.clamp(0.00005, 0.05);
            }
        } else if k.eq_ignore_ascii_case("InvertY") {
            if let Some(b) = flag(v) {
                invert_y = b;
            }
        } else if k.eq_ignore_ascii_case("Prompts") {
            if let Some(m) = PromptMode::parse(v) {
                prompts = m;
            }
        } else if k.eq_ignore_ascii_case("Focus") {
            focus.clear();
            if !is_unbound(v) {
                for tok in v.split(',') {
                    if let Some(vk) = parse_key(tok) {
                        focus.push(vk);
                    }
                }
            }
        } else if let Some(&(_, bit)) = BUTTONS.iter().find(|&&(n, _)| n.eq_ignore_ascii_case(k)) {
            buttons.retain(|&(_, b)| b != bit);
            if !is_unbound(v) {
                for tok in v.split(',') {
                    if let Some(vk) = parse_key(tok) {
                        buttons.push((vk, bit));
                    }
                }
            }
        } else if let Some(idx) = AXES.iter().position(|&n| n.eq_ignore_ascii_case(k)) {
            axes[idx].clear();
            if !is_unbound(v) {
                for tok in v.split(',') {
                    if let Some(vk) = parse_key(tok) {
                        axes[idx].push(vk);
                    }
                }
            }
        }
    }

    Ok(Bindings {
        enabled,
        buttons,
        axes,
        focus,
        sensitivity,
        native_aim,
        aim_sensitivity,
        invert_y,
        prompts,
    })
}

fn bindings_path() -> PathBuf {
    if let Some(p) = std::env::var_os("CALVADOS_MNK_BINDINGS").or_else(|| std::env::var_os("LARP_MNK_BINDINGS")) {
        return PathBuf::from(p);
    }
    if let Some(home) = std::env::var_os("HOME") {
        return PathBuf::from(home).join("Games/calvados/bindings.ini");
    }
    PathBuf::from("bindings.ini")
}

struct Store {
    path: PathBuf,
    mtime: Mutex<Option<SystemTime>>,
    last_check: AtomicU64,
    bindings: Mutex<Arc<Bindings>>,
}

static USER_UNLOCKED: AtomicBool = AtomicBool::new(false);
static SENS_OVERRIDE_BITS: AtomicU32 = AtomicU32::new(0);
static START: OnceLock<Instant> = OnceLock::new();

fn now_ms() -> u64 {
    START.get_or_init(Instant::now).elapsed().as_millis() as u64
}

fn store() -> Option<&'static Store> {
    static STORE: OnceLock<Option<Store>> = OnceLock::new();
    STORE
        .get_or_init(|| {
            if std::env::var("CALVADOS_MNK")
                .or_else(|_| std::env::var("LARP_MNK"))
                .ok()
                .and_then(|v| flag(&v))
                == Some(false)
            {
                eprintln!("calvados: mouse and keyboard: off (CALVADOS_MNK=0)");
                return None;
            }
            let path = bindings_path();
            let text = match std::fs::read_to_string(&path) {
                Ok(s) => s,
                Err(_) => {
                    if let Some(parent) = path.parent() {
                        let _ = std::fs::create_dir_all(parent);
                    }
                    if std::fs::write(&path, DEFAULT_BINDINGS_INI).is_ok() {
                        eprintln!("calvados: mouse and keyboard: created default {}", path.display());
                    }
                    DEFAULT_BINDINGS_INI.to_owned()
                }
            };
            let b = parse(&text).unwrap_or_default();
            if !b.enabled {
                eprintln!("calvados: mouse and keyboard: off (Enabled = 0 in {})", path.display());
                return None;
            }
            let mtime = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
            eprintln!(
                "calvados: mouse and keyboard: on ({}, NativeAim={}, AimSensitivity={:.4}, F6 toggles cursor lock)",
                path.display(),
                b.native_aim,
                b.aim_sensitivity
            );
            Some(Store {
                path,
                mtime: Mutex::new(mtime),
                last_check: AtomicU64::new(0),
                bindings: Mutex::new(Arc::new(b)),
            })
        })
        .as_ref()
}

fn current_bindings() -> Option<Arc<Bindings>> {
    let s = store()?;
    let ms = now_ms();
    let prev = s.last_check.load(Relaxed);
    if ms.saturating_sub(prev) >= 1000 && s.last_check.compare_exchange(prev, ms, Relaxed, Relaxed).is_ok() {
        if let Ok(m) = std::fs::metadata(&s.path).and_then(|m| m.modified()) {
            let mut last = s.mtime.lock().unwrap_or_else(|e| e.into_inner());
            if *last != Some(m) {
                *last = Some(m);
                if let Ok(text) = std::fs::read_to_string(&s.path)
                    && let Ok(parsed) = parse(&text)
                {
                    *s.bindings.lock().unwrap_or_else(|e| e.into_inner()) = Arc::new(parsed);
                    eprintln!("calvados: mouse and keyboard: reloaded {}", s.path.display());
                }
            }
        }
    }
    Some(Arc::clone(&s.bindings.lock().unwrap_or_else(|e| e.into_inner())))
}

/// Runtime live overrides from the Control Center overlay (`0`=unset, `1`=off, `2`=on).
static LIVE_ENABLED: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);
static LIVE_NATIVE_AIM: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);
static LIVE_INVERT_Y: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

pub fn enabled() -> bool {
    match LIVE_ENABLED.load(Relaxed) {
        1 => false,
        2 => true,
        _ => store().is_some(),
    }
}

pub fn set_enabled(on: bool) {
    LIVE_ENABLED.store(if on { 2 } else { 1 }, Relaxed);
    if !on {
        crate::hooks::mouselook::set_enabled(false);
    } else {
        crate::hooks::mouselook::set_enabled(native_aim());
    }
}

pub fn native_aim() -> bool {
    match LIVE_NATIVE_AIM.load(Relaxed) {
        1 => false,
        2 => true,
        _ => current_bindings().is_some_and(|b| b.native_aim),
    }
}

pub fn set_native_aim(on: bool) {
    LIVE_NATIVE_AIM.store(if on { 2 } else { 1 }, Relaxed);
    crate::hooks::mouselook::set_enabled(enabled() && on);
}

pub fn aim_sensitivity() -> f32 {
    let ov = SENS_OVERRIDE_BITS.load(Relaxed);
    if ov != 0 {
        return f32::from_bits(ov);
    }
    current_bindings().map_or(0.0015, |b| b.aim_sensitivity)
}

pub fn set_aim_sensitivity(rad: f32) {
    let c = if rad.is_finite() { rad.clamp(0.00005, 0.05) } else { 0.0015 };
    SENS_OVERRIDE_BITS.store(c.to_bits(), Relaxed);
    crate::hooks::mouselook::set_sensitivity(c);
}

pub fn invert_y() -> bool {
    match LIVE_INVERT_Y.load(Relaxed) {
        1 => false,
        2 => true,
        _ => current_bindings().is_some_and(|b| b.invert_y),
    }
}

pub fn set_invert_y(on: bool) {
    LIVE_INVERT_Y.store(if on { 2 } else { 1 }, Relaxed);
    crate::hooks::mouselook::set_invert_y(on);
}

pub fn set_user_unlocked(unlocked: bool) {
    USER_UNLOCKED.store(unlocked, Relaxed);
}

/// Public accessor for the active `bindings.ini` path.
pub fn config_path() -> PathBuf {
    bindings_path()
}

/// Forces an immediate reload of `bindings.ini` from disk and updates live prompt glyphs.
pub fn reload_now() -> Result<(), String> {
    let path = bindings_path();
    let text = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let parsed = parse(&text)?;
    if let Some(s) = store() {
        *s.bindings.lock().unwrap_or_else(|e| e.into_inner()) = Arc::new(parsed.clone());
        if let Ok(m) = std::fs::metadata(&path).and_then(|m| m.modified()) {
            *s.mtime.lock().unwrap_or_else(|e| e.into_inner()) = Some(m);
        }
    }
    larp_game::prompts::use_bound_keys(bound_keys_from(&parsed));
    eprintln!("calvados: mouse and keyboard: reloaded {}", path.display());
    Ok(())
}

/// Reads the raw text of `bindings.ini` (creating the default file if missing).
pub fn read_bindings_text() -> String {
    let path = bindings_path();
    std::fs::read_to_string(&path).unwrap_or_else(|_| DEFAULT_BINDINGS_INI.to_owned())
}

/// Validates, writes, and live-reloads new `bindings.ini` content.
pub fn save_bindings_text(text: &str) -> Result<(), String> {
    let parsed = parse(text)?;
    let path = bindings_path();
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    std::fs::write(&path, text).map_err(|e| format!("write {}: {e}", path.display()))?;
    if let Some(s) = store() {
        *s.bindings.lock().unwrap_or_else(|e| e.into_inner()) = Arc::new(parsed.clone());
        if let Ok(m) = std::fs::metadata(&path).and_then(|m| m.modified()) {
            *s.mtime.lock().unwrap_or_else(|e| e.into_inner()) = Some(m);
        }
    }
    larp_game::prompts::use_bound_keys(bound_keys_from(&parsed));
    Ok(())
}

/// Restores the default VODKA/GTA VI `bindings.ini` and live-reloads it.
pub fn reset_default_bindings() -> Result<(), String> {
    save_bindings_text(DEFAULT_BINDINGS_INI)
}

pub fn prompt_mode() -> PromptMode {
    if let Ok(v) = std::env::var("CALVADOS_PROMPTS").or_else(|_| std::env::var("LARP_PROMPTS")) {
        if let Some(m) = PromptMode::parse(&v) {
            return m;
        }
    }
    current_bindings().map_or(PromptMode::Auto, |b| b.prompts)
}

pub fn user_unlocked() -> bool {
    USER_UNLOCKED.load(Relaxed)
}

/// Returns the bound keys per `PadControl` so `larp_game::prompts::use_bound_keys` draws the
/// exact keyboard/mouse labels matching `bindings.ini`.
pub fn bound_keys() -> Vec<(PadControl, Vec<u8>)> {
    let Some(b) = current_bindings() else {
        return Vec::new();
    };
    bound_keys_from(&b)
}

fn bound_keys_from(b: &Bindings) -> Vec<(PadControl, Vec<u8>)> {
    let button_vks = |bit: u32| -> Vec<u8> {
        b.buttons.iter().filter(|&&(_, b2)| b2 == bit).map(|&(vk, _)| vk).collect()
    };
    vec![
        (PadControl::A, button_vks(A)),
        (PadControl::B, button_vks(B)),
        (PadControl::X, button_vks(X)),
        (PadControl::Y, button_vks(Y)),
        (PadControl::LeftShoulder, button_vks(LEFT_SHOULDER)),
        (PadControl::RightShoulder, button_vks(RIGHT_SHOULDER)),
        (PadControl::LeftStick, button_vks(LEFT_STICK)),
        (PadControl::RightStick, button_vks(RIGHT_STICK)),
        (PadControl::Menu, button_vks(MENU)),
        (PadControl::View, button_vks(VIEW)),
        (PadControl::Up, button_vks(UP)),
        (PadControl::Down, button_vks(DOWN)),
        (PadControl::Left, button_vks(LEFT)),
        (PadControl::Right, button_vks(RIGHT)),
        (PadControl::LeftTrigger, b.axes[0].clone()),
        (PadControl::RightTrigger, b.axes[1].clone()),
        (PadControl::LeftStickLeft, b.axes[2].clone()),
        (PadControl::LeftStickRight, b.axes[3].clone()),
        (PadControl::LeftStickDown, b.axes[4].clone()),
        (PadControl::LeftStickUp, b.axes[5].clone()),
        (PadControl::RightStickLeft, b.axes[6].clone()),
        (PadControl::RightStickRight, b.axes[7].clone()),
        (PadControl::RightStickDown, b.axes[8].clone()),
        (PadControl::RightStickUp, b.axes[9].clone()),
    ]
}

#[derive(Default)]
struct Wheel {
    rest: i32,
    queue: VecDeque<u8>,
    now: Option<(u8, u64)>,
    free_at: u64,
}

impl Wheel {
    fn scroll(&mut self, delta: i32) {
        if delta != 0 && self.rest != 0 && (delta < 0) != (self.rest < 0) {
            self.rest = 0;
        }
        self.rest = self.rest.saturating_add(delta);
        let key = if self.rest > 0 { WHEEL_UP } else { WHEEL_DOWN };
        let n = (self.rest / WHEEL_DELTA).unsigned_abs() as usize;
        self.rest %= WHEEL_DELTA;
        for _ in 0..n {
            if self.queue.len() < WHEEL_QUEUE_MAX {
                self.queue.push_back(key);
            }
        }
    }

    fn poll(&mut self, ms: u64) -> Option<u8> {
        if let Some((key, until)) = self.now {
            if ms < until {
                return Some(key);
            }
            self.now = None;
            self.free_at = until + WHEEL_GAP_MS;
        }
        if ms >= self.free_at
            && let Some(key) = self.queue.pop_front()
        {
            self.now = Some((key, ms + WHEEL_PULSE_MS));
            return Some(key);
        }
        None
    }
}

#[derive(Default)]
struct PollState {
    wheel: Wheel,
    prev_f6: bool,
    prev_lbr: bool,
    prev_rbr: bool,
}

fn poll_state() -> std::sync::MutexGuard<'static, PollState> {
    static STATE: OnceLock<Mutex<PollState>> = OnceLock::new();
    STATE.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner())
}

fn vk_held(vk: u8, keys: &[KeyState], mouse_buttons: u32, wheel_key: Option<u8>) -> bool {
    match vk {
        1 => mouse_buttons & 1 != 0,
        2 => mouse_buttons & 2 != 0,
        4 => mouse_buttons & 4 != 0,
        5 => mouse_buttons & 8 != 0,
        6 => mouse_buttons & 16 != 0,
        WHEEL_UP | WHEEL_DOWN => wheel_key == Some(vk),
        // Match generic Shift/Ctrl/Alt against either left or right side.
        0x10 => keys.iter().any(|k| matches!(k.virtual_key, 0x10 | 0xA0 | 0xA1)),
        0x11 => keys.iter().any(|k| matches!(k.virtual_key, 0x11 | 0xA2 | 0xA3)),
        0x12 => keys.iter().any(|k| matches!(k.virtual_key, 0x12 | 0xA4 | 0xA5)),
        _ => keys.iter().any(|k| k.virtual_key == vk),
    }
}

/// Evaluates the current Mouse & Keyboard state into a synthetic `PadState` and returns
/// `(pad_state, had_kbm_activity)`.
pub(crate) fn poll_pad(
    keys: &[KeyState],
    mouse_buttons: u32,
    dx16: i64,
    dy16: i64,
    wheel_delta: i32,
    native_look_active: bool,
) -> (PadState, bool) {
    if !enabled() {
        return (PadState::default(), false);
    }
    let Some(b) = current_bindings() else {
        return (PadState::default(), false);
    };

    let ms = now_ms();
    let wheel_key = {
        let mut st = poll_state();
        if wheel_delta != 0 {
            st.wheel.scroll(wheel_delta);
        }
        // Live hotkeys (edge-triggered): F6 cursor lock toggle, [ / ] aim sensitivity.
        let f6 = keys.iter().any(|k| k.virtual_key == 0x75);
        if f6 && !st.prev_f6 {
            let unlocked = !USER_UNLOCKED.load(Relaxed);
            USER_UNLOCKED.store(unlocked, Relaxed);
            eprintln!(
                "calvados: cursor lock {}",
                if unlocked { "OFF (F6 — cursor free)" } else { "AUTO (F6 — captured in-world)" }
            );
        }
        st.prev_f6 = f6;

        let lbr = keys.iter().any(|k| k.virtual_key == 0xDB);
        if lbr && !st.prev_lbr {
            let next = (aim_sensitivity() / 1.1).clamp(0.00005, 0.05);
            SENS_OVERRIDE_BITS.store(next.to_bits(), Relaxed);
            crate::hooks::mouselook::set_sensitivity(next);
            eprintln!("calvados: AimSensitivity = {next:.5}");
        }
        st.prev_lbr = lbr;

        let rbr = keys.iter().any(|k| k.virtual_key == 0xDD);
        if rbr && !st.prev_rbr {
            let next = (aim_sensitivity() * 1.1).clamp(0.00005, 0.05);
            SENS_OVERRIDE_BITS.store(next.to_bits(), Relaxed);
            crate::hooks::mouselook::set_sensitivity(next);
            eprintln!("calvados: AimSensitivity = {next:.5}");
        }
        st.prev_rbr = rbr;

        st.wheel.poll(ms)
    };

    let pad = evaluate(&b, keys, mouse_buttons, dx16, dy16, wheel_key, native_look_active);
    let activity = !keys.is_empty() || mouse_buttons != 0 || dx16.abs() > 32 || dy16.abs() > 32 || wheel_delta != 0;
    (pad, activity)
}

fn evaluate(
    b: &Bindings,
    keys: &[KeyState],
    mouse_buttons: u32,
    dx16: i64,
    dy16: i64,
    wheel_key: Option<u8>,
    native_look_active: bool,
) -> PadState {
    let any_held = |vks: &[u8]| vks.iter().any(|&vk| vk_held(vk, keys, mouse_buttons, wheel_key));
    let mut buttons = 0u32;
    for &(vk, bit) in &b.buttons {
        if vk_held(vk, keys, mouse_buttons, wheel_key) {
            buttons |= bit;
        }
    }
    if any_held(&b.focus) {
        buttons |= LEFT_STICK | RIGHT_STICK;
    }
    let axis = |idx: usize| if any_held(&b.axes[idx]) { 1.0f32 } else { 0.0f32 };
    let left_trigger = axis(0);
    let right_trigger = axis(1);
    let left_x = axis(3) - axis(2);
    let left_y = axis(5) - axis(4);
    let mut right_x = axis(7) - axis(6);
    let mut right_y = axis(9) - axis(8);

    // When native 1:1 mouse aiming is not active (e.g. weapon wheel open or NativeAim = 0),
    // map relative mouse movement cleanly to the right stick.
    if !native_look_active && (dx16 != 0 || dy16 != 0) {
        let dx = (dx16 as f32) / 16.0;
        let dy = (dy16 as f32) / 16.0;
        let sx = (dx * b.sensitivity).clamp(-1.0, 1.0);
        let sy = ((if b.invert_y { dy } else { -dy }) * b.sensitivity).clamp(-1.0, 1.0);
        if sx.abs() > right_x.abs() {
            right_x = sx;
        }
        if sy.abs() > right_y.abs() {
            right_y = sy;
        }
    }

    PadState {
        buttons,
        left_trigger,
        right_trigger,
        left_x,
        left_y,
        right_x,
        right_y,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(vk: u8) -> KeyState {
        KeyState { scan_code: 0, code_point: 0, virtual_key: vk, dead_key: false }
    }

    #[test]
    fn default_bindings_parse_and_map_gta_controls() {
        let b = parse(DEFAULT_BINDINGS_INI).expect("default bindings parse");
        assert!(b.enabled);
        assert!(b.native_aim);
        assert_eq!(b.prompts, PromptMode::Auto);

        // WASD movement + Mouse1 shoot (RT) + Mouse2 aim (LT) + Shift sprint (A) + F vehicle (Y)
        let keys = [key(b'W'), key(b'D'), key(0xA0), key(b'F')];
        let pad = evaluate(&b, &keys, 1 | 2, 0, 0, None, true);
        assert_eq!(pad.left_x, 1.0);
        assert_eq!(pad.left_y, 1.0);
        assert_eq!(pad.right_trigger, 1.0);
        assert_eq!(pad.left_trigger, 1.0);
        assert_ne!(pad.buttons & A, 0, "Shift maps to A");
        assert_ne!(pad.buttons & Y, 0, "F maps to Y");

        // CapsLock -> Focus (LS + RS)
        let focus_pad = evaluate(&b, &[key(0x14)], 0, 0, 0, None, true);
        assert_eq!(focus_pad.buttons & (LEFT_STICK | RIGHT_STICK), LEFT_STICK | RIGHT_STICK);

        // Mouse look falls back to right stick when native look is inactive
        let look_pad = evaluate(&b, &[], 0, 160, -80, None, false);
        assert!(look_pad.right_x > 0.5);
        assert!(look_pad.right_y > 0.5);

        // Bound keys export matches Shift for A and F for Y for in-game key cap prompts
        let bound = bound_keys_from(&b);
        let a_keys = &bound.iter().find(|(c, _)| *c == PadControl::A).unwrap().1;
        assert_eq!(a_keys, &[0x10, 0x0D]);
        let y_keys = &bound.iter().find(|(c, _)| *c == PadControl::Y).unwrap().1;
        assert_eq!(y_keys, &[b'F']);
    }
}
