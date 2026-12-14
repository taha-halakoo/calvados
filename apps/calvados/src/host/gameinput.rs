//! `GameInput.dll`: input from the Mac. The title gets two devices, one gamepad and the
//! keyboard, both connected from the start to the end (a port of larp-hle's
//! `modules/gameinput.rs`: its object, device and reading tables, readings history and device
//! callbacks, without its Windows sources, PlayStation HID, stats and F10 menu).
//!
//! The gamepad is every pad GameController.framework sees joined into one ([`merged`]),
//! with the keyboard's stand-in presses on top ([`fallback`], larp's default table: Enter A,
//! Backspace B, X, Y, Esc Menu, Tab View, arrows the d-pad, W/A/S/D the left stick,
//! I/J/K/L the right, Q/E the shoulders, Z/C the triggers, F/H the stick clicks), until a
//! pad has pressed something: with a pad in the user's hands the keyboard is a keyboard.
//! Keys and mouse come from the title's window only (`appkit.m`), none while it is not the
//! key window.
//!
//! As larp, no presses reach the title while larp-gpu holds it at its menu until its
//! pipelines are made (`larp_gpu::pipeline::holding_input`, the "Compiling pipelines"
//! banner).
//!
//! A poll thread (a title thread: device callbacks are title code) turns host state into
//! readings, a new one per change.
#![allow(non_snake_case)]

use std::collections::VecDeque;
use std::ffi::c_void;
use std::ops::Deref;
use std::ptr::NonNull;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Condvar, LazyLock, Mutex, MutexGuard, PoisonError};
use std::thread::ThreadId;
use std::time::{Duration, Instant};

use crate::exports;

pub fn exports() -> Vec<super::Export> {
    exports![GameInputCreate]
}

type HRESULT = i32;
const S_OK: HRESULT = 0;
const E_INVALIDARG: HRESULT = 0x8007_0057_u32 as i32;
const E_NOTIMPL: HRESULT = 0x8000_4001_u32 as i32;
const E_NOINTERFACE: HRESULT = 0x8000_4002_u32 as i32;
const DEVICE_DISCONNECTED: HRESULT = 0x838A_0001_u32 as i32;
const DEVICE_NOT_FOUND: HRESULT = 0x838A_0002_u32 as i32;
const READING_NOT_FOUND: HRESULT = 0x838A_0003_u32 as i32;
const REFERENCE_TOO_OLD: HRESULT = 0x838A_0004_u32 as i32;

/// Input kinds (bits) our devices have.
const KEYBOARD_KIND: u32 = 0x10;
const GAMEPAD_KIND: u32 = 0x4_0000;
/// Device status of a connected device: connected, input enabled.
const STATUS_CONNECTED: u32 = 0x3;
const ASYNC_ENUMERATION: u32 = 1;

/// Gamepad buttons; the title maps each bit to one of its pad buttons.
pub(super) const MENU: u32 = 0x1;
pub(super) const VIEW: u32 = 0x2;
pub(super) const A: u32 = 0x4;
pub(super) const B: u32 = 0x8;
pub(super) const X: u32 = 0x10;
pub(super) const Y: u32 = 0x20;
pub(super) const UP: u32 = 0x40;
pub(super) const DOWN: u32 = 0x80;
pub(super) const LEFT: u32 = 0x100;
pub(super) const RIGHT: u32 = 0x200;
pub(super) const LEFT_SHOULDER: u32 = 0x400;
pub(super) const RIGHT_SHOULDER: u32 = 0x800;
pub(super) const LEFT_STICK: u32 = 0x1000;
pub(super) const RIGHT_STICK: u32 = 0x2000;

/// Host pad slots joined into [`PAD`].
const PADS: usize = 4;
/// Our devices.
const PAD: usize = 0;
const KEYBOARD: usize = 1;
const DEVICES: usize = 2;
/// Readings kept per device for next/previous lookups.
const HISTORY: usize = 32;
const POLL: Duration = Duration::from_millis(2);

/// The keyboard's stand-in gamepad (virtual key, button), as larp's.
/// Sticks: W/A/S/D left, I/J/K/L right; triggers Z and C.
const FALLBACK_BUTTONS: [(u8, u32); 14] = [
    (0x1B, MENU), // Esc
    (0x09, VIEW), // Tab
    (0x0D, A),    // Enter (Return)
    (0x08, B),    // Backspace (Delete)
    (b'X', X),
    (b'Y', Y),
    (0x26, UP), // arrows
    (0x28, DOWN),
    (0x25, LEFT),
    (0x27, RIGHT),
    (b'Q', LEFT_SHOULDER),
    (b'E', RIGHT_SHOULDER),
    (b'F', LEFT_STICK),
    (b'H', RIGHT_STICK),
];

/// A gamepad reading: triggers 0 to 1, sticks -1 to 1 (up positive). Also the layout
/// `calvados_input_pad` fills.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct PadState {
    pub(super) buttons: u32,
    pub(super) left_trigger: f32,
    pub(super) right_trigger: f32,
    pub(super) left_x: f32,
    pub(super) left_y: f32,
    pub(super) right_x: f32,
    pub(super) right_y: f32,
}

impl PadState {
    /// Whether anything on the pad is pressed or held off its rest.
    fn pressed(&self) -> bool {
        self.buttons != 0
            || [self.left_trigger, self.right_trigger, self.left_x, self.left_y, self.right_x, self.right_y]
                .iter()
                .any(|v| v.abs() > 0.25)
    }
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct KeyState {
    pub(super) scan_code: u32,
    pub(super) code_point: u32,
    pub(super) virtual_key: u8,
    pub(super) dead_key: bool,
}

const _: () = assert!(size_of::<KeyState>() == 12 && size_of::<PadState>() == 28);

unsafe extern "C" {
    fn calvados_input_keys(held: *mut u8, buttons: *mut u32, dx16: *mut i64, dy16: *mut i64) -> i32;
    fn calvados_input_mouse_extra(wheel: *mut i32, norm_x: *mut f32, norm_y: *mut f32);
    fn calvados_input_set_cursor_locked(locked: i32);
    fn calvados_input_is_cursor_locked() -> i32;
    fn calvados_input_pad(slot: i32, out: *mut PadState) -> i32;
    fn calvados_input_pad_is_playstation() -> i32;
}

/// Active input device for live on-screen button prompts:
/// `0` = keyboard & mouse (`Style::KeyCaps`), `1` = Xbox pad (`None`), `2` = PlayStation pad (`Style::PlayStation`).
static LAST_DEVICE: AtomicU32 = AtomicU32::new(0);

/// Returns the prompt style matching the last input device used (live auto-switch).
pub fn active_prompt_style() -> Option<larp_game::prompts::Style> {
    match LAST_DEVICE.load(Ordering::Relaxed) {
        0 => Some(larp_game::prompts::Style::KeyCaps),
        2 => Some(larp_game::prompts::Style::PlayStation),
        _ => None,
    }
}

/// Prints `what` once per `bit` (`CALVADOS: input:` lines, to follow input end to end).
fn once(bit: u32, what: std::fmt::Arguments) {
    static SAID: AtomicU32 = AtomicU32::new(0);
    if SAID.fetch_or(bit, Ordering::Relaxed) & bit == 0 {
        eprintln!("calvados: input: {what}");
    }
}

/// A pad pressed something since the start: the keyboard is then only a keyboard.
static HOST_PAD_USED: AtomicBool = AtomicBool::new(false);

/// The host's input: GameController's pads and the title window's keys.
struct Source;

impl Source {
    fn pad(slot: usize) -> Option<PadState> {
        let mut pad = PadState::default();
        // SAFETY: room for one reading.
        let found = unsafe { calvados_input_pad(slot as i32, &mut pad) } != 0;
        if found {
            once(1 << 8, format_args!("a game controller is connected (GameController.framework)"));
            if pad.pressed() {
                once(1 << 9, format_args!("the game controller's first press: {pad:?}"));
            }
        }
        found.then_some(pad)
    }

    /// Keys, mouse buttons, mouse 1/16-point deltas, scroll wheel, and window focus.
    fn kbm() -> (Vec<KeyState>, u32, i64, i64, i32, bool) {
        let mut held = [0u8; 128];
        let (mut buttons, mut dx16, mut dy16) = (0u32, 0i64, 0i64);
        let (mut wheel, mut nx, mut ny) = (0i32, 0.5f32, 0.5f32);
        // SAFETY: room for 128 keys and the mouse's state.
        let key = unsafe { calvados_input_keys(held.as_mut_ptr(), &mut buttons, &mut dx16, &mut dy16) };
        unsafe { calvados_input_mouse_extra(&mut wheel, &mut nx, &mut ny) };
        if key != 0 {
            once(1 << 10, format_args!("the title's window has the keyboard & mouse"));
        }
        if held.iter().any(|&h| h != 0) {
            once(1 << 11, format_args!("first key held in the title's window (macOS key codes {:?})",
                held.iter().enumerate().filter(|&(_, &h)| h != 0).map(|(c, _)| c).collect::<Vec<_>>()));
        }
        let keys = held.iter()
            .enumerate()
            .filter(|&(_, &h)| h != 0)
            .filter_map(|(code, _)| windows_key(code as u8))
            .map(|(vk, scan)| KeyState { scan_code: extended_scan_code(vk, scan), virtual_key: vk, ..Default::default() })
            .collect();
        (keys, buttons, dx16, dy16, wheel, key != 0)
    }
}

/// A macOS key code's Windows virtual key and (set 1) scan code, for a US layout's keys.
fn windows_key(code: u8) -> Option<(u8, u32)> {
    Some(match code {
        0x00 => (b'A', 0x1E),
        0x01 => (b'S', 0x1F),
        0x02 => (b'D', 0x20),
        0x03 => (b'F', 0x21),
        0x04 => (b'H', 0x23),
        0x05 => (b'G', 0x22),
        0x06 => (b'Z', 0x2C),
        0x07 => (b'X', 0x2D),
        0x08 => (b'C', 0x2E),
        0x09 => (b'V', 0x2F),
        0x0B => (b'B', 0x30),
        0x0C => (b'Q', 0x10),
        0x0D => (b'W', 0x11),
        0x0E => (b'E', 0x12),
        0x0F => (b'R', 0x13),
        0x10 => (b'Y', 0x15),
        0x11 => (b'T', 0x14),
        0x12 => (b'1', 0x02),
        0x13 => (b'2', 0x03),
        0x14 => (b'3', 0x04),
        0x15 => (b'4', 0x05),
        0x16 => (b'6', 0x07),
        0x17 => (b'5', 0x06),
        0x18 => (0xBB, 0x0D), // =
        0x19 => (b'9', 0x0A),
        0x1A => (b'7', 0x08),
        0x1B => (0xBD, 0x0C), // -
        0x1C => (b'8', 0x09),
        0x1D => (b'0', 0x0B),
        0x1E => (0xDD, 0x1B), // ]
        0x1F => (b'O', 0x18),
        0x20 => (b'U', 0x16),
        0x21 => (0xDB, 0x1A), // [
        0x22 => (b'I', 0x17),
        0x23 => (b'P', 0x19),
        0x24 => (0x0D, 0x1C), // Return
        0x25 => (b'L', 0x26),
        0x26 => (b'J', 0x24),
        0x27 => (0xDE, 0x28), // '
        0x28 => (b'K', 0x25),
        0x29 => (0xBA, 0x27), // ;
        0x2A => (0xDC, 0x2B), // \
        0x2B => (0xBC, 0x33), // ,
        0x2C => (0xBF, 0x35), // /
        0x2D => (b'N', 0x31),
        0x2E => (b'M', 0x32),
        0x2F => (0xBE, 0x34), // .
        0x30 => (0x09, 0x0F), // Tab
        0x31 => (0x20, 0x39), // Space
        0x32 => (0xC0, 0x29), // `
        0x33 => (0x08, 0x0E), // Delete (Backspace)
        0x35 => (0x1B, 0x01), // Escape
        0x36 => (0x5C, 0x5C), // right Command: right Windows
        0x37 => (0x5B, 0x5B), // Command: left Windows
        0x38 => (0xA0, 0x2A), // Shift
        0x39 => (0x14, 0x3A), // Caps Lock
        0x3A => (0xA4, 0x38), // Option: left Alt
        0x3B => (0xA2, 0x1D), // Control
        0x3C => (0xA1, 0x36), // right Shift
        0x3D => (0xA5, 0x38), // right Option: right Alt
        0x3E => (0xA3, 0x1D), // right Control
        0x41 => (0x6E, 0x53), // keypad .
        0x43 => (0x6A, 0x37), // keypad *
        0x45 => (0x6B, 0x4E), // keypad +
        0x4B => (0x6F, 0x35), // keypad /
        0x4C => (0x0D, 0x1C), // keypad Enter
        0x4E => (0x6D, 0x4A), // keypad -
        0x52 => (0x60, 0x52),
        0x53 => (0x61, 0x4F),
        0x54 => (0x62, 0x50),
        0x55 => (0x63, 0x51),
        0x56 => (0x64, 0x4B),
        0x57 => (0x65, 0x4C),
        0x58 => (0x66, 0x4D),
        0x59 => (0x67, 0x47),
        0x5B => (0x68, 0x48),
        0x5C => (0x69, 0x49),
        0x60 => (0x74, 0x3F), // F5
        0x61 => (0x75, 0x40), // F6
        0x62 => (0x76, 0x41), // F7
        0x63 => (0x72, 0x3D), // F3
        0x64 => (0x77, 0x42), // F8
        0x65 => (0x78, 0x43), // F9
        0x67 => (0x7A, 0x57), // F11
        0x6D => (0x79, 0x44), // F10
        0x6F => (0x7B, 0x58), // F12
        0x72 => (0x2D, 0x52), // Help: Insert
        0x73 => (0x24, 0x47), // Home
        0x74 => (0x21, 0x49), // Page Up
        0x75 => (0x2E, 0x53), // Forward Delete: Delete
        0x76 => (0x73, 0x3E), // F4
        0x77 => (0x23, 0x4F), // End
        0x78 => (0x71, 0x3C), // F2
        0x79 => (0x22, 0x51), // Page Down
        0x7A => (0x70, 0x3B), // F1
        0x7B => (0x25, 0x4B), // Left
        0x7C => (0x27, 0x4D), // Right
        0x7D => (0x28, 0x50), // Down
        0x7E => (0x26, 0x48), // Up
        _ => return None,
    })
}

/// The `0xE000` extended-key scan-code prefix for navigation, arrow, keypad-divide,
/// Windows/Apps and right-side modifier keys (as larp's).
fn extended_scan_code(vk: u8, raw_scan: u32) -> u32 {
    if matches!(vk, 0x21..=0x28 | 0x2D | 0x2E | 0x5B..=0x5D | 0x6F | 0xA3 | 0xA5) {
        raw_scan | 0xE000
    } else {
        raw_scan
    }
}

fn fallback(keys: &[KeyState]) -> PadState {
    let on = |vk: u8| if keys.iter().any(|k| k.virtual_key == vk) { 1.0 } else { 0.0 };
    PadState {
        buttons: FALLBACK_BUTTONS.iter().filter(|(vk, _)| on(*vk) != 0.0).fold(0, |all, (_, bit)| all | bit),
        left_trigger: on(b'Z'),
        right_trigger: on(b'C'),
        left_x: on(b'D') - on(b'A'),
        left_y: on(b'W') - on(b'S'),
        right_x: on(b'L') - on(b'J'),
        right_y: on(b'I') - on(b'K'),
    }
}

/// The host's pads as one: every button held on any of them, each trigger its furthest
/// press, each stick the one pushed furthest.
fn merged(pads: &[Option<PadState>; PADS]) -> PadState {
    let reach = |x: f32, y: f32| x * x + y * y;
    let mut all = PadState::default();
    for pad in pads.iter().flatten() {
        all.buttons |= pad.buttons;
        all.left_trigger = all.left_trigger.max(pad.left_trigger);
        all.right_trigger = all.right_trigger.max(pad.right_trigger);
        if reach(pad.left_x, pad.left_y) > reach(all.left_x, all.left_y) {
            (all.left_x, all.left_y) = (pad.left_x, pad.left_y);
        }
        if reach(pad.right_x, pad.right_y) > reach(all.right_x, all.right_y) {
            (all.right_x, all.right_y) = (pad.right_x, pad.right_y);
        }
    }
    all
}

/// A pad with the keyboard's stand-in state on top: its buttons added, and a trigger or
/// stick the keys drive taking the keys' value while held.
fn with_keys(pad: PadState, keys: &PadState) -> PadState {
    let or = |pad: f32, key: f32| if key != 0.0 { key } else { pad };
    PadState {
        buttons: pad.buttons | keys.buttons,
        left_trigger: or(pad.left_trigger, keys.left_trigger),
        right_trigger: or(pad.right_trigger, keys.right_trigger),
        left_x: or(pad.left_x, keys.left_x),
        left_y: or(pad.left_y, keys.left_y),
        right_x: or(pad.right_x, keys.right_x),
        right_y: or(pad.right_y, keys.right_y),
    }
}

#[repr(C)]
struct Table<const N: usize>([*const (); N]);
// SAFETY: function addresses only.
unsafe impl<const N: usize> Sync for Table<N> {}

/// The input object; one per hub.
#[repr(C)]
pub struct Object {
    vtable: &'static Table<22>,
    hub: *const Hub,
}

#[repr(C)]
pub struct Device {
    vtable: &'static Table<21>,
    hub: *const Hub,
    index: usize,
    info: DeviceInfo,
}

/// What a device says about itself. The title reads `id` (+0x20); the rest follows the
/// public layout and is zero where we have nothing to say.
#[repr(C)]
#[derive(Default)]
#[allow(dead_code)] // read by title code
struct DeviceInfo {
    size: u32,
    vendor: u16,
    product: u16,
    revision: u16,
    interface: u8,
    collection: u8,
    usage: [u16; 2],
    versions: [u16; 8],
    id: [u8; 32],
    root_id: [u8; 32],
    family: i32,
    capabilities: u32,
    supported_input: u32,
    rumble_motors: u32,
    /// Counts and optional detail pointers.
    rest: [u64; 26],
}

const _: () = assert!(std::mem::offset_of!(DeviceInfo, id) == 0x20);

fn kind(index: usize) -> u32 {
    if index == KEYBOARD { KEYBOARD_KIND } else { GAMEPAD_KIND }
}

impl Device {
    fn new(index: usize) -> Device {
        let mut id = [0; 32];
        id[..4].copy_from_slice(b"larp");
        id[31] = index as u8 + 1;
        let info = DeviceInfo {
            size: size_of::<DeviceInfo>() as u32,
            id,
            root_id: id,
            supported_input: kind(index),
            // Low and high frequency (taken, not felt yet: no rumble on the Mac so far).
            rumble_motors: if index == PAD { 0x3 } else { 0 },
            ..Default::default()
        };
        Device { vtable: &DEVICE, hub: std::ptr::null(), index, info }
    }

    fn hub(&self) -> &'static Hub {
        // SAFETY: set by `Hub::new`; hubs are never freed.
        unsafe { &*self.hub }
    }
}

#[derive(PartialEq)]
enum Value {
    Pad(PadState),
    Keys(Vec<KeyState>),
}

#[repr(C)]
pub struct Reading {
    vtable: &'static Table<25>,
    refs: AtomicU32,
    device: *const Device,
    sequence: u64,
    timestamp: u64,
    value: Value,
}

impl Reading {
    fn kind(&self) -> u32 {
        match self.value {
            Value::Pad(_) => GAMEPAD_KIND,
            Value::Keys(_) => KEYBOARD_KIND,
        }
    }
}

/// A counted reference to a reading.
struct Ref(NonNull<Reading>);

// SAFETY: readings are immutable but for their atomic count.
unsafe impl Send for Ref {}

impl Ref {
    fn new(reading: Reading) -> Ref {
        Ref(NonNull::from(Box::leak(Box::new(reading))))
    }

    /// Another reference, for the title.
    fn share(&self) -> *const Reading {
        reading_add_ref(self.0.as_ptr());
        self.0.as_ptr()
    }
}

impl Deref for Ref {
    type Target = Reading;
    fn deref(&self) -> &Reading {
        // SAFETY: we hold a reference, so it is alive.
        unsafe { self.0.as_ref() }
    }
}

impl Drop for Ref {
    fn drop(&mut self) {
        reading_release(self.0.as_ptr());
    }
}

type DeviceCallback = extern "win64" fn(u64, *mut c_void, *const Device, u64, u32, u32);

#[derive(Clone, Copy)]
struct Registration {
    token: u64,
    /// One device's address, or 0 for any.
    device: usize,
    kind: u32,
    status: u32,
    context: usize,
    callback: DeviceCallback,
}

impl Registration {
    fn matches(&self, devices: &[Device; DEVICES], index: usize) -> bool {
        kind(index) & self.kind != 0 && (self.device == 0 || self.device == &devices[index] as *const Device as usize)
    }

    fn event(&self, device: usize, timestamp: u64, current: u32, previous: u32) -> Event {
        Event { registration: *self, device, timestamp, current, previous }
    }
}

struct Event {
    registration: Registration,
    device: usize,
    timestamp: u64,
    current: u32,
    previous: u32,
}

#[derive(Default)]
struct Slot {
    connected: bool,
    sequence: u64,
    history: VecDeque<Ref>,
}

struct State {
    slots: [Slot; DEVICES],
    callbacks: Vec<Registration>,
    /// Asynchronous enumerations, delivered by the next poll.
    pending: Vec<Event>,
    /// Device callbacks running now: token and thread.
    running: Vec<(u64, ThreadId)>,
}

pub struct Hub {
    object: Object,
    devices: [Device; DEVICES],
    state: Mutex<State>,
    /// A device callback returned.
    returned: Condvar,
}

fn lock<T: ?Sized>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

// SAFETY: the back pointers are set before the hub is shared and never change; what
// changes sits behind the mutex or is atomic.
unsafe impl Send for Hub {}
// SAFETY: as above.
unsafe impl Sync for Hub {}

static START: LazyLock<Instant> = LazyLock::new(Instant::now);

/// Microseconds, the clock of every timestamp we hand out.
fn now() -> u64 {
    START.elapsed().as_micros() as u64
}

impl Hub {
    fn new() -> &'static Hub {
        let hub = Box::into_raw(Box::new(Hub {
            object: Object { vtable: &INPUT, hub: std::ptr::null() },
            devices: std::array::from_fn(Device::new),
            state: Mutex::new(State {
                slots: Default::default(),
                callbacks: Vec::new(),
                pending: Vec::new(),
                running: Vec::new(),
            }),
            returned: Condvar::new(),
        }));
        // SAFETY: just allocated and never freed; nothing else sees it yet.
        unsafe {
            (*hub).object.hub = hub;
            for device in &mut (*hub).devices {
                device.hub = hub;
            }
            &*hub
        }
    }

    /// A hub over the Mac's input, polled from now on.
    fn start() -> &'static Hub {
        let hub = Hub::new();
        hub.poll();
        let _ = std::thread::Builder::new().name("gameinput: poll".into()).spawn(move || {
            // Device callbacks are title code.
            crate::thread::enter();
            loop {
                std::thread::sleep(POLL);
                hub.poll();
            }
        });
        hub
    }

    fn state(&self) -> MutexGuard<'_, State> {
        lock(&self.state)
    }

    /// Reads the host once; device callbacks run on the calling thread.
    fn poll(&self) {
        let pads: [_; PADS] = std::array::from_fn(Source::pad);
        let (keys, mouse_buttons, dx16, dy16, wheel, window_focused) = Source::kbm();
        let pad_pressed = pads.iter().flatten().any(PadState::pressed);
        if pad_pressed {
            let ps = unsafe { calvados_input_pad_is_playstation() } != 0;
            LAST_DEVICE.store(if ps { 2 } else { 1 }, Ordering::Relaxed);
            if !super::mnk::enabled() && !HOST_PAD_USED.swap(true, Ordering::Relaxed) {
                eprintln!("calvados: a game controller was used: the keyboard no longer stands in for one");
            }
        }
        let native_look = window_focused && crate::hooks::mouselook::native_look_active();
        let want_lock = super::mnk::enabled() && native_look && LAST_DEVICE.load(Ordering::Relaxed) == 0;
        unsafe { calvados_input_set_cursor_locked(i32::from(want_lock)) };
        let locked_now = want_lock && unsafe { calvados_input_is_cursor_locked() } != 0;
        if locked_now && (dx16 != 0 || dy16 != 0) {
            crate::hooks::mouselook::push_raw_delta16(dx16, dy16);
        } else if !locked_now {
            crate::hooks::mouselook::discard_raw();
        }
        let (mnk_pad, kbm_active) = if super::mnk::enabled() {
            super::mnk::poll_pad(&keys, mouse_buttons, if locked_now { dx16 } else { 0 }, if locked_now { dy16 } else { 0 }, wheel, locked_now)
        } else {
            let typed = if HOST_PAD_USED.load(Ordering::Relaxed) { PadState::default() } else { fallback(&keys) };
            (typed, !keys.is_empty())
        };
        if kbm_active && !pad_pressed {
            LAST_DEVICE.store(0, Ordering::Relaxed);
        }
        let events = self.state().poll(&self.devices, merged(&pads), mnk_pad, keys);
        self.deliver(events);
    }

    /// Runs callbacks, never under our lock: they call back into us. One unregistered
    /// since the event was taken does not run, and `UnregisterCallback` waits for one
    /// that runs.
    fn deliver(&self, events: Vec<Event>) {
        let me = std::thread::current().id();
        for e in events {
            let r = e.registration;
            {
                let mut state = self.state();
                if !state.callbacks.iter().any(|c| c.token == r.token) {
                    continue;
                }
                state.running.push((r.token, me));
            }
            (r.callback)(r.token, r.context as *mut c_void, &self.devices[e.device], e.timestamp, e.current, e.previous);
            let mut state = self.state();
            if let Some(i) = state.running.iter().position(|&x| x == (r.token, me)) {
                state.running.swap_remove(i);
            }
            self.returned.notify_all();
        }
    }

    fn index(&self, device: *const Device) -> Option<usize> {
        self.devices.iter().position(|d| std::ptr::eq(d, device))
    }
}

impl State {
    /// A poll's state for the two devices: `pad` the host's pads joined, `mnk_pad` the
    /// mouse & keyboard stand-in pad, and `keys` the raw keyboard keys.
    fn poll(&mut self, devices: &[Device; DEVICES], pad: PadState, mnk_pad: PadState, keys: Vec<KeyState>) -> Vec<Event> {
        let now = now();
        let mut events = std::mem::take(&mut self.pending);
        // As larp: while larp-gpu holds the title at its menu until its pipelines are made
        // (the "Compiling pipelines" banner), it gets no presses, so a press cannot start
        // the world before them.
        let holding = larp_gpu::pipeline::holding_input();
        if holding && (pad.pressed() || mnk_pad.pressed() || !keys.is_empty()) {
            once(64, format_args!("presses held back while pipelines compile (as larp); press again when the banner is gone"));
        }
        let (pad, mnk_pad, keys) = if holding {
            (PadState::default(), PadState::default(), Vec::new())
        } else {
            (pad, mnk_pad, keys)
        };
        self.update(devices, PAD, Value::Pad(with_keys(pad, &mnk_pad)), now, &mut events);
        self.update(devices, KEYBOARD, Value::Keys(keys), now, &mut events);
        events
    }

    /// Records a device's state: a reading when it changed, callbacks when the device
    /// came.
    fn update(&mut self, devices: &[Device; DEVICES], index: usize, value: Value, now: u64, events: &mut Vec<Event>) {
        let slot = &mut self.slots[index];
        let was = slot.connected;
        slot.connected = true;
        if !was || slot.history.back().is_none_or(|r| r.value != value) {
            slot.sequence += 1;
            if slot.history.len() == HISTORY {
                slot.history.pop_front();
            }
            slot.history.push_back(Ref::new(Reading {
                vtable: &READING,
                refs: AtomicU32::new(1),
                device: &devices[index],
                sequence: slot.sequence,
                timestamp: now,
                value,
            }));
        }
        if !was {
            tracing::debug!(device = index, "input device connected");
            events.extend(
                self.callbacks
                    .iter()
                    .filter(|r| r.matches(devices, index) && r.status & STATUS_CONNECTED != 0)
                    .map(|r| r.event(index, now, STATUS_CONNECTED, 0)),
            );
        }
    }
}

static HUB: LazyLock<&'static Hub> = LazyLock::new(Hub::start);

type This = *const Object;
type Out = *mut *const c_void;

/// `GameInputCreate` (GameInput.dll ordinal 1): the input object, static and shared.
extern "win64" fn GameInputCreate(out: *mut This) -> HRESULT {
    if out.is_null() {
        return E_INVALIDARG;
    }
    once(1, format_args!("the title made its GameInput object"));
    // SAFETY: checked non-null; the title passes room for a pointer.
    unsafe { out.write_unaligned(&HUB.object) };
    S_OK
}

fn hub(this: This) -> &'static Hub {
    // SAFETY: `this` is a hub's object; hubs are never freed.
    unsafe { &*(*this).hub }
}

/// Clears a COM out pointer and returns `hr`.
fn fail(out: Out, hr: HRESULT) -> HRESULT {
    if !out.is_null() {
        // SAFETY: checked non-null; the title passes room for a pointer.
        unsafe { out.write_unaligned(std::ptr::null()) };
    }
    hr
}

/// Gives the title a reference to `reading`, or fails as with none.
fn hand(out: Out, reading: Option<&Ref>) -> HRESULT {
    match reading {
        _ if out.is_null() => E_INVALIDARG,
        Some(reading) => {
            // SAFETY: checked non-null; the title passes room for a pointer.
            unsafe { out.write_unaligned(reading.share().cast()) };
            S_OK
        }
        None => fail(out, READING_NOT_FOUND),
    }
}

extern "win64" fn no_interface(_: *const c_void, _iid: *const c_void, out: Out) -> HRESULT {
    fail(out, E_NOINTERFACE)
}
/// The input object and devices live as long as the process.
extern "win64" fn add_ref(_: *const c_void) -> u32 {
    1
}

extern "win64" fn timestamp(_: This) -> u64 {
    now()
}

extern "win64" fn current_reading(this: This, kind: u32, device: *const Device, out: Out) -> HRESULT {
    once(2, format_args!("the title reads input (GetCurrentReading, kind {kind:#x})"));
    let hub = hub(this);
    let state = hub.state();
    let newest = |i: usize| state.slots[i].history.back().filter(|r| r.kind() & kind != 0);
    let found = if device.is_null() {
        (0..DEVICES).filter(|&i| state.slots[i].connected).filter_map(newest).max_by_key(|r| r.timestamp)
    } else {
        match hub.index(device) {
            None => return fail(out, E_INVALIDARG),
            Some(i) if !state.slots[i].connected => return fail(out, DEVICE_DISCONNECTED),
            Some(i) => newest(i),
        }
    };
    hand(out, found)
}

/// The reading after (`forward`) or before `reference` on its device.
fn relative(this: This, reference: *const Reading, kind: u32, device: *const Device, out: Out, forward: bool) -> HRESULT {
    if reference.is_null() {
        return fail(out, E_INVALIDARG);
    }
    let hub = hub(this);
    // SAFETY: a reading we handed out and the title still holds.
    let reference = unsafe { &*reference };
    // shortcut: with no device given only the reference's device is walked (as larp).
    let Some(index) = hub.index(reference.device) else {
        return fail(out, E_INVALIDARG);
    };
    if !device.is_null() && !std::ptr::eq(device, reference.device) {
        return fail(out, E_INVALIDARG);
    }
    let state = hub.state();
    let history = &state.slots[index].history;
    if history.front().is_none_or(|oldest| reference.sequence < oldest.sequence) {
        return fail(out, REFERENCE_TOO_OLD);
    }
    let wanted = |r: &&Ref| r.kind() & kind != 0;
    let found = if forward {
        history.iter().filter(|r| r.sequence > reference.sequence).find(wanted)
    } else {
        history.iter().rev().filter(|r| r.sequence < reference.sequence).find(wanted)
    };
    hand(out, found)
}
extern "win64" fn next_reading(this: This, reference: *const Reading, kind: u32, device: *const Device, out: Out) -> HRESULT {
    relative(this, reference, kind, device, out, true)
}
extern "win64" fn previous_reading(this: This, reference: *const Reading, kind: u32, device: *const Device, out: Out) -> HRESULT {
    relative(this, reference, kind, device, out, false)
}
/// The device's reading at `time`, among those still kept.
extern "win64" fn temporal_reading(this: This, time: u64, device: *const Device, out: Out) -> HRESULT {
    let hub = hub(this);
    let Some(index) = hub.index(device) else {
        return fail(out, E_INVALIDARG);
    };
    let state = hub.state();
    let found = state.slots[index].history.iter().rev().find(|r| r.timestamp <= time);
    hand(out, found)
}

static NEXT_TOKEN: AtomicU64 = AtomicU64::new(1);

fn token(out: *mut u64) -> HRESULT {
    if !out.is_null() {
        // SAFETY: checked non-null.
        unsafe { out.write_unaligned(NEXT_TOKEN.fetch_add(1, Ordering::Relaxed)) };
    }
    S_OK
}

// shortcut: reading callbacks never run; the title registers none (it polls).
extern "win64" fn register_reading(
    _: This,
    _device: *const c_void,
    _kind: u32,
    _threshold: f32,
    _context: *mut c_void,
    _callback: *const c_void,
    out: *mut u64,
) -> HRESULT {
    tracing::warn!("input: reading callbacks are never called");
    token(out)
}

/// Device callbacks run on our poll thread when a device comes. Enumeration reports the
/// devices already there: blocking on the caller's thread before we return (the title
/// registers holding a lock its callback takes again), asynchronous on the next poll.
#[allow(clippy::too_many_arguments)]
extern "win64" fn register_device(
    this: This,
    device: *const Device,
    kind: u32,
    status: u32,
    enumeration: u32,
    context: *mut c_void,
    callback: Option<DeviceCallback>,
    out: *mut u64,
) -> HRESULT {
    let Some(callback) = callback else {
        return E_INVALIDARG;
    };
    once(4, format_args!("the title asks to hear of devices (kind {kind:#x}, enumeration {enumeration})"));
    let hub = hub(this);
    let registration = Registration {
        token: NEXT_TOKEN.fetch_add(1, Ordering::Relaxed),
        device: device as usize,
        kind,
        status,
        context: context as usize,
        callback,
    };
    let mut found = Vec::new();
    {
        let mut state = hub.state();
        if enumeration != 0 && status & STATUS_CONNECTED != 0 {
            let now = now();
            found = (0..DEVICES)
                .filter(|&i| state.slots[i].connected && registration.matches(&hub.devices, i))
                .map(|i| registration.event(i, now, STATUS_CONNECTED, 0))
                .collect();
        }
        state.callbacks.push(registration);
        if enumeration == ASYNC_ENUMERATION {
            state.pending.append(&mut found);
        }
    }
    if !out.is_null() {
        // SAFETY: checked non-null.
        unsafe { out.write_unaligned(registration.token) };
    }
    hub.deliver(found);
    S_OK
}
/// Guide button and keyboard layout callbacks: neither ever changes here.
extern "win64" fn register_other(_: This, _device: *const c_void, _context: *mut c_void, _callback: *const c_void, out: *mut u64) -> HRESULT {
    token(out)
}

fn forget(this: This, token: u64) {
    let mut state = hub(this).state();
    state.callbacks.retain(|r| r.token != token);
    state.pending.retain(|e| e.registration.token != token);
}
extern "win64" fn stop_callback(this: This, token: u64) {
    forget(this, token);
}
/// Stops the callback, then waits up to `timeout` µs for a call of it that is running;
/// false on time-out, or from inside that callback, as documented.
extern "win64" fn unregister_callback(this: This, token: u64, timeout: u64) -> bool {
    forget(this, token);
    let hub = hub(this);
    let me = std::thread::current().id();
    let deadline = Instant::now().checked_add(Duration::from_micros(timeout));
    let mut state = hub.state();
    loop {
        let running = state.running.iter().filter(|r| r.0 == token);
        if running.clone().any(|r| r.1 == me) {
            return false;
        }
        if running.count() == 0 {
            return true;
        }
        state = match deadline {
            None => hub.returned.wait(state).unwrap_or_else(PoisonError::into_inner),
            Some(deadline) => {
                let Some(left) = deadline.checked_duration_since(Instant::now()) else {
                    return false;
                };
                hub.returned.wait_timeout(state, left).unwrap_or_else(PoisonError::into_inner).0
            }
        };
    }
}

extern "win64" fn create_dispatcher(_: This, out: Out) -> HRESULT {
    fail(out, E_NOTIMPL)
}
extern "win64" fn create_aggregate(_: This, _kind: u32, out: Out) -> HRESULT {
    fail(out, E_NOTIMPL)
}
extern "win64" fn find_by_id(this: This, id: *const [u8; 32], out: Out) -> HRESULT {
    if id.is_null() || out.is_null() {
        return fail(out, E_INVALIDARG);
    }
    // SAFETY: checked non-null; the title passes a device id.
    let id = unsafe { &*id };
    match hub(this).devices.iter().find(|d| d.info.id == *id) {
        Some(device) => {
            // SAFETY: checked non-null.
            unsafe { out.write_unaligned((device as *const Device).cast()) };
            S_OK
        }
        None => fail(out, DEVICE_NOT_FOUND),
    }
}
/// Lookup by object, platform handle or platform string: our devices have none.
extern "win64" fn find_device(_: This, _value: *const c_void, out: Out) -> HRESULT {
    fail(out, DEVICE_NOT_FOUND)
}
extern "win64" fn enable_oem_device(_: This, _vendor: u16, _product: u16, _interface: u8, _collection: u8) -> HRESULT {
    S_OK
}
extern "win64" fn set_focus_policy(_: This, _policy: u32) {}

static INPUT: Table<22> = Table([
    no_interface as *const (),        // 0x00
    add_ref as *const (),             // 0x08 AddRef
    add_ref as *const (),             // 0x10 Release
    timestamp as *const (),           // 0x18
    current_reading as *const (),     // 0x20
    next_reading as *const (),        // 0x28
    previous_reading as *const (),    // 0x30
    temporal_reading as *const (),    // 0x38
    register_reading as *const (),    // 0x40
    register_device as *const (),     // 0x48
    register_other as *const (),      // 0x50 guide button
    register_other as *const (),      // 0x58 keyboard layout
    stop_callback as *const (),       // 0x60
    unregister_callback as *const (), // 0x68
    create_dispatcher as *const (),   // 0x70
    create_aggregate as *const (),    // 0x78
    find_by_id as *const (),          // 0x80
    find_device as *const (),         // 0x88 by object
    find_device as *const (),         // 0x90 by platform handle
    find_device as *const (),         // 0x98 by platform string
    enable_oem_device as *const (),   // 0xa0
    set_focus_policy as *const (),    // 0xa8
]);

extern "win64" fn device_info(this: *const Device) -> *const DeviceInfo {
    // SAFETY: one of our devices.
    unsafe { &(*this).info }
}
extern "win64" fn device_status(this: *const Device) -> u32 {
    // SAFETY: one of our devices.
    let device = unsafe { &*this };
    if device.hub().state().slots[device.index].connected { STATUS_CONNECTED } else { 0 }
}
unsafe extern "C" {
    fn calvados_input_set_rumble(low: f32, high: f32);
}

static VIBRATION_ENABLED: AtomicBool = AtomicBool::new(true);
static VIBRATION_INTENSITY_BITS: AtomicU32 = AtomicU32::new(0x3F80_0000); // 1.0f32

pub fn set_vibration_enabled(on: bool) {
    VIBRATION_ENABLED.store(on, Ordering::Relaxed);
    if !on {
        // SAFETY: safe C entry point in `appkit.m`.
        unsafe { calvados_input_set_rumble(0.0, 0.0) };
    }
}

pub fn vibration_enabled() -> bool {
    VIBRATION_ENABLED.load(Ordering::Relaxed)
}

pub fn set_vibration_intensity(intensity: f32) {
    let v = if intensity.is_finite() { intensity.clamp(0.0, 1.0) } else { 1.0 };
    VIBRATION_INTENSITY_BITS.store(v.to_bits(), Ordering::Relaxed);
}

pub fn vibration_intensity() -> f32 {
    f32::from_bits(VIBRATION_INTENSITY_BITS.load(Ordering::Relaxed))
}

/// Fires a short test rumble pulse on any connected controller (from the Control Center).
pub fn test_rumble() {
    let scale = if vibration_enabled() { vibration_intensity() } else { 0.0 };
    if scale <= 0.0 {
        return;
    }
    // SAFETY: safe C entry point in `appkit.m`.
    unsafe { calvados_input_set_rumble(0.65 * scale, 0.50 * scale) };
    let _ = std::thread::Builder::new().name("calvados: rumble-test".into()).spawn(|| {
        std::thread::sleep(Duration::from_millis(220));
        // SAFETY: safe C entry point in `appkit.m`.
        unsafe { calvados_input_set_rumble(0.0, 0.0) };
    });
}

extern "win64" fn set_rumble(_: *const Device, params: *const [f32; 4]) {
    if params.is_null() || !VIBRATION_ENABLED.load(Ordering::Relaxed) {
        // SAFETY: safe C entry point in `appkit.m`.
        unsafe { calvados_input_set_rumble(0.0, 0.0) };
        return;
    }
    // SAFETY: GameInput passes `const GameInputRumbleParams*` (4 floats: low, high, leftTrigger, rightTrigger).
    let p = unsafe { *params };
    let scale = f32::from_bits(VIBRATION_INTENSITY_BITS.load(Ordering::Relaxed));
    let low = (p[0].max(p[2] * 0.5) * scale).clamp(0.0, 1.0);
    let high = (p[1].max(p[3] * 0.5) * scale).clamp(0.0, 1.0);
    // SAFETY: safe C entry point in `appkit.m`.
    unsafe { calvados_input_set_rumble(low, high) };
}
extern "win64" fn unsupported(_: *const c_void) -> HRESULT {
    E_NOTIMPL
}

static DEVICE: Table<21> = Table([
    no_interface as *const (), // 0x00
    add_ref as *const (),      // 0x08 AddRef
    add_ref as *const (),      // 0x10 Release
    device_info as *const (),  // 0x18
    device_status as *const (), // 0x20
    unsupported as *const (),  // 0x28 battery
    unsupported as *const (),  // 0x30 force feedback
    unsupported as *const (),  // 0x38
    unsupported as *const (),  // 0x40
    unsupported as *const (),  // 0x48 haptics
    set_rumble as *const (),   // 0x50
    unsupported as *const (),  // 0x58 input synchronization
    unsupported as *const (),  // 0x60
    unsupported as *const (),  // 0x68 power off
    unsupported as *const (),  // 0x70 raw device access
    unsupported as *const (),  // 0x78
    unsupported as *const (),  // 0x80
    unsupported as *const (),  // 0x88
    unsupported as *const (),  // 0x90
    unsupported as *const (),  // 0x98
    unsupported as *const (),  // 0xa0
]);

fn reading<'a>(this: *const Reading) -> &'a Reading {
    // SAFETY: a reading we handed out and the title still holds.
    unsafe { &*this }
}
extern "win64" fn reading_add_ref(this: *const Reading) -> u32 {
    reading(this).refs.fetch_add(1, Ordering::Relaxed) + 1
}
extern "win64" fn reading_release(this: *const Reading) -> u32 {
    let left = reading(this).refs.fetch_sub(1, Ordering::AcqRel) - 1;
    if left == 0 {
        // SAFETY: the last reference is gone; `Ref::new` boxed it.
        drop(unsafe { Box::from_raw(this.cast_mut()) });
    }
    left
}
extern "win64" fn input_kind(this: *const Reading) -> u32 {
    reading(this).kind()
}
extern "win64" fn sequence_number(this: *const Reading, kind: u32) -> u64 {
    let reading = reading(this);
    if reading.kind() & kind != 0 { reading.sequence } else { 0 }
}
extern "win64" fn reading_timestamp(this: *const Reading) -> u64 {
    reading(this).timestamp
}
extern "win64" fn reading_device(this: *const Reading, out: *mut *const Device) {
    if !out.is_null() {
        // SAFETY: checked non-null; devices need no reference.
        unsafe { out.write_unaligned(reading(this).device) };
    }
}
extern "win64" fn key_count(this: *const Reading) -> u32 {
    match &reading(this).value {
        Value::Keys(keys) => keys.len() as u32,
        Value::Pad(_) => 0,
    }
}
extern "win64" fn key_state(this: *const Reading, count: u32, out: *mut KeyState) -> u32 {
    let Value::Keys(keys) = &reading(this).value else {
        return 0;
    };
    if !keys.is_empty() {
        once(32, format_args!("the title read held keys"));
    }
    if out.is_null() {
        return 0;
    }
    let n = keys.len().min(count as usize);
    // SAFETY: the title passes room for `count` keys.
    unsafe { std::ptr::copy_nonoverlapping(keys.as_ptr(), out, n) };
    n as u32
}
extern "win64" fn gamepad_state(this: *const Reading, out: *mut PadState) -> bool {
    match &reading(this).value {
        Value::Pad(state) if !out.is_null() => {
            if state.pressed() {
                once(16, format_args!("the title read a press: {state:?}"));
            }
            // SAFETY: checked non-null.
            unsafe { out.write_unaligned(*state) };
            true
        }
        _ => false,
    }
}
/// Kinds our devices do not have: no count, no state.
extern "win64" fn nothing(_: *const c_void) -> usize {
    0
}

static READING: Table<25> = Table([
    no_interface as *const (),      // 0x00
    reading_add_ref as *const (),   // 0x08
    reading_release as *const (),   // 0x10
    input_kind as *const (),        // 0x18
    sequence_number as *const (),   // 0x20
    reading_timestamp as *const (), // 0x28
    reading_device as *const (),    // 0x30
    nothing as *const (),           // 0x38 raw report
    nothing as *const (),           // 0x40 controller axes, buttons, switches
    nothing as *const (),           // 0x48
    nothing as *const (),           // 0x50
    nothing as *const (),           // 0x58
    nothing as *const (),           // 0x60
    nothing as *const (),           // 0x68
    key_count as *const (),         // 0x70
    key_state as *const (),         // 0x78
    nothing as *const (),           // 0x80 mouse
    nothing as *const (),           // 0x88 touch
    nothing as *const (),           // 0x90
    nothing as *const (),           // 0x98 motion
    nothing as *const (),           // 0xa0 arcade stick
    nothing as *const (),           // 0xa8 flight stick
    gamepad_state as *const (),     // 0xb0
    nothing as *const (),           // 0xb8 racing wheel
    nothing as *const (),           // 0xc0 UI navigation
]);

#[cfg(test)]
mod tests {
    use super::*;

    fn key(vk: u8) -> KeyState {
        KeyState { virtual_key: vk, ..Default::default() }
    }

    #[test]
    fn keyboard_stands_in_for_the_pad() {
        let pad = fallback(&[key(0x0D), key(b'W'), key(b'D'), key(b'C')]);
        assert_eq!(pad.buttons, A);
        assert_eq!((pad.left_x, pad.left_y, pad.right_trigger), (1.0, 1.0, 1.0));
        assert_eq!(fallback(&[]), PadState::default());
    }

    #[test]
    fn mac_keys_map_to_windows_keys() {
        assert_eq!(windows_key(0x24), Some((0x0D, 0x1C))); // Return: Enter
        assert_eq!(windows_key(0x0D), Some((b'W', 0x11)));
        assert_eq!(windows_key(0x7E).map(|(vk, s)| extended_scan_code(vk, s)), Some(0xE048)); // Up
        assert_eq!(windows_key(0x7F), None);
    }

    #[test]
    fn pads_join_and_keys_go_on_top() {
        let a = PadState { buttons: A, left_x: 0.2, ..Default::default() };
        let b = PadState { buttons: B, left_x: -0.9, right_trigger: 0.5, ..Default::default() };
        let all = merged(&[Some(a), None, Some(b), None]);
        assert_eq!(all.buttons, A | B);
        assert_eq!((all.left_x, all.right_trigger), (-0.9, 0.5));
        let keys = PadState { buttons: Y, left_x: 1.0, ..Default::default() };
        let on = with_keys(all, &keys);
        assert_eq!((on.buttons, on.left_x, on.right_trigger), (A | B | Y, 1.0, 0.5));
    }
}
