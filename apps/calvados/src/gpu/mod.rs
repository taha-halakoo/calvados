//! The title's windows (AppKit, `appkit.m`) and its GPU: Apple's D3DMetal running in this
//! process ([`d3dmetal`]).

pub mod convert_check;
pub mod d3dmetal;
pub mod overlay;
pub mod autotune;
pub mod platform;
pub mod settings_ui;

use std::ffi::{CString, c_char, c_void};
use std::sync::Mutex;

/// What the title's windows are called (the title's own name for them is logged).
pub const WINDOW_TITLE: &str = "Calvados";

unsafe extern "C" {
    fn calvados_app_init(on_close: extern "C" fn());
    fn calvados_app_run();
    fn calvados_window_create(title: *const c_char, width: i32, height: i32) -> *mut c_void;
    fn calvados_window_view(w: *mut c_void) -> *mut c_void;
    fn calvados_window_show(w: *mut c_void, show: i32) -> i32;
    fn calvados_window_layer(w: *mut c_void) -> *mut c_void;
    fn calvados_layer_configure(layer: *mut c_void, format: usize, width: f64, height: f64);
    fn calvados_layer_size(layer: *mut c_void, width: *mut f64, height: *mut f64);
    fn calvados_layer_next_drawable(layer: *mut c_void) -> *mut c_void;
    fn calvados_main_display(width: *mut u32, height: *mut u32, hz: *mut u32);
    fn calvados_gpu_name(out: *mut c_char, size: usize);
    fn calvados_display_set_vsync(on: i32);
    fn calvados_display_get_vsync() -> i32;
    fn calvados_display_set_max_drawables(count: u32);
    fn calvados_display_get_max_drawables() -> u32;
    fn calvados_display_set_fullscreen(on: i32);
    fn calvados_display_is_fullscreen() -> i32;
    fn calvados_display_set_scaling_mode(mode: u32);
    fn calvados_display_get_scaling_mode() -> u32;
    fn calvados_display_set_target(target_index: u32);
    fn calvados_display_count() -> u32;
    fn calvados_display_info(
        index: u32,
        width: *mut u32,
        height: *mut u32,
        hz: *mut u32,
        is_main: *mut i32,
        name_out: *mut c_char,
        name_cap: usize,
    ) -> i32;
    fn calvados_overlay_set_state(visible: i32, mode: u32, corner: u32);
    fn calvados_overlay_get_state(visible: *mut i32, mode: *mut u32, corner: *mut u32);
}

pub fn set_vsync(on: bool) {
    // SAFETY: dispatches safely to main thread in `appkit.m`.
    unsafe { calvados_display_set_vsync(i32::from(on)) };
}

pub fn get_vsync() -> bool {
    // SAFETY: safe getter in `appkit.m`.
    unsafe { calvados_display_get_vsync() != 0 }
}

pub fn set_max_drawables(count: u32) {
    // SAFETY: dispatches safely to main thread in `appkit.m`.
    unsafe { calvados_display_set_max_drawables(count) };
}

pub fn get_max_drawables() -> u32 {
    // SAFETY: safe getter in `appkit.m`.
    unsafe { calvados_display_get_max_drawables() }
}

pub fn set_fullscreen(on: bool) {
    // SAFETY: dispatches safely to main thread in `appkit.m`.
    unsafe { calvados_display_set_fullscreen(i32::from(on)) };
}

pub fn is_fullscreen() -> bool {
    // SAFETY: safe getter in `appkit.m`.
    unsafe { calvados_display_is_fullscreen() != 0 }
}

/// Live window scaling mode: `0` = Aspect Fit (no stretch), `1` = Fill / Crop, `2` = Stretch.
pub fn set_scaling_mode(mode: u32) {
    // SAFETY: dispatches safely to main thread in `appkit.m`.
    unsafe { calvados_display_set_scaling_mode(mode.min(2)) };
}

pub fn get_scaling_mode() -> u32 {
    // SAFETY: atomic load in `appkit.m`.
    unsafe { calvados_display_get_scaling_mode() }
}

/// Selects target monitor (`0` = Primary/Main display, `1..=N` = 1-based macOS display index).
pub fn set_target_display(index: u32) {
    // SAFETY: atomic store + optional main-thread move in `appkit.m`.
    unsafe { calvados_display_set_target(index) };
}

pub fn display_count() -> u32 {
    // SAFETY: CoreGraphics online display count in `appkit.m`.
    unsafe { calvados_display_count() }
}

/// Returns `(width, height, hz, is_main, name)` for 0-based online display `index`.
pub fn display_info(index: u32) -> Option<(u32, u32, u32, bool, String)> {
    let (mut w, mut h, mut hz, mut main) = (0, 0, 0, 0);
    let mut buf = [0 as c_char; 96];
    // SAFETY: valid out pointers and buffer of stated size.
    let ok = unsafe { calvados_display_info(index, &mut w, &mut h, &mut hz, &mut main, buf.as_mut_ptr(), buf.len()) };
    if ok == 0 {
        return None;
    }
    // SAFETY: NUL-terminated by `calvados_display_info`.
    let name = unsafe { std::ffi::CStr::from_ptr(buf.as_ptr()) }.to_string_lossy().into_owned();
    Some((w, h, hz, main != 0, name))
}

/// Friendly aspect-ratio tag for UI & logs (e.g. `"21:9"`, `"16:10"`, `"16:9"`, `"32:9"`).
pub fn aspect_label(w: u32, h: u32) -> &'static str {
    if w == 0 || h == 0 {
        return "?";
    }
    let a = f64::from(w) / f64::from(h);
    if a >= 3.2 {
        "32:9"
    } else if a >= 2.15 {
        "21:9"
    } else if a >= 1.70 {
        "16:9"
    } else if a >= 1.52 {
        "16:10"
    } else if a >= 1.44 {
        "3:2"
    } else if a >= 1.28 {
        "4:3"
    } else {
        "custom"
    }
}

pub fn set_overlay_state(visible: bool, mode: u32, corner: u32) {
    // SAFETY: dispatches safely to main thread in `overlay.m`.
    unsafe { calvados_overlay_set_state(i32::from(visible), mode, corner) };
}

pub fn get_overlay_state() -> (bool, u32, u32) {
    let (mut v, mut m, mut c) = (1, 0, 0);
    // SAFETY: three valid out pointers.
    unsafe { calvados_overlay_get_state(&mut v, &mut m, &mut c) };
    (v != 0, m, c)
}

/// A window of the title: its handle (the title's HWND) and the AppKit objects behind it.
#[derive(Clone, Copy)]
pub struct Window {
    pub hwnd: usize,
    pub view: usize,
    pub layer: usize,
    /// The AppKit window (`calvados_window_create`'s).
    pub native: usize,
}

static WINDOWS: Mutex<Vec<Window>> = Mutex::new(Vec::new());
static CLOSE_HOOK: Mutex<Option<fn()>> = Mutex::new(None);

/// Asks the title to close its window (`WM_CLOSE` to its window procedure): true if one
/// will hear it (`crate::host::misc::close_requested`).
static CLOSE_REQUEST: Mutex<Option<fn() -> bool>> = Mutex::new(None);

/// Sets what a close of the title's window asks of the title first.
pub fn on_close_request(f: fn() -> bool) {
    *CLOSE_REQUEST.lock().unwrap_or_else(|e| e.into_inner()) = Some(f);
}

fn close_now() -> ! {
    let hook = *CLOSE_HOOK.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(f) = hook {
        f();
    }
    std::process::exit(0);
}

extern "C" fn window_closed() {
    let request = *CLOSE_REQUEST.lock().unwrap_or_else(|e| e.into_inner());
    if request.is_some_and(|f| f()) {
        // As on Windows: the title hears `WM_CLOSE`; a title that does not end the process
        // itself (a console title often does not) is ended after three seconds.
        let _ = std::thread::Builder::new().name("calvados: close".into()).spawn(|| {
            std::thread::sleep(std::time::Duration::from_secs(3));
            close_now()
        });
        return;
    }
    close_now()
}

/// Shows or hides the window for `hwnd`; whether it was visible.
pub fn show_window(hwnd: usize, show: bool) -> bool {
    let Some(w) = window(hwnd) else { return false };
    // SAFETY: a window `create_window` made.
    unsafe { calvados_window_show(w.native as *mut c_void, i32::from(show)) != 0 }
}

/// Main thread, before the title starts. `on_close` runs when the user closes a title window.
pub fn init(on_close: fn()) {
    *CLOSE_HOOK.lock().unwrap_or_else(|e| e.into_inner()) = Some(on_close);
    // SAFETY: called once, on the main thread.
    unsafe { calvados_app_init(window_closed) };
}

/// Main thread: AppKit's loop, for the rest of the process.
pub fn run() -> ! {
    // SAFETY: on the main thread, after `init`.
    unsafe { calvados_app_run() };
    std::process::exit(0)
}

/// Opens a window for the title's `hwnd`; `width` x `height` is its render size.
pub fn create_window(hwnd: usize, width: i32, height: i32) -> Window {
    let title = CString::new(WINDOW_TITLE).expect("no NUL");
    // SAFETY: a NUL-terminated title; AppKit work happens on the main thread.
    let w = unsafe { calvados_window_create(title.as_ptr(), width, height) };
    // SAFETY: `w` is the window just made.
    let win = unsafe {
        Window { hwnd, view: calvados_window_view(w) as usize, layer: calvados_window_layer(w) as usize, native: w as usize }
    };
    WINDOWS.lock().unwrap_or_else(|e| e.into_inner()).push(win);
    let s = crate::settings::snapshot();
    set_vsync(s.vsync);
    set_max_drawables(s.max_drawables);
    set_scaling_mode(s.scaling_mode);
    set_overlay_state(s.overlay_visible, s.overlay_mode, s.overlay_corner);
    win
}

/// The window for `hwnd` (or the first one, for a handle we did not make).
pub fn window(hwnd: usize) -> Option<Window> {
    let ws = WINDOWS.lock().unwrap_or_else(|e| e.into_inner());
    ws.iter().find(|w| w.hwnd == hwnd).or(ws.first()).copied()
}

/// Sets a layer's pixel format (MTLPixelFormat, 0 keeps it) and drawable size (0 keeps it).
pub fn configure_layer(layer: usize, format: usize, width: u32, height: u32) {
    // SAFETY: a layer from `create_window`.
    unsafe { calvados_layer_configure(layer as *mut c_void, format, f64::from(width), f64::from(height)) };
}

/// A layer's drawable size.
pub fn layer_size(layer: usize) -> (u32, u32) {
    let (mut w, mut h) = (0.0, 0.0);
    // SAFETY: a layer from `create_window`; two out values.
    unsafe { calvados_layer_size(layer as *mut c_void, &mut w, &mut h) };
    (w as u32, h as u32)
}

/// The layer's next drawable (+0), or null.
pub fn next_drawable(layer: usize) -> *mut c_void {
    // SAFETY: a layer from `create_window`.
    unsafe { calvados_layer_next_drawable(layer as *mut c_void) }
}

/// Computes the automatic output resolution for a display of `(dw, dh)` pixels while
/// strictly preserving the monitor's native aspect ratio across ALL monitor classes
/// (16:9, 16:10 MacBook Retina, 3:2, 4:3, 21:9 ultrawide, 32:9 super-ultrawide, 5K/6K).
///
/// - When `any_aspect` is false (`CALVADOS_ULTRAWIDE=0`), selects the largest stock 16:9
///   `TITLE_SIZES` mode that fits `(dw, dh)` (and `kCAGravityResizeAspect` displays it with
///   black bars instead of stretching).
/// - When `any_aspect` is true (default), preserves `(dw, dh)`'s exact aspect ratio:
///   - Stock 16:9 monitors (`aspect` within 1% of 16:9) cap cleanly at 3840x2160 (4K) so
///     5K/6K Retina displays (5120x2880, 6016x3384) don't waste GPU memory beyond 4K.
///   - Non-16:9 monitors (16:10, 3:2, 4:3, 21:9, 32:9) use their native `(dw, dh)` directly
///     up to `5120` wide / `2880` tall (and scale down *proportionally* to even dimensions
///     if larger, e.g. 7680x2160 -> 5120x1440, never dropping a 16:10 or 32:9 monitor back
///     to 16:9).
pub fn auto_resolution_for_display(dw: u32, dh: u32, any_aspect: bool) -> (u32, u32) {
    let sizes = larp_game::settings::TITLE_SIZES;
    let valid = |w: u32, h: u32| (640..=7680).contains(&w) && (360..=4320).contains(&h);
    if !any_aspect || !valid(dw, dh) {
        return sizes
            .iter()
            .copied()
            .find(|&(sw, sh)| (dw == 0 || sw <= dw) && (dh == 0 || sh <= dh))
            .unwrap_or((1920, 1080));
    }
    let aspect = f64::from(dw) / f64::from(dh);
    let is_16_9 = (aspect - 16.0 / 9.0).abs() < 0.02;
    if is_16_9 {
        // Pick exact matching 16:9 stock size if <= 4K, else cap 5K/6K Retina cleanly at 4K 16:9.
        if let Some(exact) = sizes.iter().copied().find(|&(sw, sh)| sw == dw && sh == dh) {
            return exact;
        }
        if dw <= 3840 && dh <= 2160 {
            return (dw & !1, dh & !1);
        }
        return (3840, 2160);
    }
    // Non-16:9 monitor (16:10 MacBook, 3:2, 4:3, 21:9 ultrawide, 32:9 super-ultrawide):
    // keep exact monitor aspect ratio; cap oversized HiDPI monitors (>5120 wide or >2400 tall)
    // proportionally so UI/render pools stay within comfortable memory limits.
    let mut scale = 1.0f64;
    if dw > 5120 {
        scale = scale.min(5120.0 / f64::from(dw));
    }
    if dh > 2400 {
        scale = scale.min(2400.0 / f64::from(dh));
    }
    let w = (((f64::from(dw) * scale).round() as u32) & !1).clamp(640, 7680);
    let h = (((f64::from(dh) * scale).round() as u32) & !1).clamp(360, 4320);
    (w, h)
}

/// The output size the title is given (`larp_gpu::set_display_size`).
///
/// - `CALVADOS_RESOLUTION=WxH`: any resolution in `640..=7680` x `360..=4320` (e.g.
///   `3440x1440`, `2560x1600`, `3024x1964`, `5120x1440`, `2560x1440`, `1920x1080`), or
///   `native` for the target display's raw physical pixels, or `auto` for aspect-matched
///   multi-monitor detection.
/// - Without `CALVADOS_RESOLUTION`: uses [`auto_resolution_for_display`] on the selected
///   monitor (`CALVADOS_DISPLAY`), supporting 16:9, 16:10, 3:2, 4:3, 21:9, and 32:9 natively
///   without stretching (set `CALVADOS_ULTRAWIDE=0` to force 16:9 with aspect-fit bars).
pub fn output_size() -> (u32, u32) {
    let (dw, dh, _) = main_display();
    let valid = |w: u32, h: u32| (640..=7680).contains(&w) && (360..=4320).contains(&h);
    let uw_disabled = std::env::var("CALVADOS_ULTRAWIDE")
        .is_ok_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "0" | "off" | "false" | "no"));
    if let Ok(v) = std::env::var("CALVADOS_RESOLUTION") {
        let t = v.trim();
        if t.eq_ignore_ascii_case("native") || t.eq_ignore_ascii_case("display") {
            if valid(dw, dh) {
                return (dw, dh);
            }
        } else if t.eq_ignore_ascii_case("auto") {
            return auto_resolution_for_display(dw, dh, !uw_disabled);
        } else {
            let asked = t.split_once(['x', 'X']).and_then(|(w, h)| Some((w.parse::<u32>().ok()?, h.parse::<u32>().ok()?)));
            match asked {
                Some((w, h)) if valid(w, h) => return (w, h),
                _ => eprintln!("calvados: CALVADOS_RESOLUTION={v}: expected WxH (640..7680 x 360..4320), native, or auto; using display default"),
            }
        }
    }
    auto_resolution_for_display(dw, dh, !uw_disabled)
}

/// Optional camera FOV multiplier (`CALVADOS_FOV`, `0.5..=2.0`).
pub fn fov_scale() -> Option<f64> {
    let raw = std::env::var("CALVADOS_FOV").ok()?;
    let v = raw.trim().parse::<f64>().ok()?;
    ((0.5..=2.0).contains(&v) && (v - 1.0).abs() > 1e-6).then_some(v)
}

/// Optional HUD scale multiplier (`CALVADOS_HUD_SCALE`, `0.8..=2.0`).
pub fn hud_scale() -> Option<f64> {
    let raw = std::env::var("CALVADOS_HUD_SCALE").ok()?;
    let v = raw.trim().parse::<f64>().ok()?;
    (0.8..=2.0).contains(&v).then_some(v)
}

/// True when `larp-ultrawide` patches are needed (non-standard resolution such as 21:9,
/// or explicit FOV/HUD scale override).
pub fn needs_ultrawide_patches() -> bool {
    let res = output_size();
    !larp_game::settings::TITLE_SIZES.contains(&res) || fov_scale().is_some() || hud_scale().is_some()
}

/// The main display's mode: (width, height, refresh rate in Hz).
pub fn main_display() -> (u32, u32, u32) {
    let (mut w, mut h, mut hz) = (0, 0, 0);
    // SAFETY: three out values.
    unsafe { calvados_main_display(&mut w, &mut h, &mut hz) };
    (w, h, hz)
}

/// The Mac's GPU, by name.
pub fn gpu_name() -> String {
    let mut buf = [0 as c_char; 128];
    // SAFETY: a buffer of its stated size.
    unsafe { calvados_gpu_name(buf.as_mut_ptr(), buf.len()) };
    // SAFETY: NUL-terminated by `snprintf`.
    unsafe { std::ffi::CStr::from_ptr(buf.as_ptr()) }.to_string_lossy().into_owned()
}

#[cfg(test)]
mod tests {
    use super::{aspect_label, auto_resolution_for_display};

    #[test]
    fn auto_resolution_preserves_every_monitor_aspect_ratio() {
        // 21:9 ultrawide
        assert_eq!(auto_resolution_for_display(3440, 1440, true), (3440, 1440));
        assert_eq!(auto_resolution_for_display(2560, 1080, true), (2560, 1080));
        assert_eq!(auto_resolution_for_display(5120, 2160, true), (5120, 2160));
        // 32:9 super-ultrawide (both 5120x1440 and 7680x2160 keep exact 32:9!)
        assert_eq!(auto_resolution_for_display(5120, 1440, true), (5120, 1440));
        assert_eq!(auto_resolution_for_display(7680, 2160, true), (5120, 1440));
        // 16:10 MacBook Pro / Air / monitors (never dropped back to 16:9!)
        assert_eq!(auto_resolution_for_display(2560, 1600, true), (2560, 1600));
        assert_eq!(auto_resolution_for_display(3024, 1964, true), (3024, 1964));
        assert_eq!(auto_resolution_for_display(3456, 2234, true), (3456, 2234));
        // 16:9 including 5K Studio Display and 6K Pro Display XDR (capped cleanly to 4K 16:9)
        assert_eq!(auto_resolution_for_display(1920, 1080, true), (1920, 1080));
        assert_eq!(auto_resolution_for_display(2560, 1440, true), (2560, 1440));
        assert_eq!(auto_resolution_for_display(3840, 2160, true), (3840, 2160));
        assert_eq!(auto_resolution_for_display(5120, 2880, true), (3840, 2160));
        assert_eq!(auto_resolution_for_display(6016, 3384, true), (3840, 2160));
        // 4:3 monitor
        assert_eq!(auto_resolution_for_display(1440, 1080, true), (1440, 1080));
        // any_aspect = false forces stock 16:9
        assert_eq!(auto_resolution_for_display(3440, 1440, false), (2560, 1440));
        assert_eq!(auto_resolution_for_display(3024, 1964, false), (2560, 1440));
        assert_eq!(aspect_label(3440, 1440), "21:9");
        assert_eq!(aspect_label(5120, 1440), "32:9");
        assert_eq!(aspect_label(3024, 1964), "16:10");
        assert_eq!(aspect_label(2560, 1440), "16:9");
    }
}
