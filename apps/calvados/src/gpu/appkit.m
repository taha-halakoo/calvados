// Calvados' AppKit side: the application loop (main thread), the title's window and its
// CAMetalLayer, which D3DMetal's swap chains draw into. Called from Rust (plain C, SysV).
// Built without ARC: drawables are handed out at +0, as Wine's macdrv does for D3DMetal.
#import <AppKit/AppKit.h>
#import <CoreGraphics/CoreGraphics.h>
#import <Metal/Metal.h>
#import <QuartzCore/CAMetalLayer.h>
#import <GameController/GameController.h>
#include <stdatomic.h>

static void (*close_callback)(void);

@interface CalvadosWindowDelegate : NSObject <NSWindowDelegate>
@end
@implementation CalvadosWindowDelegate
- (void)windowWillClose:(NSNotification *)note {
    if (close_callback) close_callback();
}
@end

static CalvadosWindowDelegate *delegate;

// Input (`host/gameinput.rs`): the keys held in the title's window, by macOS key code, and
// the mouse. Written on the main thread by an event monitor, read by the input poll thread.
static _Atomic uint8_t held_keys[128];
static _Atomic int window_key; // the title's window is the key window
static _Atomic uint32_t mouse_buttons;
static _Atomic int64_t mouse_dx, mouse_dy;
static NSWindow *title_window;
void calvados_overlay_attach(NSWindow *window);
void calvados_overlay_toggle(void);
void calvados_overlay_next_corner(void);
void calvados_overlay_toggle_compact(void);

static void clear_input(void) {
    for (int i = 0; i < 128; i++) held_keys[i] = 0;
    mouse_buttons = 0;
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
                       NSEventMaskRightMouseDragged | NSEventMaskOtherMouseDragged;
    [NSEvent addLocalMonitorForEventsMatchingMask:mask handler:^NSEvent *(NSEvent *e) {
        if (e.window != title_window || !title_window) return e;
        switch (e.type) {
        case NSEventTypeKeyDown:
        case NSEventTypeKeyUp:
            // Command shortcuts stay the application's; the rest are the title's (and do
            // not beep: no view takes them).
            if (e.modifierFlags & NSEventModifierFlagCommand) return e;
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
                if (action) {
                    if (e.type == NSEventTypeKeyDown && !e.isARepeat) {
                        if (action == 1) calvados_overlay_toggle();
                        else if (action == 2) calvados_overlay_next_corner();
                        else calvados_overlay_toggle_compact();
                    }
                    return nil;
                }
            }
            if (e.keyCode < 128) held_keys[e.keyCode] = e.type == NSEventTypeKeyDown;
            return nil;
        case NSEventTypeFlagsChanged:
            if (e.keyCode < 128 && modifier_bit(e.keyCode))
                held_keys[e.keyCode] = (e.modifierFlags & modifier_bit(e.keyCode)) != 0;
            return e;
        case NSEventTypeLeftMouseDown: mouse_buttons |= 1; return e;
        case NSEventTypeLeftMouseUp: mouse_buttons &= ~1u; return e;
        case NSEventTypeRightMouseDown: mouse_buttons |= 2; return e;
        case NSEventTypeRightMouseUp: mouse_buttons &= ~2u; return e;
        case NSEventTypeOtherMouseDown: mouse_buttons |= 4u << (e.buttonNumber > 2 ? 1 : 0); return e;
        case NSEventTypeOtherMouseUp: mouse_buttons &= ~(4u << (e.buttonNumber > 2 ? 1 : 0)); return e;
        default:
            mouse_dx += (int64_t)e.deltaX;
            mouse_dy += (int64_t)e.deltaY;
            return e;
        }
    }];
    [[NSNotificationCenter defaultCenter] addObserverForName:NSWindowDidBecomeKeyNotification
                                                      object:nil
                                                       queue:nil
                                                  usingBlock:^(NSNotification *n) {
        if (n.object == title_window) window_key = 1;
    }];
    [[NSNotificationCenter defaultCenter] addObserverForName:NSWindowDidResignKeyNotification
                                                      object:nil
                                                       queue:nil
                                                  usingBlock:^(NSNotification *n) {
        if (n.object == title_window) { window_key = 0; clear_input(); }
    }];
    // Asks GameController to start finding pads.
    (void)[GCController controllers];
}

// Any thread: the keys held in the title's window (`held[code]` for macOS key code `code`)
// and its mouse buttons (bit 0 left, 1 right, 2 middle, 3 others) and movement since the
// last call (points, y down). 0 (and nothing held) while the window is not the key window.
int calvados_input_keys(uint8_t held[128], uint32_t *buttons, int64_t *dx, int64_t *dy) {
    int key = window_key;
    for (int i = 0; i < 128; i++) held[i] = key ? held_keys[i] : 0;
    *buttons = key ? mouse_buttons : 0;
    *dx = atomic_exchange(&mouse_dx, 0);
    *dy = atomic_exchange(&mouse_dy, 0);
    if (!key) *dx = *dy = 0;
    return key;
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
    close_callback = on_close;
    [NSApplication sharedApplication];
    [NSApp setActivationPolicy:NSApplicationActivationPolicyAccessory];
    delegate = [CalvadosWindowDelegate new];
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
        NSRect screen = NSScreen.mainScreen.visibleFrame;
        CGFloat aspect = (width > 0 && height > 0) ? (CGFloat)width / height : 16.0 / 9.0;
        CGFloat w = screen.size.width * 0.75, h = w / aspect;
        if (h > screen.size.height * 0.75) { h = screen.size.height * 0.75; w = h * aspect; }
        NSWindow *win = [[NSWindow alloc]
            initWithContentRect:NSMakeRect(0, 0, w, h)
                      styleMask:NSWindowStyleMaskTitled | NSWindowStyleMaskClosable |
                                NSWindowStyleMaskMiniaturizable | NSWindowStyleMaskResizable
                        backing:NSBackingStoreBuffered
                          defer:NO];
        win.releasedWhenClosed = NO;
        win.title = name;
        win.delegate = delegate;
        win.contentAspectRatio = NSMakeSize(aspect, 1.0);
        [win center];
        // The content: a container holding the Metal view and, above it, the overlay's HUD.
        NSView *container = [[NSView alloc] initWithFrame:NSMakeRect(0, 0, w, h)];
        container.wantsLayer = YES;
        win.contentView = container;
        [container release];
        NSView *view = [[[NSView alloc] initWithFrame:container.bounds] autorelease];
        view.autoresizingMask = NSViewWidthSizable | NSViewHeightSizable;
        [container addSubview:view];
        view.wantsLayer = YES;
        CAMetalLayer *layer = [CAMetalLayer layer];
        id<MTLDevice> device = MTLCreateSystemDefaultDevice();
        layer.device = device;
        [device release];
        layer.pixelFormat = MTLPixelFormatBGRA8Unorm;
        layer.contentsScale = win.backingScaleFactor;
        CGFloat scale = win.backingScaleFactor;
        layer.drawableSize = CGSizeMake(width > 0 ? width : w * scale, height > 0 ? height : h * scale);
        layer.backgroundColor = CGColorGetConstantColor(kCGColorBlack);
        // The title's frames scaled to the window at their own aspect (bars where the
        // display's differs: a 16:9 picture on a 21:9 display).
        layer.contentsGravity = kCAGravityResizeAspect;
        view.layer = layer;
        title_window = win;
        [win makeKeyAndOrderFront:nil];
        [NSApp activateIgnoringOtherApps:YES];
        // Allow entering macOS fullscreen anytime via the green title-bar button, while
        // starting windowed by default unless CALVADOS_FULLSCREEN=1 is requested.
        win.collectionBehavior |= NSWindowCollectionBehaviorFullScreenPrimary;
        if (getenv("CALVADOS_FULLSCREEN")) {
            win.contentAspectRatio = NSMakeSize(0, 0);
            [win toggleFullScreen:nil];
        }
        calvados_overlay_attach(win);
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
    if (width > 0 && height > 0) l.drawableSize = CGSizeMake(width, height);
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

// The main display's current mode, in pixels.
void calvados_main_display(uint32_t *width, uint32_t *height, uint32_t *hz) {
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
