// The performance overlay over the title's window, a HUD drawn with Core Graphics: frames and a
// frame-time graph (from Calvados, counted at each present: `overlay.rs`), CPU load
// (whole and by core), memory (the Mac's unified memory, the title's footprint), the GPU's
// load and memory (IOAccelerator statistics), temperatures (the SoC's sensors, IOHID), fans
// (the SMC) and storage throughput (IOBlockStorageDriver statistics). Refreshed twice a second
// on the main thread. Built with -fno-objc-arc, like appkit.m.
//
// Shortcuts (appkit.m's key monitor): F12 or ctrl-option-O shows or hides it (a fade);
// shift-F12 or ctrl-option-P moves it to the next corner; option-F12 or ctrl-option-M switches
// compact (frames and graph) and full. Corner and size are remembered (user defaults);
// CALVADOS_OVERLAY=0 starts it hidden.
#import <AppKit/AppKit.h>
#import <IOKit/IOKitLib.h>
#include <mach/mach.h>
#include <mach/processor_info.h>
#include <sys/sysctl.h>

// ---- frames, from Rust ----

typedef struct {
    double fps;           // presents a second, over the last half second
    double frame_ms;      // mean time between presents
    double worst_ms;      // longest time between presents
    unsigned long long frames;     // presents so far
    unsigned long long generated;  // of them, frames made by frame generation (none yet)
    unsigned int width, height;    // the size the title renders for
} CalvadosFrames;
extern void calvados_overlay_frames(CalvadosFrames *out);
extern unsigned int calvados_overlay_history(float *out, unsigned int most);

// ---- CPU ----

static processor_info_array_t prev_cpu;
static mach_msg_type_number_t prev_cpu_count;

static int cpu_loads(double *per_core, int most, double *total) {
    natural_t count = 0;
    processor_info_array_t info = NULL;
    mach_msg_type_number_t info_count = 0;
    if (host_processor_info(mach_host_self(), PROCESSOR_CPU_LOAD_INFO, &count, &info, &info_count) != KERN_SUCCESS) return 0;
    double busy_all = 0, all_all = 0;
    int n = (int)count < most ? (int)count : most;
    for (int i = 0; i < n; i++) {
        unsigned int *now = (unsigned int *)&info[CPU_STATE_MAX * i];
        unsigned int *was = prev_cpu ? (unsigned int *)&prev_cpu[CPU_STATE_MAX * i] : NULL;
        double user = now[CPU_STATE_USER] - (was ? was[CPU_STATE_USER] : 0);
        double sys = now[CPU_STATE_SYSTEM] - (was ? was[CPU_STATE_SYSTEM] : 0);
        double nice = now[CPU_STATE_NICE] - (was ? was[CPU_STATE_NICE] : 0);
        double idle = now[CPU_STATE_IDLE] - (was ? was[CPU_STATE_IDLE] : 0);
        double busy = user + sys + nice, all = busy + idle;
        per_core[i] = all > 0 ? 100.0 * busy / all : 0;
        busy_all += busy;
        all_all += all;
    }
    *total = all_all > 0 ? 100.0 * busy_all / all_all : 0;
    if (prev_cpu) vm_deallocate(mach_task_self(), (vm_address_t)prev_cpu, prev_cpu_count * sizeof(integer_t));
    prev_cpu = info;
    prev_cpu_count = info_count;
    return n;
}

// ---- memory ----

static void memory(double *used_gb, double *total_gb, double *title_gb) {
    uint64_t total = 0;
    size_t len = sizeof total;
    sysctlbyname("hw.memsize", &total, &len, NULL, 0);
    vm_statistics64_data_t vm;
    mach_msg_type_number_t n = HOST_VM_INFO64_COUNT;
    host_statistics64(mach_host_self(), HOST_VM_INFO64, (host_info64_t)&vm, &n);
    vm_size_t page = 0;
    host_page_size(mach_host_self(), &page);
    uint64_t used = ((uint64_t)vm.active_count + vm.wire_count + vm.compressor_page_count) * page;
    task_vm_info_data_t ti;
    mach_msg_type_number_t tn = TASK_VM_INFO_COUNT;
    uint64_t footprint = 0;
    if (task_info(mach_task_self(), TASK_VM_INFO, (task_info_t)&ti, &tn) == KERN_SUCCESS) footprint = ti.phys_footprint;
    *used_gb = used / 1073741824.0;
    *total_gb = total / 1073741824.0;
    *title_gb = footprint / 1073741824.0;
}

// ---- GPU ----

static void gpu(double *load, double *renderer, double *tiler, double *mem_gb) {
    *load = *renderer = *tiler = *mem_gb = -1;
    io_iterator_t it;
    if (IOServiceGetMatchingServices(kIOMainPortDefault, IOServiceMatching("IOAccelerator"), &it) != KERN_SUCCESS) return;
    io_object_t svc;
    while ((svc = IOIteratorNext(it))) {
        CFDictionaryRef stats = IORegistryEntryCreateCFProperty(svc, CFSTR("PerformanceStatistics"), kCFAllocatorDefault, 0);
        IOObjectRelease(svc);
        if (!stats) continue;
        NSDictionary *d = (NSDictionary *)stats;
        NSNumber *v;
        if ((v = d[@"Device Utilization %"])) *load = v.doubleValue;
        if ((v = d[@"Renderer Utilization %"])) *renderer = v.doubleValue;
        if ((v = d[@"Tiler Utilization %"])) *tiler = v.doubleValue;
        if ((v = d[@"In use system memory"])) *mem_gb = v.doubleValue / 1073741824.0;
        CFRelease(stats);
        if (*load >= 0) break;
    }
    IOObjectRelease(it);
}

// ---- temperatures (IOHID, the SoC's sensors) ----

typedef struct __IOHIDEventSystemClient *IOHIDEventSystemClientRef;
typedef struct __IOHIDServiceClient *IOHIDServiceClientRef;
typedef struct __IOHIDEvent *IOHIDEventRef;
extern IOHIDEventSystemClientRef IOHIDEventSystemClientCreate(CFAllocatorRef);
extern int IOHIDEventSystemClientSetMatching(IOHIDEventSystemClientRef, CFDictionaryRef);
extern CFArrayRef IOHIDEventSystemClientCopyServices(IOHIDEventSystemClientRef);
extern CFTypeRef IOHIDServiceClientCopyProperty(IOHIDServiceClientRef, CFStringRef);
extern IOHIDEventRef IOHIDServiceClientCopyEvent(IOHIDServiceClientRef, int64_t, int32_t, int64_t);
extern double IOHIDEventGetFloatValue(IOHIDEventRef, int32_t);
#define TEMPERATURE_EVENT 15

static IOHIDEventSystemClientRef hid;

static void temperatures(double *cpu, double *gpu_t, double *hottest) {
    *cpu = *gpu_t = *hottest = -1;
    if (!hid) {
        hid = IOHIDEventSystemClientCreate(kCFAllocatorDefault);
        if (!hid) return;
        NSDictionary *match = @{@"PrimaryUsagePage": @0xff00, @"PrimaryUsage": @5};
        IOHIDEventSystemClientSetMatching(hid, (CFDictionaryRef)match);
    }
    CFArrayRef services = IOHIDEventSystemClientCopyServices(hid);
    if (!services) return;
    double cpu_sum = 0, gpu_sum = 0;
    int cpu_n = 0, gpu_n = 0;
    for (CFIndex i = 0; i < CFArrayGetCount(services); i++) {
        IOHIDServiceClientRef s = (IOHIDServiceClientRef)CFArrayGetValueAtIndex(services, i);
        IOHIDEventRef e = IOHIDServiceClientCopyEvent(s, TEMPERATURE_EVENT, 0, 0);
        if (!e) continue;
        double t = IOHIDEventGetFloatValue(e, TEMPERATURE_EVENT << 16);
        CFRelease(e);
        if (t <= 0 || t > 150) continue;
        NSString *name = (NSString *)IOHIDServiceClientCopyProperty(s, CFSTR("Product"));
        if (t > *hottest) *hottest = t;
        // "PMU tdie*": the CPU dies; "PMU tdev*"/"GPU": the GPU's (names differ by chip).
        if ([name hasPrefix:@"PMU tdie"]) { cpu_sum += t; cpu_n++; }
        else if ([name containsString:@"GPU"] || [name hasPrefix:@"PMU tdev"]) { gpu_sum += t; gpu_n++; }
        [name release];
    }
    CFRelease(services);
    if (cpu_n) *cpu = cpu_sum / cpu_n;
    if (gpu_n) *gpu_t = gpu_sum / gpu_n;
}

// ---- fans (the SMC) ----

typedef struct {
    uint32_t key;
    struct { uint8_t major, minor, build, reserved; uint16_t release; } vers;
    struct { uint16_t version, length; uint32_t cpu, gpu, mem; } limit;
    struct { uint32_t size, type; uint8_t attributes; } info;
    uint8_t result, status, data8;
    uint32_t data32;
    uint8_t bytes[32];
} SMCKeyData;

static io_connect_t smc;

static uint32_t fourcc(const char *s) { return (uint32_t)s[0] << 24 | (uint32_t)s[1] << 16 | (uint32_t)s[2] << 8 | (uint32_t)s[3]; }

static int smc_read(const char *key, SMCKeyData *out) {
    if (!smc) {
        io_service_t svc = IOServiceGetMatchingService(kIOMainPortDefault, IOServiceMatching("AppleSMC"));
        if (!svc) return 0;
        kern_return_t r = IOServiceOpen(svc, mach_task_self(), 0, &smc);
        IOObjectRelease(svc);
        if (r != KERN_SUCCESS) { smc = 0; return 0; }
    }
    SMCKeyData in = {0}, info = {0};
    size_t size = sizeof info;
    in.key = fourcc(key);
    in.data8 = 9; // read key info
    if (IOConnectCallStructMethod(smc, 2, &in, sizeof in, &info, &size) != KERN_SUCCESS || info.result) return 0;
    in.info = info.info;
    in.data8 = 5; // read bytes
    size = sizeof *out;
    if (IOConnectCallStructMethod(smc, 2, &in, sizeof in, out, &size) != KERN_SUCCESS || out->result) return 0;
    out->info = info.info;
    return 1;
}

static double smc_number(const char *key) {
    SMCKeyData d;
    if (!smc_read(key, &d)) return -1;
    if (d.info.type == fourcc("flt ")) { float f; memcpy(&f, d.bytes, 4); return f; }
    if (d.info.type == fourcc("ui8 ")) return d.bytes[0];
    if (d.info.type == fourcc("fpe2")) return ((d.bytes[0] << 8) | d.bytes[1]) / 4.0;
    return -1;
}

static int fans(double *rpm, int most) {
    double n = smc_number("FNum");
    int count = n > 0 ? (int)n : 0;
    if (count > most) count = most;
    for (int i = 0; i < count; i++) {
        char key[5];
        snprintf(key, sizeof key, "F%dAc", i);
        rpm[i] = smc_number(key);
    }
    return count;
}

// ---- storage ----

static uint64_t prev_read, prev_written;
static NSTimeInterval prev_disk_at;

static void storage(double *read_mbs, double *write_mbs) {
    uint64_t read = 0, written = 0;
    io_iterator_t it;
    if (IOServiceGetMatchingServices(kIOMainPortDefault, IOServiceMatching("IOBlockStorageDriver"), &it) == KERN_SUCCESS) {
        io_object_t svc;
        while ((svc = IOIteratorNext(it))) {
            CFDictionaryRef stats = IORegistryEntryCreateCFProperty(svc, CFSTR("Statistics"), kCFAllocatorDefault, 0);
            IOObjectRelease(svc);
            if (!stats) continue;
            NSDictionary *d = (NSDictionary *)stats;
            read += [d[@"Bytes (Read)"] unsignedLongLongValue];
            written += [d[@"Bytes (Write)"] unsignedLongLongValue];
            CFRelease(stats);
        }
        IOObjectRelease(it);
    }
    NSTimeInterval now = [NSDate timeIntervalSinceReferenceDate];
    double dt = prev_disk_at > 0 ? now - prev_disk_at : 0;
    *read_mbs = dt > 0 ? (read - prev_read) / dt / 1048576.0 : 0;
    *write_mbs = dt > 0 ? (written - prev_written) / dt / 1048576.0 : 0;
    prev_read = read;
    prev_written = written;
    prev_disk_at = now;
}

// ---- the HUD ----

#define SERIES 60
typedef struct { double v[SERIES]; int n; } Series;

static void push(Series *s, double v) {
    if (s->n == SERIES) { memmove(s->v, s->v + 1, (SERIES - 1) * sizeof(double)); s->n = SERIES - 1; }
    s->v[s->n++] = v;
}

static struct {
    CalvadosFrames f;
    float hist[240];
    int hist_n;
    double cores[64];
    int n_cores;
    double cpu, used, total, title, g_load, g_render, g_tiler, g_mem, t_cpu, t_gpu, t_hot, rd, wr;
    double rpm[4];
    int n_fans;
    Series cpu_s, gpu_s, mem_s, disk_s;
} S;

static NSPanel *panel;
static NSView *hud;
static int corner;   // 0 top left, 1 top right, 2 bottom left, 3 bottom right
static BOOL compact;
static unsigned ticks;

static const CGFloat W = 380, PAD = 14, COMPACT_H = 140, FULL_H = 436;

static NSColor *rgb(double r, double g, double b, double a) { return [NSColor colorWithSRGBRed:r green:g blue:b alpha:a]; }
static NSColor *good(void) { return rgb(0.35, 0.90, 0.55, 1); }
static NSColor *warn(void) { return rgb(1.00, 0.76, 0.28, 1); }
static NSColor *bad(void) { return rgb(1.00, 0.38, 0.35, 1); }
static NSColor *dim(void) { return rgb(1, 1, 1, 0.55); }
static NSColor *fps_color(double fps) { return fps >= 55 ? good() : fps >= 28 ? warn() : bad(); }
static NSColor *load_color(double p) { return p < 60 ? good() : p < 85 ? warn() : bad(); }
static NSColor *temp_color(double t) { return t < 0 ? dim() : t < 70 ? good() : t < 90 ? warn() : bad(); }

static void text(NSString *s, CGFloat x, CGFloat y, CGFloat size, NSFontWeight weight, NSColor *color, BOOL right) {
    NSDictionary *a = @{NSFontAttributeName: [NSFont monospacedDigitSystemFontOfSize:size weight:weight],
                        NSForegroundColorAttributeName: color};
    if (right) x -= [s sizeWithAttributes:a].width;
    [s drawAtPoint:NSMakePoint(x, y) withAttributes:a];
}

static void rounded(NSRect r, CGFloat radius, NSColor *c) {
    [c setFill];
    [[NSBezierPath bezierPathWithRoundedRect:r xRadius:radius yRadius:radius] fill];
}

static void gauge(NSRect r, double fraction, NSColor *c) {
    rounded(r, r.size.height / 2, rgb(1, 1, 1, 0.10));
    if (fraction <= 0) return;
    if (fraction > 1) fraction = 1;
    NSRect f = r;
    f.size.width = MAX(r.size.height, r.size.width * fraction);
    rounded(f, r.size.height / 2, c);
}

// A line of `n` values in `r`, 0..top, filled beneath.
static void spark(NSRect r, const double *v, int n, double top, NSColor *c) {
    if (n < 2 || top <= 0) return;
    NSBezierPath *line = [NSBezierPath bezierPath];
    for (int i = 0; i < n; i++) {
        double x = NSMinX(r) + r.size.width * i / (n - 1);
        double y = NSMaxY(r) - r.size.height * MIN(v[i] / top, 1.0);
        if (i == 0) [line moveToPoint:NSMakePoint(x, y)]; else [line lineToPoint:NSMakePoint(x, y)];
    }
    NSBezierPath *fill = [[line copy] autorelease];
    [fill lineToPoint:NSMakePoint(NSMaxX(r), NSMaxY(r))];
    [fill lineToPoint:NSMakePoint(NSMinX(r), NSMaxY(r))];
    [fill closePath];
    [[c colorWithAlphaComponent:0.18] setFill];
    [fill fill];
    [c setStroke];
    line.lineWidth = 1.5;
    line.lineJoinStyle = NSLineJoinStyleRound;
    [line stroke];
}

static NSString *temp_text(double t) { return t < 0 ? @"--" : [NSString stringWithFormat:@"%.0f°C", t]; }

// A section: its title, the figure on the right (and a temperature), a gauge, a history line.
static CGFloat section(CGFloat y, NSString *title, NSString *figure, NSColor *color, double fraction, double temp_c,
                       Series *history) {
    text(title, PAD, y, 10, NSFontWeightSemibold, dim(), NO);
    CGFloat right = W - PAD;
    if (temp_c > -2) {
        text(temp_text(temp_c), right, y - 1, 12, NSFontWeightSemibold, temp_color(temp_c), YES);
        right -= 54;
    }
    text(figure, right, y - 2, 14, NSFontWeightBold, color, YES);
    y += 20;
    gauge(NSMakeRect(PAD, y, 200, 7), fraction, color);
    if (history) {
        double v[SERIES];
        for (int i = 0; i < history->n; i++) v[i] = history->v[i];
        spark(NSMakeRect(PAD + 214, y - 10, W - 2 * PAD - 214, 22), v, history->n, 100, color);
    }
    return y + 18;
}

static void draw_hud(NSRect bounds) {
    (void)bounds;
    CalvadosFrames *f = &S.f;
    NSColor *fc = fps_color(f->fps);
    // Frames.
    text([NSString stringWithFormat:@"%.0f", f->fps], PAD, 6, 38, NSFontWeightHeavy, fc, NO);
    text(@"FPS", PAD + 4 + (f->fps >= 100 ? 70 : f->fps >= 10 ? 48 : 26), 30, 11, NSFontWeightBold, fc, NO);
    text([NSString stringWithFormat:@"%.1f ms", f->frame_ms], W - PAD, 12, 15, NSFontWeightBold, rgb(1, 1, 1, 0.92), YES);
    text([NSString stringWithFormat:@"worst %.1f ms", f->worst_ms], W - PAD, 32, 11, NSFontWeightMedium, dim(), YES);
    text([NSString stringWithFormat:@"%u×%u   %llu real · %llu generated · %llu total", f->width, f->height,
          f->frames - f->generated, f->generated, f->frames], PAD, 52, 10, NSFontWeightMedium, dim(), NO);
    // Frame-time graph, 60 and 30 fps marked.
    NSRect g = NSMakeRect(PAD, 70, W - 2 * PAD, 58);
    rounded(g, 8, rgb(0, 0, 0, 0.28));
    double top = 50;
    for (int i = 0; i < S.hist_n; i++) top = MAX(top, MIN(S.hist[i] * 1.15, 150.0));
    for (int k = 0; k < 2; k++) {
        double ms = k ? 33.3 : 16.7;
        CGFloat y = NSMaxY(g) - g.size.height * ms / top;
        NSBezierPath *l = [NSBezierPath bezierPath];
        [l moveToPoint:NSMakePoint(NSMinX(g) + 4, y)];
        [l lineToPoint:NSMakePoint(NSMaxX(g) - 24, y)];
        CGFloat dash[] = {3, 3};
        [l setLineDash:dash count:2 phase:0];
        [rgb(1, 1, 1, 0.22) setStroke];
        [l stroke];
        text(k ? @"30" : @"60", NSMaxX(g) - 4, y - 7, 9, NSFontWeightMedium, rgb(1, 1, 1, 0.45), YES);
    }
    double v[240];
    for (int i = 0; i < S.hist_n; i++) v[i] = S.hist[i];
    NSRect plot = NSInsetRect(g, 2, 4);
    plot.size.width -= 22; // the 60/30 labels' gutter
    spark(plot, v, S.hist_n, top, fc);
    if (compact) return;

    CGFloat y = 142;
    y = section(y, @"CPU", [NSString stringWithFormat:@"%.0f%%", S.cpu], load_color(S.cpu), S.cpu / 100, S.t_cpu, &S.cpu_s);
    // Per-core bars.
    if (S.n_cores > 0) {
        CGFloat gap = 3, bw = (W - 2 * PAD - gap * (S.n_cores - 1)) / S.n_cores, h = 26;
        for (int i = 0; i < S.n_cores; i++) {
            NSRect b = NSMakeRect(PAD + i * (bw + gap), y, bw, h);
            rounded(b, 2, rgb(1, 1, 1, 0.08));
            double p = S.cores[i] / 100;
            NSRect fill = NSMakeRect(b.origin.x, NSMaxY(b) - h * p, bw, h * p);
            if (p > 0.01) rounded(fill, 2, load_color(S.cores[i]));
        }
        y += h + 12;
    }
    NSString *gpu_figure = S.g_load < 0 ? @"--" : [NSString stringWithFormat:@"%.0f%%", S.g_load];
    y = section(y, @"GPU", gpu_figure, load_color(S.g_load), S.g_load / 100, S.t_gpu, &S.gpu_s);
    text([NSString stringWithFormat:@"renderer %.0f%%  ·  tiler %.0f%%  ·  %.1f GB in use", MAX(S.g_render, 0),
          MAX(S.g_tiler, 0), MAX(S.g_mem, 0)], PAD, y - 6, 10, NSFontWeightMedium, dim(), NO);
    y += 14;
    double mem = S.total > 0 ? 100 * S.used / S.total : 0;
    y = section(y, @"UNIFIED MEMORY", [NSString stringWithFormat:@"%.1f / %.0f GB", S.used, S.total], load_color(mem),
                mem / 100, -9, &S.mem_s);
    text([NSString stringWithFormat:@"title %.1f GB  ·  GPU %.1f GB", S.title, MAX(S.g_mem, 0)], PAD, y - 6, 10,
         NSFontWeightMedium, dim(), NO);
    y += 18;
    // System: fans, the hottest sensor, storage.
    text(@"SYSTEM", PAD, y, 10, NSFontWeightSemibold, dim(), NO);
    y += 16;
    NSMutableString *fan = [NSMutableString string];
    if (S.n_fans == 0) [fan appendString:@"no fan"];
    for (int i = 0; i < S.n_fans; i++) [fan appendFormat:@"%@%.0f rpm", i ? @"  " : @"", S.rpm[i]];
    text([NSString stringWithFormat:@"fan %@", fan], PAD, y, 12, NSFontWeightMedium, rgb(1, 1, 1, 0.9), NO);
    text([NSString stringWithFormat:@"hottest %@", temp_text(S.t_hot)], W - PAD, y, 12, NSFontWeightMedium,
         temp_color(S.t_hot), YES);
    y += 18;
    text([NSString stringWithFormat:@"disk ↓ %.1f MB/s   ↑ %.1f MB/s", S.rd, S.wr], PAD, y, 12, NSFontWeightMedium,
         rgb(1, 1, 1, 0.9), NO);
    double dv[SERIES];
    double dtop = 10;
    for (int i = 0; i < S.disk_s.n; i++) { dv[i] = S.disk_s.v[i]; dtop = MAX(dtop, dv[i] * 1.2); }
    spark(NSMakeRect(PAD + 230, y - 2, W - 2 * PAD - 230, 16), dv, S.disk_s.n, dtop, rgb(0.45, 0.75, 1, 1));
    y += 24;
    text(@"F12 or ⌃⌥O hide  ·  ⇧F12 / ⌃⌥P move  ·  ⌥F12 / ⌃⌥M compact", PAD, y, 9, NSFontWeightMedium,
         rgb(1, 1, 1, 0.38), NO);
}

@interface CalvadosHUD : NSView
@end
@implementation CalvadosHUD
- (BOOL)isFlipped { return YES; }
- (void)drawRect:(NSRect)r { (void)r; draw_hud(self.bounds); }
@end

static void gather(BOOL system) {
    calvados_overlay_frames(&S.f);
    S.hist_n = (int)calvados_overlay_history(S.hist, 240);
    if (!system) return;
    S.n_cores = cpu_loads(S.cores, 64, &S.cpu);
    memory(&S.used, &S.total, &S.title);
    gpu(&S.g_load, &S.g_render, &S.g_tiler, &S.g_mem);
    temperatures(&S.t_cpu, &S.t_gpu, &S.t_hot);
    S.n_fans = fans(S.rpm, 4);
    storage(&S.rd, &S.wr);
    push(&S.cpu_s, S.cpu);
    push(&S.gpu_s, MAX(S.g_load, 0));
    push(&S.mem_s, S.total > 0 ? 100 * S.used / S.total : 0);
    push(&S.disk_s, S.rd + S.wr);
}

static void place(void) {
    NSWindow *parent = panel.parentWindow;
    CGFloat h = compact ? COMPACT_H : FULL_H;
    [panel setContentSize:NSMakeSize(W, h)];
    hud.frame = NSMakeRect(0, 0, W, h);
    if (!parent) return;
    NSRect c = [parent contentRectForFrameRect:parent.frame];
    CGFloat m = 14;
    CGFloat x = (corner & 1) ? NSMaxX(c) - W - m : NSMinX(c) + m;
    CGFloat top = (corner & 2) ? NSMinY(c) + m + h : NSMaxY(c) - m;
    [panel setFrameTopLeftPoint:NSMakePoint(x, top)];
}

static void tick(void) {
    if (!panel || !panel.visible) return;
    gather(ticks++ % 2 == 0);
    place();
    [hud setNeedsDisplay:YES];
}

// Main thread, once the title's window exists: the HUD as its child window.
void calvados_overlay_attach(NSWindow *window) {
    if (panel) return;
    NSUserDefaults *d = [NSUserDefaults standardUserDefaults];
    corner = (int)[d integerForKey:@"CalvadosOverlayCorner"] & 3;
    compact = [d boolForKey:@"CalvadosOverlayCompact"];
    panel = [[NSPanel alloc] initWithContentRect:NSMakeRect(0, 0, W, FULL_H)
                                       styleMask:NSWindowStyleMaskBorderless | NSWindowStyleMaskNonactivatingPanel
                                         backing:NSBackingStoreBuffered
                                           defer:NO];
    panel.opaque = NO;
    panel.backgroundColor = [NSColor clearColor];
    panel.ignoresMouseEvents = YES;
    panel.hasShadow = YES;
    NSVisualEffectView *glass = [[NSVisualEffectView alloc] initWithFrame:NSMakeRect(0, 0, W, FULL_H)];
    glass.material = NSVisualEffectMaterialHUDWindow;
    glass.blendingMode = NSVisualEffectBlendingModeBehindWindow;
    glass.state = NSVisualEffectStateActive;
    glass.appearance = [NSAppearance appearanceNamed:NSAppearanceNameDarkAqua];
    glass.wantsLayer = YES;
    glass.layer.cornerRadius = 14;
    glass.layer.masksToBounds = YES;
    glass.autoresizingMask = NSViewWidthSizable | NSViewHeightSizable;
    panel.contentView = glass;
    hud = [[CalvadosHUD alloc] initWithFrame:glass.bounds];
    hud.autoresizingMask = NSViewWidthSizable | NSViewHeightSizable;
    [glass addSubview:hud];
    [window addChildWindow:panel ordered:NSWindowAbove];
    const char *on = getenv("CALVADOS_OVERLAY");
    if (on && on[0] == '0') [panel orderOut:nil];
    gather(YES);
    place();
    [NSTimer scheduledTimerWithTimeInterval:0.25 repeats:YES block:^(NSTimer *t) { (void)t; tick(); }];
}

// Main thread: shows or hides the HUD, with a fade.
void calvados_overlay_toggle(void) {
    if (!panel) return;
    if (panel.visible) {
        [NSAnimationContext runAnimationGroup:^(NSAnimationContext *c) {
            c.duration = 0.15;
            panel.animator.alphaValue = 0;
        } completionHandler:^{ [panel orderOut:nil]; panel.alphaValue = 1; }];
    } else {
        panel.alphaValue = 0;
        [panel.parentWindow addChildWindow:panel ordered:NSWindowAbove];
        [panel orderFront:nil];
        gather(YES);
        place();
        [hud setNeedsDisplay:YES];
        [NSAnimationContext runAnimationGroup:^(NSAnimationContext *c) {
            c.duration = 0.15;
            panel.animator.alphaValue = 1;
        } completionHandler:nil];
    }
}

// Main thread: the HUD to the next corner (remembered).
void calvados_overlay_next_corner(void) {
    corner = (corner + 1) & 3;
    [[NSUserDefaults standardUserDefaults] setInteger:corner forKey:@"CalvadosOverlayCorner"];
    if (panel) place();
}

// Main thread: compact (frames and graph) or full (remembered).
void calvados_overlay_toggle_compact(void) {
    compact = !compact;
    [[NSUserDefaults standardUserDefaults] setBool:compact forKey:@"CalvadosOverlayCompact"];
    if (panel) { place(); [hud setNeedsDisplay:YES]; }
}
