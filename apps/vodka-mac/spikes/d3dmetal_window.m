// Spike 3: D3DMetal presents D3D12 frames into a real AppKit window through a DXGI swap chain,
// with no Wine. vodka-mac plays the host: it supplies GFXTOSInterface::Instance and its swap-chain
// callbacks (Itanium C++ objects, SysV calls); D3D12/DXGI themselves are ms_abi.
#import <AppKit/AppKit.h>
#import <QuartzCore/CAMetalLayer.h>
#import <Metal/Metal.h>
#include <dlfcn.h>
#include <mach-o/loader.h>
#include <mach-o/nlist.h>
#include <string.h>
#define MS __attribute__((ms_abi))
typedef struct { uint32_t a; uint16_t b, c; uint8_t d[8]; } GUID;
typedef long HRESULT;
#define VT(o) (*(void ***)(o))
#define CALL(o, slot, type, ...) ((type)VT(o)[slot])(o, ##__VA_ARGS__)
static void *h; static CAMetalLayer *layer; static NSView *view; static int drawables;
static const GUID *iid(const char *n) { return dlsym(h, n); }
static void *HWND_TOKEN = (void *)0x51DE;
// ---- host swap-chain object (GFXTSwapchainInterface v4) ----
static uint64_t sc_version(void *t) { return 4; }
static void nop(void *t) {}
static bool sc_init(void *t, void *hwnd, const uint32_t *desc, uint8_t *res) {
    uint32_t w = desc[0], hgt = desc[1], fmt = desc[2];
    layer.pixelFormat = fmt == 28 ? MTLPixelFormatRGBA8Unorm : MTLPixelFormatBGRA8Unorm;
    if (!w || !hgt) { CGSize s = layer.drawableSize; w = s.width; hgt = s.height; }
    layer.drawableSize = CGSizeMake(w, hgt);
    *(uint64_t *)(res + 0x10) = w; *(uint32_t *)(res + 0x18) = hgt; *(uint32_t *)(res + 0x20) = fmt ? fmt : 87;
    printf("  host: InitializeForHWND %ux%u format %u\n", w, hgt, fmt); return true;
}
static void *sc_view(void *t, void *hwnd) { return (__bridge void *)view; }
static void *sc_drawable(void *t, void *hwnd) { drawables++; return (__bridge void *)[layer nextDrawable]; }
static bool sc_resize_window(void *t, void *hwnd, uint32_t w, uint32_t hh) { return true; }
static bool sc_resize_backing(void *t, void *hwnd, uint32_t w, uint32_t hh, uint32_t f) { layer.drawableSize = CGSizeMake(w, hh); return true; }
static bool sc_true(void *t) { return true; }
static void *sc_find(void *t, const void *desc) { return HWND_TOKEN; }
static void *sc_vtbl[] = {sc_version, nop, nop, sc_init, sc_view, sc_drawable, sc_resize_window, sc_resize_backing, sc_true, sc_true, sc_find};
static struct { void **vt; } swapchain_host = {sc_vtbl};
// ---- host monitor object (GFXTMonitorInterface v2): the Mac's main display as \\.\DISPLAY1 ----
static void *MONITOR_TOKEN = (void *)0x3011;
static void current_mode(uint32_t *w, uint32_t *hh, uint32_t *hz) {
    CGDisplayModeRef m = CGDisplayCopyDisplayMode(CGMainDisplayID());
    *w = (uint32_t)CGDisplayModeGetPixelWidth(m); *hh = (uint32_t)CGDisplayModeGetPixelHeight(m);
    double r = CGDisplayModeGetRefreshRate(m); *hz = r > 0 ? (uint32_t)(r + 0.5) : 60; CGDisplayModeRelease(m);
}
static uint64_t mon_version(void *t) { return 2; }
static bool mon_info(void *t, uint32_t index, uint32_t *info) {
    if (index > 0) return false;
    uint32_t w, hh, hz; current_mode(&w, &hh, &hz);
    *(void **)info = MONITOR_TOKEN; info[2] = hz; info[3] = w; info[4] = hh; info[5] = w; info[6] = hh; info[7] = 0;
    return true;
}
static bool mon_mode(void *t, uint64_t monitor, const uint16_t *device, uint32_t mode, uint32_t *out) {
    if (mode != 0xffffffff && mode != 0xfffffffe && mode != 0) return false;
    uint32_t w, hh, hz; current_mode(&w, &hh, &hz);
    out[0] = 32; out[1] = w; out[2] = hh; out[3] = hz * 1000; out[4] = 1000; return true;
}
static bool mon_desc(void *t, uint64_t monitor, uint32_t *d) {
    uint32_t w, hh, hz; current_mode(&w, &hh, &hz);
    d[0] = 0; d[1] = 0; d[2] = w; d[3] = hh;   // top, left, right, bottom (the order Wine fills)
    uint16_t *name = (uint16_t *)(d + 4); const char *n = "\\\\.\\DISPLAY1"; memset(name, 0, 64);
    for (int i = 0; n[i]; i++) name[i] = n[i];
    return true;
}
static bool mon_change(void *t) { return false; }
static void *mon_vtbl[] = {mon_version, nop, nop, mon_info, mon_mode, mon_desc, mon_change};
static struct { void **vt; } monitor_host = {mon_vtbl};
// ---- host event object (GFXTEventInterface v3): events and semaphores on dispatch semaphores ----
typedef struct { dispatch_semaphore_t sem; int manual; volatile int set; } Ev;
static uint64_t ev_version(void *t) { return 3; }
static void *ev_create(void *t, uint32_t manual, bool initial) { Ev *e = calloc(1, sizeof *e); e->sem = dispatch_semaphore_create(0); e->manual = manual; e->set = initial; return e; }
static bool ev_set(void *t, Ev *e) { if (e && !__sync_lock_test_and_set(&e->set, 1)) dispatch_semaphore_signal(e->sem); return true; }
static bool ev_clear(void *t, Ev *e) { if (e) e->set = 0; return true; }
static bool ev_pulse(void *t, Ev *e) { ev_set(t, e); return ev_clear(t, e); }
static bool ev_close(void *t, void *e) { return true; }
static void *sem_create(void *t, uint32_t initial, uint32_t max) { Ev *e = calloc(1, sizeof *e); e->sem = dispatch_semaphore_create(initial); return e; }
static uint32_t sem_wait(void *t, Ev *e, uint64_t ms) { return dispatch_semaphore_wait(e->sem, ms == ~0ull ? DISPATCH_TIME_FOREVER : dispatch_time(DISPATCH_TIME_NOW, ms * 1000000)) ? 0x102 : 0; }
static bool sem_signal(void *t, Ev *e, uint32_t n) { while (n--) dispatch_semaphore_signal(e->sem); return true; }
static void *ev_dup(void *t, void *e) { return e; }
static int dispatched;
static void ev_dispatch(void *t, void (*fn)(const void *), bool async, const void *data, uint32_t size) { dispatched++; fn(data); }
static void *ev_vtbl[] = {ev_version, nop, nop, ev_create, ev_set, ev_clear, ev_pulse, ev_close, sem_create, sem_wait, sem_signal, ev_close, ev_dup, ev_dup, ev_dispatch};
static struct { void **vt; } event_host = {ev_vtbl};
// ---- host OS object (GFXTOSInterface, reporting version 1 so only the swap-chain slot is used) ----
static uint64_t os_version(void *t) { return 1; }
static void *os_swapchain(void *t, void *ver, void *x) { return &swapchain_host; }
static void *os_trap(void *t) { printf("  host: unexpected GFXTOSInterface call\n"); abort(); }
static void *os_vtbl[14] = {os_version, nop, nop, os_trap, os_trap, os_trap, os_swapchain, os_trap, os_trap, os_trap, os_trap, os_trap, os_trap, os_trap};
static struct { void **vt; } os_host = {os_vtbl};
// Private symbol lookup through the loaded image's own symbol table.
static void *private_symbol(void *any_export, const char *name) {
    Dl_info di; dladdr(any_export, &di);
    const struct mach_header_64 *mh = di.dli_fbase; const uint8_t *p = (const uint8_t *)(mh + 1);
    uint64_t text = 0, le_vm = 0, le_off = 0; const struct symtab_command *st = 0;
    for (uint32_t i = 0; i < mh->ncmds; i++, p += ((struct load_command *)p)->cmdsize) {
        const struct load_command *lc = (const void *)p;
        if (lc->cmd == LC_SEGMENT_64) { const struct segment_command_64 *s = (const void *)p;
            if (!strcmp(s->segname, "__TEXT")) text = s->vmaddr;
            if (!strcmp(s->segname, "__LINKEDIT")) { le_vm = s->vmaddr; le_off = s->fileoff; } }
        if (lc->cmd == LC_SYMTAB) st = (const void *)p;
    }
    uintptr_t slide = (uintptr_t)mh - text, le = slide + le_vm - le_off;
    const struct nlist_64 *syms = (const void *)(le + st->symoff); const char *strs = (const char *)(le + st->stroff);
    for (uint32_t i = 0; i < st->nsyms; i++) if (!(syms[i].n_type & N_STAB) && syms[i].n_value && !strcmp(strs + syms[i].n_un.n_strx, name)) return (void *)(slide + syms[i].n_value);
    return 0;
}
#define OK(x, what) do { HRESULT _r = (x); printf("  %-30s hr=0x%08lx\n", what, (unsigned long)_r & 0xffffffff); if (_r < 0) return 1; } while (0)
int main(int argc, char **argv) { @autoreleasepool {
    setvbuf(stdout, NULL, _IONBF, 0);
    [NSApplication sharedApplication]; [NSApp setActivationPolicy:NSApplicationActivationPolicyRegular];
    NSWindow *win = [[NSWindow alloc] initWithContentRect:NSMakeRect(200, 200, 960, 540)
        styleMask:NSWindowStyleMaskTitled | NSWindowStyleMaskClosable | NSWindowStyleMaskResizable backing:NSBackingStoreBuffered defer:NO];
    win.title = @"vodka-mac: D3D12 on D3DMetal, no Wine";
    view = win.contentView; view.wantsLayer = YES;
    layer = [CAMetalLayer layer]; layer.device = MTLCreateSystemDefaultDevice(); layer.contentsScale = win.backingScaleFactor;
    view.layer = layer; [win makeKeyAndOrderFront:nil]; [NSApp activateIgnoringOtherApps:YES]; [NSApp finishLaunching];
    h = dlopen(argv[1], RTLD_NOW | RTLD_LOCAL); if (!h) { printf("dlopen failed\n"); return 1; }
    void **instance = private_symbol(dlsym(h, "D3D12CreateDevice"), "__ZN15GFXTOSInterface8InstanceE");
    printf("  GFXTOSInterface::Instance at %p\n", instance); if (!instance) return 1; *instance = &os_host;
    void **monitor = private_symbol(dlsym(h, "D3D12CreateDevice"), "__ZN15GFXTOSInterface7MonitorE");
    if (!monitor) return 1; *monitor = &monitor_host;
    void **event = private_symbol(dlsym(h, "D3D12CreateDevice"), "__ZN15GFXTOSInterface5EventE");
    if (!event) return 1; *event = &event_host;
    HRESULT (MS *create)(void *, uint32_t, const GUID *, void **) = dlsym(h, "D3D12CreateDevice");
    HRESULT (MS *factory2)(uint32_t, const GUID *, void **) = dlsym(h, "CreateDXGIFactory2");
    void *dev = 0, *q = 0, *alloc = 0, *list = 0, *heap = 0, *fac = 0, *sc = 0, *fence = 0, *bufs[2] = {0};
    OK(create(0, 0xc000, iid("IID_ID3D12Device"), &dev), "D3D12CreateDevice");
    uint32_t qd[4] = {0}; OK(CALL(dev, 8, HRESULT (MS *)(void *, void *, const GUID *, void **), qd, iid("IID_ID3D12CommandQueue"), &q), "CreateCommandQueue");
    OK(factory2(0, iid("IID_IDXGIFactory4"), &fac), "CreateDXGIFactory2");
    uint32_t desc[12] = {1920, 1080, 87 /* B8G8R8A8 */, 0, 1, 0, 0x20 /* RT output */, 2, 0, 4 /* FLIP_DISCARD */, 0, 0};
    OK(CALL(fac, 15, HRESULT (MS *)(void *, void *, void *, void *, void *, void *, void **), q, HWND_TOKEN, desc, 0, 0, &sc), "CreateSwapChainForHwnd");
    void *sc3 = 0; OK(CALL(sc, 0, HRESULT (MS *)(void *, const GUID *, void **), iid("IID_IDXGISwapChain3"), &sc3), "QueryInterface(SwapChain3)");
    OK(CALL(dev, 9, HRESULT (MS *)(void *, uint32_t, const GUID *, void **), 0, iid("IID_ID3D12CommandAllocator"), &alloc), "CreateCommandAllocator");
    OK(CALL(dev, 12, HRESULT (MS *)(void *, uint32_t, uint32_t, void *, void *, const GUID *, void **), 0, 0, alloc, 0, iid("IID_ID3D12GraphicsCommandList"), &list), "CreateCommandList");
    CALL(list, 9, HRESULT (MS *)(void *));
    uint32_t hd[4] = {2, 2, 0, 0}; OK(CALL(dev, 14, HRESULT (MS *)(void *, void *, const GUID *, void **), hd, iid("IID_ID3D12DescriptorHeap"), &heap), "CreateDescriptorHeap");
    OK(CALL(dev, 36, HRESULT (MS *)(void *, uint64_t, uint32_t, const GUID *, void **), 0, 0, iid("IID_ID3D12Fence"), &fence), "CreateFence");
    uint32_t inc = CALL(dev, 15, uint32_t (MS *)(void *, uint32_t), 2); uint64_t base; CALL(heap, 9, void (MS *)(void *, uint64_t *), &base);
    for (int i = 0; i < 2; i++) { OK(CALL(sc, 9, HRESULT (MS *)(void *, uint32_t, const GUID *, void **), i, iid("IID_ID3D12Resource"), &bufs[i]), "GetBuffer");
        CALL(dev, 20, void (MS *)(void *, void *, void *, uint64_t), bufs[i], 0, base + i * inc); }
    int frames = 0; uint64_t fv = 0; NSDate *end = [NSDate dateWithTimeIntervalSinceNow:argc > 2 ? atof(argv[2]) : 6];
    while ([end timeIntervalSinceNow] > 0 && win.visible) {
        NSEvent *e; while ((e = [NSApp nextEventMatchingMask:NSEventMaskAny untilDate:nil inMode:NSDefaultRunLoopMode dequeue:YES])) [NSApp sendEvent:e];
        uint32_t i = CALL(sc3, 36, uint32_t (MS *)(void *));
        CALL(alloc, 8, HRESULT (MS *)(void *)); CALL(list, 10, HRESULT (MS *)(void *, void *, void *), alloc, 0);
        struct { uint32_t type, flags; void *res; uint32_t sub, before, after, pad; } b = {0, 0, bufs[i], 0xffffffff, 0, 4};
        CALL(list, 26, void (MS *)(void *, uint32_t, void *), 1, &b);
        double t = frames / 60.0; float c[4] = {0.5f + 0.5f * sin(t), 0.5f + 0.5f * sin(t + 2.1), 0.5f + 0.5f * sin(t + 4.2), 1};
        CALL(list, 48, void (MS *)(void *, uint64_t, const float *, uint32_t, void *), base + i * inc, c, 0, 0);
        b.before = 4; b.after = 0; CALL(list, 26, void (MS *)(void *, uint32_t, void *), 1, &b);
        CALL(list, 9, HRESULT (MS *)(void *)); CALL(q, 10, void (MS *)(void *, uint32_t, void **), 1, &list);
        HRESULT pr = CALL(sc, 8, HRESULT (MS *)(void *, uint32_t, uint32_t), 1, 0);
        if (pr < 0) { printf("  Present failed hr=0x%08lx\n", (unsigned long)pr & 0xffffffff); return 1; }
        CALL(q, 14, HRESULT (MS *)(void *, void *, uint64_t), fence, ++fv);
        while (CALL(fence, 8, uint64_t (MS *)(void *)) < fv) usleep(200);
        frames++;
        if (frames == 120 && argc > 3) { char cmd[512]; snprintf(cmd, sizeof cmd, "screencapture -x -o -l%ld '%s'", (long)win.windowNumber, argv[3]); system(cmd); }
    }
    printf("  frames presented: %d, drawables handed to D3DMetal: %d, completions dispatched: %d\n", frames, drawables, dispatched);
    printf("%s\n", frames > 30 && drawables > 30 ? "SPIKE 3: D3DMetal presents D3D12 frames into an AppKit window, no Wine" : "SPIKE 3: present path incomplete");
    return 0;
} }
