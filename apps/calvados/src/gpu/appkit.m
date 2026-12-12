// Calvados' AppKit side: the application loop (main thread), the title's window and its
// CAMetalLayer, which D3DMetal's swap chains draw into. Called from Rust (plain C, SysV).
// Built without ARC: drawables are handed out at +0, as Wine's macdrv does for D3DMetal.
#import <AppKit/AppKit.h>
#import <CoreGraphics/CoreGraphics.h>
#import <Metal/Metal.h>
#import <QuartzCore/CAMetalLayer.h>

static void (*close_callback)(void);

@interface CalvadosWindowDelegate : NSObject <NSWindowDelegate>
@end
@implementation CalvadosWindowDelegate
- (void)windowWillClose:(NSNotification *)note {
    if (close_callback) close_callback();
}
@end

static CalvadosWindowDelegate *delegate;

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
        NSView *view = win.contentView;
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
        view.layer = layer;
        [win makeKeyAndOrderFront:nil];
        [NSApp activateIgnoringOtherApps:YES];
        cw->window = win;
        cw->view = [view retain];
        cw->layer = [layer retain];
    });
    [name release];
    return cw;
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
