// Calvados' AppKit side: the application loop (main thread), the title's window and its
// CAMetalLayer, which D3DMetal's swap chains draw into. Called from Rust (plain C, SysV).
// Built without ARC: drawables are handed out at +0, as Wine's macdrv does for D3DMetal.
#import <AppKit/AppKit.h>
#import <CoreGraphics/CoreGraphics.h>
#import <CoreHaptics/CoreHaptics.h>
#import <Metal/Metal.h>
#import <QuartzCore/QuartzCore.h>
#import <GameController/GameController.h>
#import <objc/runtime.h>

#include <spawn.h>
extern char **environ;
// ⌃⌥S: macOS's `sample` profiles this process for 10 s (every thread's stacks, every
// millisecond) into ~/Games/calvados/profiles/profile-<time>.txt: where the CPU goes
// in the world, read by the agents. Nothing of the title's is touched.
static void calvados_profile_start(void) {
    static double busy_until = 0;
    double now = [NSDate timeIntervalSinceReferenceDate];
    if (now < busy_until) return;
    busy_until = now + 12;
    NSString *dir = [NSHomeDirectory() stringByAppendingPathComponent:@"Games/calvados/profiles"];
    [[NSFileManager defaultManager] createDirectoryAtPath:dir withIntermediateDirectories:YES attributes:nil error:nil];
    NSDateFormatter *f = [[[NSDateFormatter alloc] init] autorelease];
    f.dateFormat = @"yyyyMMdd-HHmmss";
    NSString *file = [dir stringByAppendingPathComponent:[NSString stringWithFormat:@"profile-%@.txt", [f stringFromDate:[NSDate date]]]];
    char pid[16];
    snprintf(pid, sizeof pid, "%d", getpid());
    const char *argv[] = { "/usr/bin/sample", pid, "10", "-mayDie", "-file", file.fileSystemRepresentation, NULL };
    pid_t child;
    int r = posix_spawn(&child, "/usr/bin/sample", NULL, NULL, (char *const *)argv, environ);
    fprintf(stderr, "calvados: CPU profile %s for 10 s: %s\n", r == 0 ? "started" : "could not start", file.fileSystemRepresentation);
}
#include <stdatomic.h>
#include <stdio.h>

static void (*close_callback)(void);

static void calvados_log_ns_exception(const char *where, NSException *e) {
    static int logged = 0;
    if (++logged <= 8) {
        fprintf(stderr, "calvados: %s: %s: %s\n%s\n",
                where,
                e.name.UTF8String ?: "(null)",
                e.reason.UTF8String ?: "(null)",
                e.callStackSymbols.description.UTF8String ?: "");
        fflush(stderr);
    }
}

static void calvados_uncaught_ns_exception(NSException *e) {
    calvados_log_ns_exception("uncaught Objective-C exception", e);
}

@interface CalvadosApplication : NSApplication
@end
@implementation CalvadosApplication
- (void)reportException:(NSException *)exception {
    calvados_log_ns_exception("AppKit reportException", exception);
}
+ (void)calvados_loggedCrashOnException:(NSException *)exception {
    calvados_log_ns_exception("AppKit _crashOnException (intercepted)", exception);
}
@end

static void install_appkit_exception_guard(void) {
    // macOS AppKit calls +[NSApplication _crashOnException:] directly from NSViewDrawRect
    // (executing ud2/SIGILL without printing to stderr). Swizzle it to log the exact
    // NSException name/reason/stack to stderr instead of killing the game session.
    Method orig = class_getClassMethod([NSApplication class], NSSelectorFromString(@"_crashOnException:"));
    Method repl = class_getClassMethod([CalvadosApplication class], @selector(calvados_loggedCrashOnException:));
    if (orig && repl) {
        method_exchangeImplementations(orig, repl);
    }
}

@interface CalvadosWindowDelegate : NSObject <NSWindowDelegate>
- (void)menuOpenControlCenter:(id)sender;
- (void)menuToggleOverlay:(id)sender;
@end
static NSWindow *title_window;
static NSView *title_view;
static CAMetalLayer *title_layer;
static CGFloat g_output_aspect = 16.0 / 9.0;
static _Atomic uint32_t g_scaling_mode = 0; // 0 = Aspect Fit (no stretch), 1 = Fill/Crop, 2 = Stretch
static _Atomic uint32_t g_target_display = 0; // 0 = Main/Primary display, 1..N = 1-based display index
void calvados_overlay_relayout(void);

// Returns the visible picture rectangle inside `containerBounds` for the active scaling mode
// and Metal drawable size. Shared by mouse normalization, click-to-capture, and overlay.m HUD.
NSRect calvados_picture_rect(NSRect containerBounds) {
    if (containerBounds.size.width <= 0.0 || containerBounds.size.height <= 0.0) {
        return containerBounds;
    }
    uint32_t mode = atomic_load(&g_scaling_mode);
    if (mode != 0 || !title_layer) {
        return containerBounds;
    }
    CGSize d = title_layer.drawableSize;
    if (d.width <= 0.0 || d.height <= 0.0) {
        return containerBounds;
    }
    CGFloat k = MIN(containerBounds.size.width / d.width, containerBounds.size.height / d.height);
    CGFloat pw = d.width * k;
    CGFloat ph = d.height * k;
    return NSMakeRect(NSMidX(containerBounds) - pw * 0.5,
                      NSMidY(containerBounds) - ph * 0.5,
                      pw, ph);
}

static void apply_layer_gravity_on_main(void) {
    if (!title_layer) return;
    uint32_t mode = atomic_load(&g_scaling_mode);
    CALayerContentsGravity grav = kCAGravityResizeAspect;
    NSViewLayerContentsPlacement place = NSViewLayerContentsPlacementScaleProportionallyToFit;
    if (mode == 1) {
        grav = kCAGravityResizeAspectFill;
        place = NSViewLayerContentsPlacementScaleProportionallyToFill;
    } else if (mode == 2) {
        grav = kCAGravityResize;
        place = NSViewLayerContentsPlacementScaleAxesIndependently;
    }
    // Disable implicit Core Animation transitions so resizing, tiling, or fullscreen switches
    // snap `title_view` and `title_layer` instantaneously with zero 250 ms drift.
    [CATransaction begin];
    [CATransaction setDisableActions:YES];
    if (title_window && title_window.contentView && title_view) {
        NSRect cb = title_window.contentView.bounds;
        if (!NSEqualRects(title_view.frame, cb)) {
            title_view.frame = cb;
        }
        title_layer.frame = title_view.bounds;
        title_layer.contentsScale = title_window.backingScaleFactor;
    }
    title_layer.contentsGravity = grav;
    title_layer.masksToBounds = YES;
    if (title_view) {
        title_view.layerContentsPlacement = place;
    }
    [CATransaction commit];
    calvados_overlay_relayout();
}

static NSScreen *screen_for_target_display(void) {
    NSArray<NSScreen *> *screens = [NSScreen screens];
    if (screens.count == 0) return [NSScreen mainScreen];
    uint32_t target = atomic_load(&g_target_display);
    if (target == 0) return [NSScreen mainScreen] ?: screens[0];
    NSUInteger idx = (NSUInteger)(target - 1);
    if (idx < screens.count) return screens[idx];
    return [NSScreen mainScreen] ?: screens[0];
}

@implementation CalvadosWindowDelegate
- (void)menuOpenControlCenter:(id)sender {
    (void)sender;
    extern void calvados_settings_ui_toggle(void);
    calvados_settings_ui_toggle();
}
- (void)menuToggleOverlay:(id)sender {
    (void)sender;
    extern void calvados_overlay_toggle(void);
    calvados_overlay_toggle();
}
- (void)windowWillEnterFullScreen:(NSNotification *)note {
    NSWindow *w = note.object;
    if (w == title_window) {
        // Clear contentAspectRatio via contentResizeIncrements (setting aspect ratio to
        // (0, 0) causes AppKit's exit-fullscreen transition to compute height = width / (0/0) = NaN).
        w.contentResizeIncrements = NSMakeSize(1.0, 1.0);
        apply_layer_gravity_on_main();
    }
}
- (void)windowDidEnterFullScreen:(NSNotification *)note {
    if (note.object == title_window) {
        if (title_layer) title_layer.contentsScale = title_window.backingScaleFactor;
        apply_layer_gravity_on_main();
    }
}
- (void)windowDidExitFullScreen:(NSNotification *)note {
    NSWindow *w = note.object;
    if (w == title_window) {
        if (atomic_load(&g_scaling_mode) == 0 && g_output_aspect > 0.1) {
            w.contentAspectRatio = NSMakeSize(g_output_aspect, 1.0);
        }
        if (title_layer) title_layer.contentsScale = w.backingScaleFactor;
        apply_layer_gravity_on_main();
    }
}
- (void)windowDidResize:(NSNotification *)note {
    if (note.object == title_window) {
        apply_layer_gravity_on_main();
    }
}
- (void)windowDidChangeScreen:(NSNotification *)note {
    if (note.object == title_window && title_layer) {
        title_layer.contentsScale = title_window.backingScaleFactor;
        apply_layer_gravity_on_main();
    }
}
- (void)windowWillClose:(NSNotification *)note {
    (void)note;
    extern void calvados_input_force_unlock(void);
    calvados_input_force_unlock();
    if (close_callback) close_callback();
}
@end

static CalvadosWindowDelegate *delegate;

// Input (`host/gameinput.rs`): the keys held in the title's window, by macOS key code, and
// the mouse. Written on the main thread by an event monitor, read by the input poll thread.
static _Atomic uint8_t held_keys[128];
static _Atomic int window_key;      // the title's window is the key window
static _Atomic int app_active = 1;  // NSApp is active
static _Atomic uint32_t mouse_buttons;
static _Atomic int64_t mouse_dx16, mouse_dy16; // 1/16 pt fixed-point deltas for smooth high-DPI aiming
static _Atomic int32_t mouse_wheel;            // Windows WM_MOUSEWHEEL units (120 per notch)
static _Atomic uint32_t cursor_norm_x_bits = 0x3f000000u; // 0.5f
static _Atomic uint32_t cursor_norm_y_bits = 0x3f000000u; // 0.5f
static _Atomic int cursor_locked;   // 1 when game wants cursor capture for 1:1 mouse look
static _Atomic int cursor_engaged;  // 1 only after clicking inside the game canvas (released on resign/Cmd/F6/Esc)
static _Atomic int cursor_actually_locked; // 1 while CGAssociateMouse(false) + NSCursor hide is active
void calvados_overlay_attach(NSWindow *window);
void calvados_overlay_toggle(void);
void calvados_overlay_next_corner(void);
void calvados_overlay_toggle_compact(void);
void calvados_settings_ui_attach(NSWindow *window);
void calvados_settings_ui_toggle(void);
void calvados_settings_ui_close(void);
int calvados_settings_ui_is_open(void);

static void apply_cursor_lock_on_main(int want) {
    static int currently_locked = 0;
    BOOL active = [NSApp isActive] && title_window && [title_window isKeyWindow] && [title_window isVisible] &&
                  !title_window.miniaturized && !calvados_settings_ui_is_open();
    int lock = (want != 0 && active && atomic_load(&cursor_engaged) != 0) ? 1 : 0;
    if (lock == currently_locked) return;
    currently_locked = lock;
    atomic_store(&cursor_actually_locked, lock);
    if (lock) {
        CGAssociateMouseAndMouseCursorPosition(false);
        [NSCursor hide];
    } else {
        CGAssociateMouseAndMouseCursorPosition(true);
        [NSCursor unhide];
    }
}

void calvados_input_force_unlock(void) {
    atomic_store(&cursor_engaged, 0);
    atomic_store(&cursor_locked, 0);
    if ([NSThread isMainThread]) {
        apply_cursor_lock_on_main(0);
    } else {
        dispatch_async(dispatch_get_main_queue(), ^{
            apply_cursor_lock_on_main(0);
        });
    }
}

static void clear_input(void) {
    for (int i = 0; i < 128; i++) held_keys[i] = 0;
    mouse_buttons = 0;
    atomic_store(&mouse_dx16, 0);
    atomic_store(&mouse_dy16, 0);
    atomic_store(&mouse_wheel, 0);
    atomic_store(&cursor_engaged, 0);
    apply_cursor_lock_on_main(0);
}

// A modifier key's own bit in an event's device-dependent flags (left and right apart).
static NSUInteger modifier_bit(unsigned short code) {
    switch (code) {
    case 0x38: return 0x2;      // left shift
    case 0x3C: return 0x4;      // right shift
    case 0x3B: return 0x1;      // left control
    case 0x3E: return 0x2000;   // right control
    case 0x3A: return 0x20;     // left option
    case 0x3D: return 0x40;     // right option
    case 0x37: return 0x8;      // left command
    case 0x36: return 0x10;     // right command
    case 0x39: return 0x10000;  // caps lock (its state)
    default: return 0;
    }
}

static void input_monitor(void) {
    NSEventMask mask = NSEventMaskKeyDown | NSEventMaskKeyUp | NSEventMaskFlagsChanged |
                       NSEventMaskLeftMouseDown | NSEventMaskLeftMouseUp | NSEventMaskRightMouseDown |
                       NSEventMaskRightMouseUp | NSEventMaskOtherMouseDown | NSEventMaskOtherMouseUp |
                       NSEventMaskMouseMoved | NSEventMaskLeftMouseDragged |
                       NSEventMaskRightMouseDragged | NSEventMaskOtherMouseDragged |
                       NSEventMaskScrollWheel;
    [NSEvent addLocalMonitorForEventsMatchingMask:mask handler:^NSEvent *(NSEvent *e) {
        // Control Center global hotkeys: Home (115), Ins/Help (114), F10 (109), or Cmd+, (43)
        // work whether the game window or Control Center is focused (Home/Ins need no Fn key).
        if (e.type == NSEventTypeKeyDown && !e.isARepeat) {
            BOOL editing_text = calvados_settings_ui_is_open() &&
                                [[e.window firstResponder] isKindOfClass:[NSTextView class]];
            BOOL is_cc_key = (e.keyCode == 109) ||
                             ((e.modifierFlags & NSEventModifierFlagCommand) && e.keyCode == 43) ||
                             (!editing_text && (e.keyCode == 115 || e.keyCode == 114));
            if (is_cc_key) {
                dispatch_async(dispatch_get_main_queue(), ^{ calvados_settings_ui_toggle(); });
                return nil;
            }
            if (calvados_settings_ui_is_open() && e.keyCode == 53 && !editing_text) {
                dispatch_async(dispatch_get_main_queue(), ^{ calvados_settings_ui_close(); });
                return nil;
            }
        }
        if (calvados_settings_ui_is_open()) {
            return e;
        }
        if (e.window != title_window || !title_window) return e;
        switch (e.type) {
        case NSEventTypeKeyDown:
        case NSEventTypeKeyUp:
            // Command shortcuts stay the application's (and immediately release cursor lock
            // so Cmd+Tab / Cmd+H / Cmd+Q / Cmd+W never leave the pointer trapped).
            if (e.modifierFlags & NSEventModifierFlagCommand) {
                if (e.type == NSEventTypeKeyDown) {
                    atomic_store(&cursor_engaged, 0);
                    apply_cursor_lock_on_main(0);
                }
                return e;
            }
            // F6 (0x61) or Escape (0x35) immediately frees the cursor on the main thread too.
            if (e.type == NSEventTypeKeyDown && !e.isARepeat && (e.keyCode == 0x61 || e.keyCode == 0x35)) {
                if (e.keyCode == 0x35 || atomic_load(&cursor_actually_locked) != 0) {
                    atomic_store(&cursor_engaged, 0);
                    apply_cursor_lock_on_main(0);
                }
            }
            // The performance overlay's shortcuts (overlay.m), not the title's: F12 or ⌃⌥O
            // shows or hides it, ⇧F12 or ⌃⌥P moves it, ⌥F12 or ⌃⌥M switches compact and full.
            {
                NSEventModifierFlags m = e.modifierFlags;
                BOOL ctrl_opt = (m & NSEventModifierFlagControl) && (m & NSEventModifierFlagOption);
                int action = 0; // 1 toggle, 2 move, 3 compact
                if (e.keyCode == 111) action = (m & NSEventModifierFlagShift) ? 2 : (m & NSEventModifierFlagOption) ? 3 : 1;
                else if (ctrl_opt && e.keyCode == 31) action = 1;  // O
                else if (ctrl_opt && e.keyCode == 35) action = 2;  // P
                else if (ctrl_opt && e.keyCode == 46) action = 3;  // M
                else if (ctrl_opt && e.keyCode == 1) action = 4;   // S: a CPU profile
                if (action) {
                    if (e.type == NSEventTypeKeyDown && !e.isARepeat) {
                        if (action == 1) calvados_overlay_toggle();
                        else if (action == 2) calvados_overlay_next_corner();
                        else if (action == 3) calvados_overlay_toggle_compact();
                        else calvados_profile_start();
                    }
                    return nil;
                }
            }
            if (e.keyCode < 128) held_keys[e.keyCode] = e.type == NSEventTypeKeyDown;
            return nil;
        case NSEventTypeFlagsChanged:
            if (e.keyCode < 128 && modifier_bit(e.keyCode))
                held_keys[e.keyCode] = (e.modifierFlags & modifier_bit(e.keyCode)) != 0;
            // Pressing Command (left 0x37 or right 0x36) immediately releases cursor lock so
            // Cmd+Tab / Mission Control never get trapped.
            if ((e.keyCode == 0x37 || e.keyCode == 0x36) && (e.modifierFlags & NSEventModifierFlagCommand)) {
                atomic_store(&cursor_engaged, 0);
                apply_cursor_lock_on_main(0);
            }
            return e;
        case NSEventTypeLeftMouseDown:
            // Click-to-capture inside the displayed game picture rect only (never when clicking
            // the title bar, window buttons, or Aspect Fit letterbox/pillarbox bars).
            if (title_window.contentView && [NSApp isActive] && [title_window isKeyWindow]) {
                NSPoint pt = [title_window.contentView convertPoint:e.locationInWindow fromView:nil];
                NSRect pic = calvados_picture_rect(title_window.contentView.bounds);
                if (NSPointInRect(pt, pic)) {
                    if (atomic_load(&cursor_locked) != 0 && atomic_load(&cursor_engaged) == 0) {
                        atomic_store(&cursor_engaged, 1);
                        apply_cursor_lock_on_main(1);
                    }
                    mouse_buttons |= 1;
                }
            } else {
                mouse_buttons |= 1;
            }
            return e;
        case NSEventTypeLeftMouseUp: mouse_buttons &= ~1u; return e;
        case NSEventTypeRightMouseDown: mouse_buttons |= 2; return e;
        case NSEventTypeRightMouseUp: mouse_buttons &= ~2u; return e;
        case NSEventTypeOtherMouseDown: {
            NSInteger b = e.buttonNumber;
            if (b == 2) mouse_buttons |= 4u;        // Mouse3 (middle)
            else if (b == 3) mouse_buttons |= 8u;   // Mouse4 (back / X1)
            else if (b >= 4) mouse_buttons |= 16u;  // Mouse5 (forward / X2)
            return e;
        }
        case NSEventTypeOtherMouseUp: {
            NSInteger b = e.buttonNumber;
            if (b == 2) mouse_buttons &= ~4u;
            else if (b == 3) mouse_buttons &= ~8u;
            else if (b >= 4) mouse_buttons &= ~16u;
            return e;
        }
        case NSEventTypeScrollWheel: {
            CGFloat dy = e.hasPreciseScrollingDeltas ? (e.scrollingDeltaY * 4.0) : (e.scrollingDeltaY * 120.0);
            int32_t d = (int32_t)llround(dy);
            if (d != 0) atomic_fetch_add(&mouse_wheel, d);
            return e;
        }
        default: {
            int64_t dx = (int64_t)llround(e.deltaX * 16.0);
            int64_t dy = (int64_t)llround(e.deltaY * 16.0);
            if (dx != 0) atomic_fetch_add(&mouse_dx16, dx);
            if (dy != 0) atomic_fetch_add(&mouse_dy16, dy);
            if (title_window.contentView) {
                NSRect pic = calvados_picture_rect(title_window.contentView.bounds);
                if (pic.size.width > 1.0 && pic.size.height > 1.0) {
                    NSPoint pt = [title_window.contentView convertPoint:e.locationInWindow fromView:nil];
                    float nx = (float)((pt.x - pic.origin.x) / pic.size.width);
                    float ny = (float)(1.0 - (pt.y - pic.origin.y) / pic.size.height);
                    if (nx < 0.0f) nx = 0.0f; else if (nx > 1.0f) nx = 1.0f;
                    if (ny < 0.0f) ny = 0.0f; else if (ny > 1.0f) ny = 1.0f;
                    uint32_t bx, by;
                    memcpy(&bx, &nx, 4);
                    memcpy(&by, &ny, 4);
                    atomic_store(&cursor_norm_x_bits, bx);
                    atomic_store(&cursor_norm_y_bits, by);
                }
            }
            return e;
        }
        }
    }];
    [[NSNotificationCenter defaultCenter] addObserverForName:NSWindowDidBecomeKeyNotification
                                                      object:nil
                                                       queue:nil
                                                  usingBlock:^(NSNotification *n) {
        if (n.object == title_window) {
            window_key = 1;
            // Do NOT auto-lock cursor on focus gain; wait for a click inside the canvas.
        }
    }];
    [[NSNotificationCenter defaultCenter] addObserverForName:NSWindowDidResignKeyNotification
                                                      object:nil
                                                       queue:nil
                                                  usingBlock:^(NSNotification *n) {
        if (n.object == title_window) { window_key = 0; clear_input(); }
    }];
    [[NSNotificationCenter defaultCenter] addObserverForName:NSWindowWillMiniaturizeNotification
                                                      object:nil
                                                       queue:nil
                                                  usingBlock:^(NSNotification *n) {
        if (n.object == title_window) { window_key = 0; clear_input(); }
    }];
    [[NSNotificationCenter defaultCenter] addObserverForName:NSApplicationDidBecomeActiveNotification
                                                      object:nil
                                                       queue:nil
                                                  usingBlock:^(NSNotification *n) {
        (void)n;
        app_active = 1;
    }];
    [[NSNotificationCenter defaultCenter] addObserverForName:NSApplicationDidResignActiveNotification
                                                      object:nil
                                                       queue:nil
                                                  usingBlock:^(NSNotification *n) {
        (void)n;
        app_active = 0;
        window_key = 0;
        clear_input();
    }];
    [[NSNotificationCenter defaultCenter] addObserverForName:NSApplicationWillHideNotification
                                                      object:nil
                                                       queue:nil
                                                  usingBlock:^(NSNotification *n) {
        (void)n;
        app_active = 0;
        window_key = 0;
        clear_input();
    }];
    [[NSNotificationCenter defaultCenter] addObserverForName:NSApplicationWillTerminateNotification
                                                      object:nil
                                                       queue:nil
                                                  usingBlock:^(NSNotification *n) {
        (void)n;
        calvados_input_force_unlock();
    }];
    // Asks GameController to start finding pads.
    (void)[GCController controllers];
}

// Any thread: the keys held in the title's window (`held[code]` for macOS key code `code`),
// mouse buttons (bit 0 left, 1 right, 2 middle, 3 Mouse4, 4 Mouse5) and movement since the
// last call (1/16-point units, y down). 0 (and nothing held) while the window is not key.
int calvados_input_keys(uint8_t held[128], uint32_t *buttons, int64_t *dx16, int64_t *dy16) {
    int key = (window_key != 0 && app_active != 0 && !calvados_settings_ui_is_open()) ? 1 : 0;
    for (int i = 0; i < 128; i++) held[i] = key ? held_keys[i] : 0;
    *buttons = key ? mouse_buttons : 0;
    *dx16 = atomic_exchange(&mouse_dx16, 0);
    *dy16 = atomic_exchange(&mouse_dy16, 0);
    if (!key) *dx16 = *dy16 = 0;
    return key;
}

// Any thread: drains pending scroll-wheel delta (Windows 120-per-notch units) and returns
// the last normalized cursor position inside the title window (0..1, top-left origin).
void calvados_input_mouse_extra(int32_t *wheel, float *norm_x, float *norm_y) {
    int key = (window_key != 0 && app_active != 0 && !calvados_settings_ui_is_open()) ? 1 : 0;
    int32_t w = atomic_exchange(&mouse_wheel, 0);
    if (wheel) *wheel = key ? w : 0;
    uint32_t bx = atomic_load(&cursor_norm_x_bits);
    uint32_t by = atomic_load(&cursor_norm_y_bits);
    if (norm_x) memcpy(norm_x, &bx, 4);
    if (norm_y) memcpy(norm_y, &by, 4);
}

// Any thread: locks/hides the cursor for 1:1 mouse look (`locked != 0`), or unlocks/shows it.
// Only engages when the user has clicked inside the game canvas while the window is active.
void calvados_input_set_cursor_locked(int locked) {
    int want = locked ? 1 : 0;
    int prev = atomic_exchange(&cursor_locked, want);
    if (!want) {
        atomic_store(&cursor_engaged, 0);
    }
    if (prev == want && want != 0) return;
    dispatch_async(dispatch_get_main_queue(), ^{
        apply_cursor_lock_on_main(want);
    });
}

// Any thread: 1 while the cursor is genuinely captured inside the active title window.
int calvados_input_is_cursor_locked(void) {
    return (window_key != 0 && app_active != 0 && atomic_load(&cursor_actually_locked) != 0) ? 1 : 0;
}

// Any thread: 1 if any connected GameController is a PlayStation DualSense / DualShock.
int calvados_input_pad_is_playstation(void) {
    int ps = 0;
    @autoreleasepool {
        for (GCController *c in [GCController controllers]) {
            NSString *cat = c.productCategory;
            NSString *vnd = c.vendorName;
            if ((cat && ([cat containsString:@"DualSense"] || [cat containsString:@"DualShock"])) ||
                (vnd && ([vnd containsString:@"DualSense"] || [vnd containsString:@"DualShock"] || [vnd containsString:@"Sony"]))) {
                ps = 1;
                break;
            }
        }
    }
    return ps;
}

// GameInput's gamepad reading: buttons (GameInput's bits), triggers 0 to 1, sticks -1 to 1
// (up positive).
typedef struct {
    uint32_t buttons;
    float left_trigger, right_trigger, left_x, left_y, right_x, right_y;
} CalvadosPad;

// Any thread: the `slot`th connected pad with a gamepad profile; 0 if there is none.
int calvados_input_pad(int slot, CalvadosPad *out) {
    __block int found = 0;
    @autoreleasepool {
        NSArray<GCController *> *all = [GCController controllers];
        int n = 0;
        for (GCController *c in all) {
            GCExtendedGamepad *g = c.extendedGamepad;
            if (!g) continue;
            if (n++ != slot) continue;
            uint32_t b = 0;
            if (g.buttonMenu.pressed) b |= 0x1;
            if (g.buttonOptions.pressed) b |= 0x2;
            if (g.buttonA.pressed) b |= 0x4;
            if (g.buttonB.pressed) b |= 0x8;
            if (g.buttonX.pressed) b |= 0x10;
            if (g.buttonY.pressed) b |= 0x20;
            if (g.dpad.up.pressed) b |= 0x40;
            if (g.dpad.down.pressed) b |= 0x80;
            if (g.dpad.left.pressed) b |= 0x100;
            if (g.dpad.right.pressed) b |= 0x200;
            if (g.leftShoulder.pressed) b |= 0x400;
            if (g.rightShoulder.pressed) b |= 0x800;
            if (g.leftThumbstickButton.pressed) b |= 0x1000;
            if (g.rightThumbstickButton.pressed) b |= 0x2000;
            out->buttons = b;
            out->left_trigger = g.leftTrigger.value;
            out->right_trigger = g.rightTrigger.value;
            out->left_x = g.leftThumbstick.xAxis.value;
            out->left_y = g.leftThumbstick.yAxis.value;
            out->right_x = g.rightThumbstick.xAxis.value;
            out->right_y = g.rightThumbstick.yAxis.value;
            found = 1;
            break;
        }
    }
    return found;
}

// Any thread: writes the first connected controller's display name into `out` (or empty if none).
void calvados_input_pad_name(char *out, size_t cap) {
    if (!out || cap == 0) return;
    out[0] = '\0';
    @autoreleasepool {
        for (GCController *c in [GCController controllers]) {
            if (!c.extendedGamepad) continue;
            NSString *name = c.vendorName.length > 0 ? c.vendorName : c.productCategory;
            if (name.length > 0) {
                strncpy(out, name.UTF8String, cap - 1);
                out[cap - 1] = '\0';
            }
            break;
        }
    }
}

// CoreHaptics controller rumble (DualSense / Xbox Wireless Controller on macOS).
static CHHapticEngine *g_haptic_engine = nil;
static id<CHHapticAdvancedPatternPlayer> g_haptic_player = nil;
static GCController *g_haptic_controller = nil;

void calvados_input_set_rumble(float low, float high) {
    float intensity = low > high ? low : high;
    float sharpness = (low + high > 0.001f) ? (high / (low + high)) : 0.3f;
    if (intensity < 0.0f) intensity = 0.0f;
    if (intensity > 1.0f) intensity = 1.0f;
    dispatch_async(dispatch_get_main_queue(), ^{
        @autoreleasepool {
            GCController *pad = nil;
            for (GCController *c in [GCController controllers]) {
                if (c.extendedGamepad && c.haptics) { pad = c; break; }
            }
            if (!pad) return;
            if (pad != g_haptic_controller) {
                [g_haptic_player stopAtTime:CHHapticTimeImmediate error:nil];
                [g_haptic_player release]; g_haptic_player = nil;
                [g_haptic_engine stopWithCompletionHandler:nil];
                [g_haptic_engine release]; g_haptic_engine = nil;
                g_haptic_controller = pad;
                if (@available(macOS 11.0, *)) {
                    g_haptic_engine = [[pad.haptics createEngineWithLocality:GCHapticsLocalityDefault] retain];
                    [g_haptic_engine startAndReturnError:nil];
                }
            }
            if (!g_haptic_engine) return;
            if (intensity <= 0.01f) {
                if (g_haptic_player) {
                    [g_haptic_player stopAtTime:CHHapticTimeImmediate error:nil];
                    [g_haptic_player release];
                    g_haptic_player = nil;
                }
                return;
            }
            NSError *err = nil;
            if (!g_haptic_player) {
                CHHapticEventParameter *pInt = [[CHHapticEventParameter alloc] initWithParameterID:CHHapticEventParameterIDHapticIntensity value:intensity];
                CHHapticEventParameter *pShp = [[CHHapticEventParameter alloc] initWithParameterID:CHHapticEventParameterIDHapticSharpness value:sharpness];
                CHHapticEvent *ev = [[CHHapticEvent alloc] initWithEventType:CHHapticEventTypeHapticContinuous parameters:@[pInt, pShp] relativeTime:0 duration:60.0];
                CHHapticPattern *pat = [[CHHapticPattern alloc] initWithEvents:@[ev] parameters:@[] error:&err];
                [pInt release]; [pShp release]; [ev release];
                if (pat) {
                    g_haptic_player = [[g_haptic_engine createAdvancedPlayerWithPattern:pat error:&err] retain];
                    [g_haptic_player startAtTime:CHHapticTimeImmediate error:&err];
                    [pat release];
                }
            } else {
                CHHapticDynamicParameter *dInt = [[CHHapticDynamicParameter alloc] initWithParameterID:CHHapticDynamicParameterIDHapticIntensityControl value:intensity relativeTime:0];
                CHHapticDynamicParameter *dShp = [[CHHapticDynamicParameter alloc] initWithParameterID:CHHapticDynamicParameterIDHapticSharpnessControl value:sharpness relativeTime:0];
                [g_haptic_player sendParameters:@[dInt, dShp] atTime:CHHapticTimeImmediate error:&err];
                [dInt release]; [dShp release];
            }
        }
    });
}

// Live display controls (wired to the F10 Control Center).
void calvados_display_set_vsync(int on) {
    dispatch_async(dispatch_get_main_queue(), ^{
        if (title_layer && [title_layer respondsToSelector:@selector(setDisplaySyncEnabled:)]) {
            title_layer.displaySyncEnabled = (on != 0);
        }
    });
}

int calvados_display_get_vsync(void) {
    if (!title_layer) return 0;
    __block int v = 0;
    void (^read)(void) = ^{
        if (title_layer && [title_layer respondsToSelector:@selector(displaySyncEnabled)]) {
            v = title_layer.displaySyncEnabled ? 1 : 0;
        }
    };
    if ([NSThread isMainThread]) read();
    else dispatch_sync(dispatch_get_main_queue(), read);
    return v;
}

void calvados_display_set_max_drawables(uint32_t count) {
    NSUInteger c = (count >= 3) ? 3 : 2;
    dispatch_async(dispatch_get_main_queue(), ^{
        if (title_layer) title_layer.maximumDrawableCount = c;
    });
}

uint32_t calvados_display_get_max_drawables(void) {
    if (!title_layer) return 2;
    __block uint32_t v = 2;
    void (^read)(void) = ^{
        if (title_layer) v = (uint32_t)title_layer.maximumDrawableCount;
    };
    if ([NSThread isMainThread]) read();
    else dispatch_sync(dispatch_get_main_queue(), read);
    return v;
}

void calvados_display_set_scaling_mode(uint32_t mode) {
    uint32_t clamped = mode <= 2 ? mode : 0;
    atomic_store(&g_scaling_mode, clamped);
    dispatch_async(dispatch_get_main_queue(), ^{
        apply_layer_gravity_on_main();
        if (title_window && (title_window.styleMask & NSWindowStyleMaskFullScreen) == 0) {
            if (clamped == 0 && g_output_aspect > 0.1) {
                title_window.contentAspectRatio = NSMakeSize(g_output_aspect, 1.0);
            } else {
                title_window.contentResizeIncrements = NSMakeSize(1.0, 1.0);
            }
        }
    });
}

uint32_t calvados_display_get_scaling_mode(void) {
    return atomic_load(&g_scaling_mode);
}

void calvados_display_set_target(uint32_t target_index) {
    atomic_store(&g_target_display, target_index);
    dispatch_async(dispatch_get_main_queue(), ^{
        if (!title_window || (title_window.styleMask & NSWindowStyleMaskFullScreen) != 0) return;
        NSScreen *scr = screen_for_target_display();
        if (!scr) return;
        NSRect vis = scr.visibleFrame;
        NSRect fr = title_window.frame;
        // Clamp window dimensions when moving from a larger display to a smaller one so the
        // title bar and resize edges stay completely reachable inside `visibleFrame`.
        if (fr.size.width > vis.size.width || fr.size.height > vis.size.height) {
            CGFloat aspect = (g_output_aspect > 0.1) ? g_output_aspect : (16.0 / 9.0);
            CGFloat cw = vis.size.width * 0.85, ch = cw / aspect;
            if (ch > vis.size.height * 0.85) { ch = vis.size.height * 0.85; cw = ch * aspect; }
            fr = [title_window frameRectForContentRect:NSMakeRect(0, 0, cw, ch)];
        }
        fr.origin.x = vis.origin.x + (vis.size.width - fr.size.width) * 0.5;
        fr.origin.y = vis.origin.y + (vis.size.height - fr.size.height) * 0.5;
        [title_window setFrame:fr display:YES animate:NO];
        if (title_layer) title_layer.contentsScale = title_window.backingScaleFactor;
        apply_layer_gravity_on_main();
    });
}

void calvados_display_set_fullscreen(int on) {
    dispatch_async(dispatch_get_main_queue(), ^{
        if (!title_window) return;
        BOOL is_fs = (title_window.styleMask & NSWindowStyleMaskFullScreen) != 0;
        if ((on != 0) != is_fs) {
            if (on != 0) title_window.contentResizeIncrements = NSMakeSize(1.0, 1.0);
            [title_window toggleFullScreen:nil];
        }
    });
}

int calvados_display_is_fullscreen(void) {
    if (!title_window) return 0;
    __block int v = 0;
    void (^read)(void) = ^{
        if (title_window) v = ((title_window.styleMask & NSWindowStyleMaskFullScreen) != 0) ? 1 : 0;
    };
    if ([NSThread isMainThread]) read();
    else dispatch_sync(dispatch_get_main_queue(), read);
    return v;
}

typedef struct {
    NSWindow *window;
    NSView *view;
    CAMetalLayer *layer;
} CalvadosWindow;

static void on_main(void (^block)(void)) {
    if ([NSThread isMainThread]) block();
    else dispatch_sync(dispatch_get_main_queue(), block);
}

// Main thread, before the title starts: an application with no Dock icon until a window opens.
void calvados_app_init(void (*on_close)(void)) {
    NSSetUncaughtExceptionHandler(calvados_uncaught_ns_exception);
    install_appkit_exception_guard();
    close_callback = on_close;
    [CalvadosApplication sharedApplication];
    [NSApp setActivationPolicy:NSApplicationActivationPolicyAccessory];
    delegate = [CalvadosWindowDelegate new];

    // Native macOS menu bar with one-click Control Center & HUD actions.
    NSMenu *menubar = [[[NSMenu alloc] init] autorelease];
    NSMenuItem *appItem = [[[NSMenuItem alloc] init] autorelease];
    [menubar addItem:appItem];
    NSMenu *appMenu = [[[NSMenu alloc] initWithTitle:@"Calvados"] autorelease];
    NSMenuItem *ccItem = [[[NSMenuItem alloc] initWithTitle:@"Control Center (Home / ⌘,)"
                                                     action:@selector(menuOpenControlCenter:)
                                              keyEquivalent:@","] autorelease];
    ccItem.target = delegate;
    [appMenu addItem:ccItem];
    NSMenuItem *hudItem = [[[NSMenuItem alloc] initWithTitle:@"Toggle Performance HUD (Fn+F12)"
                                                      action:@selector(menuToggleOverlay:)
                                               keyEquivalent:@""] autorelease];
    hudItem.target = delegate;
    [appMenu addItem:hudItem];
    [appMenu addItem:[NSMenuItem separatorItem]];
    [appMenu addItemWithTitle:@"Quit Calvados" action:@selector(terminate:) keyEquivalent:@"q"];
    appItem.submenu = appMenu;
    [NSApp setMainMenu:menubar];

    input_monitor();
}

// Main thread: runs AppKit for the rest of the process.
void calvados_app_run(void) {
    [NSApp run];
}

// Any thread: a window for the title, titled `title`, sized to fit the screen at the title's
// aspect; its layer's drawables are `width` x `height` pixels (the title's render size).
void *calvados_window_create(const char *title, int width, int height) {
    CalvadosWindow *cw = calloc(1, sizeof *cw);
    NSString *name = [[NSString alloc] initWithUTF8String:title];
    on_main(^{
        [NSApp setActivationPolicy:NSApplicationActivationPolicyRegular];
        NSScreen *scr = screen_for_target_display();
        NSRect screen = scr ? scr.visibleFrame : NSScreen.mainScreen.visibleFrame;
        CGFloat aspect = (width > 0 && height > 0) ? (CGFloat)width / height : 16.0 / 9.0;
        g_output_aspect = aspect;
        CGFloat w = screen.size.width * 0.78, h = w / aspect;
        if (h > screen.size.height * 0.80) { h = screen.size.height * 0.80; w = h * aspect; }
        CGFloat x = screen.origin.x + (screen.size.width - w) * 0.5;
        CGFloat y = screen.origin.y + (screen.size.height - h) * 0.5;
        NSWindow *win = [[NSWindow alloc]
            initWithContentRect:NSMakeRect(x, y, w, h)
                      styleMask:NSWindowStyleMaskTitled | NSWindowStyleMaskClosable |
                                NSWindowStyleMaskMiniaturizable | NSWindowStyleMaskResizable
                        backing:NSBackingStoreBuffered
                          defer:NO];
        win.releasedWhenClosed = NO;
        win.title = name;
        win.delegate = delegate;
        win.backgroundColor = [NSColor blackColor];
        if (atomic_load(&g_scaling_mode) == 0) {
            win.contentAspectRatio = NSMakeSize(aspect, 1.0);
        }
        // The content: a container holding the Metal view and, above it, the overlay's HUD.
        NSView *container = [[NSView alloc] initWithFrame:NSMakeRect(0, 0, w, h)];
        container.wantsLayer = YES;
        container.layer.backgroundColor = CGColorGetConstantColor(kCGColorBlack);
        win.contentView = container;
        [container release];
        NSView *view = [[[NSView alloc] initWithFrame:container.bounds] autorelease];
        view.autoresizingMask = NSViewWidthSizable | NSViewHeightSizable;
        [container addSubview:view];
        CAMetalLayer *layer = [CAMetalLayer layer];
        id<MTLDevice> device = MTLCreateSystemDefaultDevice();
        layer.device = device;
        [device release];
        layer.pixelFormat = MTLPixelFormatBGRA8Unorm;
        // Minimize input-to-photon latency: double-buffered swapchain (2 drawables instead of
        // Metal's default 3) and disable display VSync unless LARP_VSYNC=1 is explicitly set.
        layer.maximumDrawableCount = 2;
        const char *vsync_env = getenv("LARP_VSYNC");
        BOOL want_vsync = (vsync_env && (vsync_env[0] == '1' || vsync_env[0] == 't' || vsync_env[0] == 'T'));
        if ([layer respondsToSelector:@selector(setDisplaySyncEnabled:)]) {
            layer.displaySyncEnabled = want_vsync;
        }
        CGFloat scale = win.backingScaleFactor;
        layer.contentsScale = scale;
        layer.drawableSize = CGSizeMake(width > 0 ? width : w * scale, height > 0 ? height : h * scale);
        layer.backgroundColor = CGColorGetConstantColor(kCGColorBlack);
        // Layer-hosting NSView: assign `view.layer = layer` BEFORE `view.wantsLayer = YES` so
        // AppKit does NOT treat it as a layer-backed view and overwrite `contentsGravity` back
        // to `kCAGravityResize` (stretching) on window resize or fullscreen transitions.
        view.layer = layer;
        view.wantsLayer = YES;
        title_window = win;
        title_view = view;
        title_layer = layer;
        apply_layer_gravity_on_main();
        [win makeKeyAndOrderFront:nil];
        [NSApp activateIgnoringOtherApps:YES];
        // Allow entering macOS fullscreen anytime via the green title-bar button, while
        // starting windowed by default unless CALVADOS_FULLSCREEN=1 is requested.
        win.collectionBehavior |= NSWindowCollectionBehaviorFullScreenPrimary;
        if (getenv("CALVADOS_FULLSCREEN")) {
            win.contentResizeIncrements = NSMakeSize(1.0, 1.0);
            [win toggleFullScreen:nil];
        }
        calvados_overlay_attach(win);
        calvados_settings_ui_attach(win);
        cw->window = win;
        cw->view = [view retain];
        cw->layer = [layer retain];
    });
    [name release];
    return cw;
}

// Any thread: shows (`show` != 0) or hides a title window; whether it was visible.
int calvados_window_show(void *w, int show) {
    __block int was = 0;
    CalvadosWindow *cw = w;
    on_main(^{
        was = cw->window.visible ? 1 : 0;
        if (show) [cw->window makeKeyAndOrderFront:nil];
        else [cw->window orderOut:nil];
    });
    return was;
}

void *calvados_window_view(void *w) { return ((CalvadosWindow *)w)->view; }
void *calvados_window_layer(void *w) { return ((CalvadosWindow *)w)->layer; }

// The layer's pixel format (an MTLPixelFormat; 0 keeps it) and drawable size (0 keeps it).
void calvados_layer_configure(void *layer, unsigned long format, double width, double height) {
    CAMetalLayer *l = layer;
    if (format) l.pixelFormat = format;
    if (width > 0 && height > 0) {
        l.drawableSize = CGSizeMake(width, height);
        CGFloat new_aspect = width / height;
        if (l == title_layer) {
            dispatch_async(dispatch_get_main_queue(), ^{
                g_output_aspect = new_aspect;
                if (title_window && (title_window.styleMask & NSWindowStyleMaskFullScreen) == 0 &&
                    atomic_load(&g_scaling_mode) == 0) {
                    title_window.contentAspectRatio = NSMakeSize(g_output_aspect, 1.0);
                    // If the window was opened at a different aspect than the swapchain's final
                    // size, refit the content rect cleanly around its center inside visibleFrame.
                    NSRect cb = title_window.contentView ? title_window.contentView.bounds : NSZeroRect;
                    CGFloat cur_aspect = (cb.size.height > 1.0) ? (cb.size.width / cb.size.height) : g_output_aspect;
                    if (fabs(cur_aspect - g_output_aspect) > 0.02 && cb.size.width > 100.0) {
                        NSScreen *scr = title_window.screen ?: screen_for_target_display();
                        NSRect vis = scr ? scr.visibleFrame : NSMakeRect(0, 0, 1920, 1080);
                        CGFloat cw = MIN(cb.size.width, vis.size.width * 0.85);
                        CGFloat ch = cw / g_output_aspect;
                        if (ch > vis.size.height * 0.85) { ch = vis.size.height * 0.85; cw = ch * g_output_aspect; }
                        NSRect old_fr = title_window.frame;
                        NSRect fr = [title_window frameRectForContentRect:NSMakeRect(0, 0, cw, ch)];
                        fr.origin.x = MAX(vis.origin.x, MIN(NSMaxX(vis) - fr.size.width, NSMidX(old_fr) - fr.size.width * 0.5));
                        fr.origin.y = MAX(vis.origin.y, MIN(NSMaxY(vis) - fr.size.height, NSMidY(old_fr) - fr.size.height * 0.5));
                        [title_window setFrame:fr display:YES animate:NO];
                    }
                }
                apply_layer_gravity_on_main();
            });
        }
    }
}

void calvados_layer_size(void *layer, double *width, double *height) {
    CGSize s = ((CAMetalLayer *)layer).drawableSize;
    *width = s.width;
    *height = s.height;
}

// The next drawable, at +0 (autoreleased on the caller's thread), or NULL.
void *calvados_layer_next_drawable(void *layer) {
    return [(CAMetalLayer *)layer nextDrawable];
}

// Number of online macOS displays (safe from any thread).
uint32_t calvados_display_count(void) {
    uint32_t count = 0;
    if (CGGetOnlineDisplayList(0, NULL, &count) != kCGErrorSuccess || count == 0) {
        return 1;
    }
    return count;
}

// Info for online display `index` (0-based): physical pixel WxH, refresh Hz, main flag, and
// human-readable display name. Safe from any thread.
int32_t calvados_display_info(uint32_t index, uint32_t *width, uint32_t *height, uint32_t *hz,
                              int32_t *is_main, char *name_out, size_t name_cap) {
    CGDirectDisplayID ids[16];
    uint32_t count = 0;
    CGDirectDisplayID did = CGMainDisplayID();
    if (CGGetOnlineDisplayList(16, ids, &count) == kCGErrorSuccess && index < count) {
        did = ids[index];
    } else if (index > 0) {
        return 0;
    }
    CGDisplayModeRef m = CGDisplayCopyDisplayMode(did);
    if (!m) return 0;
    uint32_t pw = (uint32_t)CGDisplayModeGetPixelWidth(m);
    uint32_t ph = (uint32_t)CGDisplayModeGetPixelHeight(m);
    double r = CGDisplayModeGetRefreshRate(m);
    CGDisplayModeRelease(m);
    if (width) *width = pw;
    if (height) *height = ph;
    if (hz) *hz = r > 0 ? (uint32_t)(r + 0.5) : 60;
    if (is_main) *is_main = (did == CGMainDisplayID()) ? 1 : 0;
    if (name_out && name_cap > 0) {
        name_out[0] = '\0';
        if ([NSThread isMainThread]) {
            @autoreleasepool {
                for (NSScreen *scr in [NSScreen screens]) {
                    NSNumber *num = scr.deviceDescription[@"NSScreenNumber"];
                    if (num && (CGDirectDisplayID)num.unsignedIntValue == did) {
                        NSString *n = scr.localizedName;
                        if (n.length > 0) {
                            strncpy(name_out, n.UTF8String, name_cap - 1);
                            name_out[name_cap - 1] = '\0';
                        }
                        break;
                    }
                }
            }
        }
        if (name_out[0] == '\0') {
            snprintf(name_out, name_cap, "Display %u%s", index + 1, (did == CGMainDisplayID()) ? " (Main)" : "");
        }
    }
    return 1;
}

// The selected target display's current mode, in physical pixels (or the main display if 0).
void calvados_main_display(uint32_t *width, uint32_t *height, uint32_t *hz) {
    uint32_t target = atomic_load(&g_target_display);
    if (target > 0 && calvados_display_info(target - 1, width, height, hz, NULL, NULL, 0)) {
        return;
    }
    CGDisplayModeRef m = CGDisplayCopyDisplayMode(CGMainDisplayID());
    *width = (uint32_t)CGDisplayModeGetPixelWidth(m);
    *height = (uint32_t)CGDisplayModeGetPixelHeight(m);
    double r = CGDisplayModeGetRefreshRate(m);
    *hz = r > 0 ? (uint32_t)(r + 0.5) : 60;
    CGDisplayModeRelease(m);
}

// The GPU's name (for the log), into `out`.
void calvados_gpu_name(char *out, unsigned long size) {
    id<MTLDevice> d = MTLCreateSystemDefaultDevice();
    snprintf(out, size, "%s", d ? d.name.UTF8String : "no Metal device");
    [d release];
}
