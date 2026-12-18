// Gaming performance overlay over the title's window, drawn with Core Graphics (inspired by
// Apple Metal Performance HUD / MangoHud). Built with -fno-objc-arc, like appkit.m.
//
// Three unobtrusive HUD modes (cycled with option-F12 or ctrl-option-M):
//   0 = Horizontal HUD Bar (default: single 28 pt translucent strip along the picture edge)
//   1 = Minimal FPS Pill   (FPS, frame time, and live micro-graph only)
//   2 = Detailed HUD       (compact 224 pt vertical column: FPS/1% low/graph, GPU, CPU, RAM, fan, disk)
//
// Shortcuts (appkit.m's key monitor):
//   F12 or ctrl-option-O        show / hide (fade)
//   shift-F12 or ctrl-option-P  move to next corner (TL -> TR -> BL -> BR)
//   option-F12 or ctrl-option-M cycle HUD mode (Bar -> Minimal -> Detailed)
// Mode and corner are remembered in user defaults; CALVADOS_OVERLAY=0 starts hidden.
#import <AppKit/AppKit.h>
#import <IOKit/IOKitLib.h>
#import <QuartzCore/CAMetalLayer.h>
#include <mach/mach.h>
#include <mach/processor_info.h>
#include <sys/sysctl.h>

// ---- frames, from Rust ----

typedef struct {
    double fps;           // continuous real FPS (accurate from sub-1 FPS to 1000+ FPS)
    double low1_fps;      // 1% low FPS over recent frames
    double frame_ms;      // average frame time (ms)
    double last_ms;       // most recent frame time (ms)
    double worst_ms;      // worst recent frame time (ms)
    unsigned long long frames;     // presents so far
    unsigned long long generated;  // generated frames (MetalFX future)
    unsigned int width, height;    // render resolution
} CalvadosFrames;
extern void calvados_overlay_frames(CalvadosFrames *out);
extern unsigned int calvados_overlay_history(float *out, unsigned int most);
extern NSRect calvados_picture_rect(NSRect containerBounds);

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
        uint32_t *now = (uint32_t *)&info[CPU_STATE_MAX * i];
        uint32_t *was = prev_cpu ? (uint32_t *)&prev_cpu[CPU_STATE_MAX * i] : NULL;
        double user = (uint32_t)(now[CPU_STATE_USER] - (was ? was[CPU_STATE_USER] : 0));
        double sys  = (uint32_t)(now[CPU_STATE_SYSTEM] - (was ? was[CPU_STATE_SYSTEM] : 0));
        double nice = (uint32_t)(now[CPU_STATE_NICE] - (was ? was[CPU_STATE_NICE] : 0));
        double idle = (uint32_t)(now[CPU_STATE_IDLE] - (was ? was[CPU_STATE_IDLE] : 0));
        double busy = user + sys + nice, all = busy + idle;
        if (per_core) per_core[i] = all > 0 ? 100.0 * busy / all : 0;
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

// The machine's load for the log (`overlay.rs` asks every 5 s, from its own thread):
// GPU busy %, CPU total % and each core's %, against the last call (own counters, apart
// from the HUD's). Cores are in macOS's order (on M-series: efficiency, then performance).
int calvados_load_report(double *per_core, int most, double *cpu_total, double *gpu_load) {
    static processor_info_array_t was = NULL;
    static mach_msg_type_number_t was_count = 0;
    natural_t count = 0;
    processor_info_array_t info = NULL;
    mach_msg_type_number_t info_count = 0;
    double r, t, m;
    gpu(gpu_load, &r, &t, &m);
    *cpu_total = -1;
    if (host_processor_info(mach_host_self(), PROCESSOR_CPU_LOAD_INFO, &count, &info, &info_count) != KERN_SUCCESS) return 0;
    int n = (int)count < most ? (int)count : most;
    double busy_all = 0, all_all = 0;
    for (int i = 0; i < n; i++) {
        uint32_t *now = (uint32_t *)&info[CPU_STATE_MAX * i];
        uint32_t *pv = was ? (uint32_t *)&was[CPU_STATE_MAX * i] : NULL;
        double busy = (uint32_t)(now[CPU_STATE_USER] - (pv ? pv[CPU_STATE_USER] : 0))
                    + (uint32_t)(now[CPU_STATE_SYSTEM] - (pv ? pv[CPU_STATE_SYSTEM] : 0))
                    + (uint32_t)(now[CPU_STATE_NICE] - (pv ? pv[CPU_STATE_NICE] : 0));
        double idle = (uint32_t)(now[CPU_STATE_IDLE] - (pv ? pv[CPU_STATE_IDLE] : 0));
        per_core[i] = busy + idle > 0 ? 100.0 * busy / (busy + idle) : 0;
        busy_all += busy;
        all_all += busy + idle;
    }
    *cpu_total = all_all > 0 ? 100.0 * busy_all / all_all : 0;
    if (was) vm_deallocate(mach_task_self(), (vm_address_t)was, was_count * sizeof(integer_t));
    was = info;
    was_count = info_count;
    return n;
}

// ---- temperatures (IOHID, SoC sensors) ----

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
        if ([name hasPrefix:@"PMU tdie"]) { cpu_sum += t; cpu_n++; }
        else if ([name containsString:@"GPU"] || [name hasPrefix:@"PMU tdev"]) { gpu_sum += t; gpu_n++; }
        [name release];
    }
    CFRelease(services);
    if (cpu_n) *cpu = cpu_sum / cpu_n;
    if (gpu_n) *gpu_t = gpu_sum / gpu_n;
}

// ---- fans (SMC) ----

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
    in.data8 = 9;
    if (IOConnectCallStructMethod(smc, 2, &in, sizeof in, &info, &size) != KERN_SUCCESS || info.result) return 0;
    in.info = info.info;
    in.data8 = 5;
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
    *read_mbs = (dt > 0 && read >= prev_read) ? (read - prev_read) / dt / 1048576.0 : 0;
    *write_mbs = (dt > 0 && written >= prev_written) ? (written - prev_written) / dt / 1048576.0 : 0;
    prev_read = read;
    prev_written = written;
    prev_disk_at = now;
}

// ---- HUD state ----

static struct {
    CalvadosFrames f;
    float hist[240];
    int hist_n;
    double cpu, used, total, title, g_load, g_render, g_tiler, g_mem, t_cpu, t_gpu, t_hot, rd, wr;
    double rpm[4];
    int n_fans;
} S;

static NSView *hud;
static int corner; // 0 top-left, 1 top-right, 2 bottom-left, 3 bottom-right
static int mode;   // 0 horizontal bar (default), 1 minimal FPS pill, 2 detailed vertical HUD
static unsigned ticks;

// ---- typography & palette ----

static NSColor *rgb(double r, double g, double b, double a) {
    return [NSColor colorWithSRGBRed:r green:g blue:b alpha:a];
}
static NSColor *c_good(void)   { return rgb(0.30, 0.93, 0.56, 1.0); }
static NSColor *c_warn(void)   { return rgb(1.00, 0.78, 0.26, 1.0); }
static NSColor *c_bad(void)    { return rgb(1.00, 0.36, 0.36, 1.0); }
static NSColor *c_cyan(void)   { return rgb(0.42, 0.86, 1.00, 1.0); }
static NSColor *c_white(void)  { return rgb(0.96, 0.97, 0.99, 0.96); }
static NSColor *c_label(void)  { return rgb(0.74, 0.78, 0.84, 0.78); }
static NSColor *c_dim(void)    { return rgb(0.66, 0.70, 0.76, 0.58); }
static NSColor *fps_color(double fps)  { return fps >= 55 ? c_good() : fps >= 28 ? c_warn() : c_bad(); }
static NSColor *temp_color(double t)   { return t < 0 ? c_dim() : t < 72 ? c_good() : t < 88 ? c_warn() : c_bad(); }
static NSColor *mem_color(double pct)  { return pct < 80 ? c_white() : pct < 92 ? c_warn() : c_bad(); }

static NSShadow *hud_shadow(void) {
    static NSShadow *sh;
    if (!sh) {
        sh = [[NSShadow alloc] init];
        sh.shadowColor = rgb(0, 0, 0, 0.85);
        sh.shadowOffset = NSMakeSize(0, -0.5);
        sh.shadowBlurRadius = 2.0;
    }
    return sh;
}

static NSDictionary *attrs(CGFloat size, NSFontWeight weight, NSColor *color) {
    NSFont *font = [NSFont monospacedSystemFontOfSize:size weight:weight];
    if (!font) font = [NSFont systemFontOfSize:size weight:weight];
    if (!font) font = [NSFont systemFontOfSize:size];
    NSColor *fg = color ? color : [NSColor whiteColor];
    return @{
        NSFontAttributeName: font,
        NSForegroundColorAttributeName: fg,
        NSShadowAttributeName: hud_shadow(),
    };
}

static CGFloat draw_str(NSString *s, CGFloat x, CGFloat y, CGFloat size, NSFontWeight weight, NSColor *color) {
    NSDictionary *a = attrs(size, weight, color);
    [s drawAtPoint:NSMakePoint(x, y) withAttributes:a];
    return [s sizeWithAttributes:a].width;
}

static void draw_str_right(NSString *s, CGFloat right_x, CGFloat y, CGFloat size, NSFontWeight weight, NSColor *color) {
    NSDictionary *a = attrs(size, weight, color);
    CGFloat w = [s sizeWithAttributes:a].width;
    [s drawAtPoint:NSMakePoint(right_x - w, y) withAttributes:a];
}

static NSString *fmt_fps(double fps) {
    if (fps < 0.05) return @"0.0";
    if (fps < 10.0) return [NSString stringWithFormat:@"%.1f", fps];
    if (fps < 100.0) return [NSString stringWithFormat:@"%.1f", fps];
    return [NSString stringWithFormat:@"%.0f", fps];
}

static NSString *fmt_ms(double ms) {
    if (ms < 0.05) return @"--";
    if (ms >= 100.0) return [NSString stringWithFormat:@"%.0fms", ms];
    return [NSString stringWithFormat:@"%.1fms", ms];
}

static void draw_backdrop(NSRect bounds, CGFloat radius, double alpha) {
    NSBezierPath *bg = [NSBezierPath bezierPathWithRoundedRect:NSInsetRect(bounds, 0.5, 0.5) xRadius:radius yRadius:radius];
    [rgb(0.03, 0.04, 0.06, alpha) setFill];
    [bg fill];
    [rgb(1.0, 1.0, 1.0, 0.14) setStroke];
    bg.lineWidth = 0.75;
    [bg stroke];
}

static void draw_vdiv(CGFloat x, CGFloat y0, CGFloat y1) {
    NSBezierPath *p = [NSBezierPath bezierPath];
    [p moveToPoint:NSMakePoint(x, y0)];
    [p lineToPoint:NSMakePoint(x, y1)];
    [rgb(1.0, 1.0, 1.0, 0.15) setStroke];
    p.lineWidth = 0.75;
    [p stroke];
}

static void draw_hdiv(CGFloat x0, CGFloat x1, CGFloat y) {
    NSBezierPath *p = [NSBezierPath bezierPath];
    [p moveToPoint:NSMakePoint(x0, y)];
    [p lineToPoint:NSMakePoint(x1, y)];
    [rgb(1.0, 1.0, 1.0, 0.10) setStroke];
    p.lineWidth = 0.75;
    [p stroke];
}

// Crisp frametime trace from `S.hist` (last `take` samples) inside `r`.
static void draw_frametime_graph(NSRect r, int take, NSColor *color, BOOL refs) {
    NSBezierPath *box = [NSBezierPath bezierPathWithRoundedRect:r xRadius:3 yRadius:3];
    [rgb(0, 0, 0, 0.28) setFill];
    [box fill];
    int n = S.hist_n < take ? S.hist_n : take;
    int off = S.hist_n - n;
    double top = 36.0;
    for (int i = 0; i < n; i++) {
        double v = S.hist[off + i];
        if (v > top) top = v;
    }
    top = MIN(top * 1.15, 200.0);
    if (top < 36.0) top = 36.0;

    if (refs) {
        CGFloat dash[] = {2.5, 2.5};
        for (int k = 0; k < 2; k++) {
            double ms = k ? 33.3 : 16.7;
            if (ms > top * 0.92) continue;
            CGFloat gy = NSMaxY(r) - r.size.height * (ms / top);
            NSBezierPath *l = [NSBezierPath bezierPath];
            [l moveToPoint:NSMakePoint(NSMinX(r) + 2, gy)];
            [l lineToPoint:NSMakePoint(NSMaxX(r) - 22, gy)];
            [l setLineDash:dash count:2 phase:0];
            [rgb(1, 1, 1, 0.16) setStroke];
            l.lineWidth = 0.75;
            [l stroke];
            draw_str_right(k ? @"30" : @"60", NSMaxX(r) - 3, gy - 5.5, 8.0, NSFontWeightMedium, c_dim());
        }
    }
    if (n < 2) return;
    NSRect plot = NSInsetRect(r, 2, 2);
    if (refs) plot.size.width -= 20;
    NSBezierPath *line = [NSBezierPath bezierPath];
    for (int i = 0; i < n; i++) {
        double v = MIN((double)S.hist[off + i], top);
        double x = NSMinX(plot) + plot.size.width * i / (n - 1);
        double y = NSMaxY(plot) - plot.size.height * (v / top);
        if (i == 0) [line moveToPoint:NSMakePoint(x, y)];
        else [line lineToPoint:NSMakePoint(x, y)];
    }
    NSBezierPath *fill = [[line copy] autorelease];
    [fill lineToPoint:NSMakePoint(NSMaxX(plot), NSMaxY(plot))];
    [fill lineToPoint:NSMakePoint(NSMinX(plot), NSMaxY(plot))];
    [fill closePath];
    [[color colorWithAlphaComponent:0.16] setFill];
    [fill fill];
    [color setStroke];
    line.lineWidth = 1.25;
    line.lineJoinStyle = NSLineJoinStyleRound;
    [line stroke];
}

// ---- Mode 0: Sleek Horizontal Gaming Bar (28 pt tall) ----

static CGFloat measure_str(NSString *s, CGFloat size, NSFontWeight weight) {
    return [s sizeWithAttributes:attrs(size, weight, c_white())].width;
}

static CGSize hud_size_for_mode(int m, CGFloat max_w) {
    if (m == 1) return NSMakeSize(198, 26);
    if (m == 2) return NSMakeSize(228, 224);
    // Measure exact horizontal bar width so there is zero empty padding on the right.
    CalvadosFrames *f = &S.f;
    CGFloat x = 10;
    x += measure_str(@"D3DMetal", 10.5, NSFontWeightBold) + 6;
    if (f->width > 0 && f->height > 0) {
        x += measure_str([NSString stringWithFormat:@"%u×%u", f->width, f->height], 9.5, NSFontWeightMedium) + 8;
    } else {
        x += 4;
    }
    x += 9;
    x += measure_str(fmt_fps(f->fps), 11.5, NSFontWeightHeavy) + 3;
    x += measure_str(@"FPS", 9.0, NSFontWeightSemibold) + 8;
    x += measure_str(@"1%", 9.0, NSFontWeightMedium) + 3;
    x += measure_str(fmt_fps(f->low1_fps), 10.0, NSFontWeightSemibold) + 8;
    x += measure_str(fmt_ms(f->frame_ms), 10.5, NSFontWeightSemibold) + 8;
    x += 56 + 9 + 9;
    x += measure_str(@"GPU", 9.0, NSFontWeightBold) + 4;
    NSString *gl = S.g_load < 0 ? @"--" : [NSString stringWithFormat:@"%2.0f%%", S.g_load];
    x += measure_str(gl, 10.5, NSFontWeightBold) + 5;
    if (S.t_gpu > 0) x += measure_str([NSString stringWithFormat:@"%.0f°", S.t_gpu], 10.0, NSFontWeightSemibold) + 5;
    if (S.g_mem > 0) x += measure_str([NSString stringWithFormat:@"%.1fG", S.g_mem], 9.5, NSFontWeightMedium) + 6;
    x += 9;
    x += measure_str(@"CPU", 9.0, NSFontWeightBold) + 4;
    x += measure_str([NSString stringWithFormat:@"%2.0f%%", S.cpu], 10.5, NSFontWeightBold) + 5;
    if (S.t_cpu > 0) x += measure_str([NSString stringWithFormat:@"%.0f°", S.t_cpu], 10.0, NSFontWeightSemibold) + 6;
    x += 9;
    x += measure_str(@"RAM", 9.0, NSFontWeightBold) + 4;
    x += measure_str([NSString stringWithFormat:@"%.1f/%.0fG", S.title > 0.1 ? S.title : S.used, S.total], 10.0, NSFontWeightSemibold);
    CGFloat want = ceil(x + 11);
    if (max_w > 0 && want > max_w - 20) want = MAX(360, max_w - 20);
    return NSMakeSize(want, 28);
}

static void draw_bar(NSRect b) {
    draw_backdrop(b, 7, 0.62);
    CalvadosFrames *f = &S.f;
    NSColor *fc = fps_color(f->fps);
    CGFloat x = 10, ty = 7, sm_y = 8;

    // API + resolution
    x += draw_str(@"D3DMetal", x, ty, 10.5, NSFontWeightBold, c_cyan()) + 6;
    if (f->width > 0 && f->height > 0 && b.size.width >= 480) {
        x += draw_str([NSString stringWithFormat:@"%u×%u", f->width, f->height], x, sm_y, 9.5, NSFontWeightMedium, c_dim()) + 8;
    } else {
        x += 4;
    }
    draw_vdiv(x, 6, b.size.height - 6);
    x += 9;

    // FPS + 1% low + frametime + micro-graph
    x += draw_str(fmt_fps(f->fps), x, ty - 0.5, 11.5, NSFontWeightHeavy, fc) + 3;
    x += draw_str(@"FPS", x, sm_y, 9.0, NSFontWeightSemibold, fc) + 8;
    if (b.size.width >= 520) {
        x += draw_str(@"1%", x, sm_y, 9.0, NSFontWeightMedium, c_dim()) + 3;
        x += draw_str(fmt_fps(f->low1_fps), x, ty, 10.0, NSFontWeightSemibold, c_label()) + 8;
    }
    x += draw_str(fmt_ms(f->frame_ms), x, ty, 10.5, NSFontWeightSemibold, c_white()) + 8;
    draw_frametime_graph(NSMakeRect(x, 5, 56, 18), 60, fc, NO);
    x += 56 + 9;
    draw_vdiv(x, 6, b.size.height - 6);
    x += 9;

    // GPU
    x += draw_str(@"GPU", x, sm_y, 9.0, NSFontWeightBold, c_label()) + 4;
    NSString *gl = S.g_load < 0 ? @"--" : [NSString stringWithFormat:@"%2.0f%%", S.g_load];
    x += draw_str(gl, x, ty, 10.5, NSFontWeightBold, c_cyan()) + 5;
    if (S.t_gpu > 0) {
        x += draw_str([NSString stringWithFormat:@"%.0f°", S.t_gpu], x, ty, 10.0, NSFontWeightSemibold, temp_color(S.t_gpu)) + 5;
    }
    if (S.g_mem > 0 && b.size.width >= 540) {
        x += draw_str([NSString stringWithFormat:@"%.1fG", S.g_mem], x, sm_y, 9.5, NSFontWeightMedium, c_label()) + 6;
    }
    if (x + 80 > b.size.width) return;
    draw_vdiv(x, 6, b.size.height - 6);
    x += 9;

    // CPU
    x += draw_str(@"CPU", x, sm_y, 9.0, NSFontWeightBold, c_label()) + 4;
    x += draw_str([NSString stringWithFormat:@"%2.0f%%", S.cpu], x, ty, 10.5, NSFontWeightBold, c_white()) + 5;
    if (S.t_cpu > 0) {
        x += draw_str([NSString stringWithFormat:@"%.0f°", S.t_cpu], x, ty, 10.0, NSFontWeightSemibold, temp_color(S.t_cpu)) + 6;
    }
    if (x + 76 > b.size.width) return;
    draw_vdiv(x, 6, b.size.height - 6);
    x += 9;

    // RAM (title / total)
    double pct = S.total > 0 ? 100.0 * S.used / S.total : 0;
    x += draw_str(@"RAM", x, sm_y, 9.0, NSFontWeightBold, c_label()) + 4;
    draw_str([NSString stringWithFormat:@"%.1f/%.0fG", S.title > 0.1 ? S.title : S.used, S.total],
             x, ty, 10.0, NSFontWeightSemibold, mem_color(pct));
}

// ---- Mode 1: Minimal FPS Pill (26 pt tall) ----

static void draw_minimal(NSRect b) {
    draw_backdrop(b, 7, 0.58);
    CalvadosFrames *f = &S.f;
    NSColor *fc = fps_color(f->fps);
    CGFloat x = 10;
    x += draw_str(fmt_fps(f->fps), x, 5.5, 12.0, NSFontWeightHeavy, fc) + 3;
    x += draw_str(@"FPS", x, 7.5, 9.0, NSFontWeightBold, fc) + 8;
    x += draw_str(fmt_ms(f->frame_ms), x, 6.5, 10.5, NSFontWeightSemibold, c_white()) + 8;
    CGFloat gw = b.size.width - x - 8;
    if (gw >= 30) {
        draw_frametime_graph(NSMakeRect(x, 5, gw, 16), 50, fc, NO);
    }
}

// ---- Mode 2: Detailed Vertical Gaming HUD (228 x 224) ----

static void draw_row(CGFloat y, CGFloat w, NSString *label, NSString *val, NSColor *val_color) {
    draw_str(label, 10, y, 9.5, NSFontWeightBold, c_label());
    draw_str_right(val, w - 10, y, 10.0, NSFontWeightSemibold, val_color);
}

static void draw_detailed(NSRect b) {
    draw_backdrop(b, 9, 0.64);
    CGFloat w = b.size.width;
    CalvadosFrames *f = &S.f;
    NSColor *fc = fps_color(f->fps);

    // Header: API + Resolution
    draw_str(@"D3DMetal", 10, 7, 10.0, NSFontWeightBold, c_cyan());
    draw_str_right([NSString stringWithFormat:@"%u×%u", f->width, f->height], w - 10, 7.5, 9.5, NSFontWeightMedium, c_dim());
    draw_hdiv(10, w - 10, 23);

    // FPS hero + frametime
    CGFloat fx = 10;
    fx += draw_str(fmt_fps(f->fps), fx, 27, 22.0, NSFontWeightHeavy, fc) + 4;
    draw_str(@"FPS", fx, 37, 9.5, NSFontWeightBold, fc);
    draw_str_right(fmt_ms(f->frame_ms), w - 10, 29, 12.0, NSFontWeightBold, c_white());
    draw_str_right([NSString stringWithFormat:@"1%% %@ · max %@", fmt_fps(f->low1_fps), fmt_ms(f->worst_ms)],
                   w - 10, 44, 8.8, NSFontWeightMedium, c_dim());

    // Compact frametime graph
    draw_frametime_graph(NSMakeRect(10, 58, w - 20, 42), 120, fc, YES);
    draw_hdiv(10, w - 10, 107);

    // Hardware rows (clean aligned tabular values)
    CGFloat y = 113;
    NSString *gpu_s = [NSString stringWithFormat:@"%2.0f%%  %@  %.1fG",
                       MAX(S.g_load, 0),
                       S.t_gpu > 0 ? [NSString stringWithFormat:@"%.0f°C", S.t_gpu] : @"--",
                       MAX(S.g_mem, 0)];
    draw_row(y, w, @"GPU", gpu_s, c_cyan()); y += 15;
    draw_row(y, w, @"  R/T", [NSString stringWithFormat:@"%.0f%% / %.0f%%", MAX(S.g_render, 0), MAX(S.g_tiler, 0)], c_dim()); y += 16;

    NSString *cpu_s = [NSString stringWithFormat:@"%2.0f%%  %@",
                       S.cpu,
                       S.t_cpu > 0 ? [NSString stringWithFormat:@"%.0f°C", S.t_cpu] : @"--"];
    draw_row(y, w, @"CPU", cpu_s, temp_color(S.t_cpu)); y += 16;

    double pct = S.total > 0 ? 100.0 * S.used / S.total : 0;
    NSString *mem_s = [NSString stringWithFormat:@"%.1fG  (%.1f/%.0fG)", S.title, S.used, S.total];
    draw_row(y, w, @"RAM", mem_s, mem_color(pct)); y += 16;

    NSString *fan_s = S.n_fans > 0 ? [NSString stringWithFormat:@"%.0f rpm", S.rpm[0]] : @"0 rpm";
    NSString *hot_s = S.t_hot > 0 ? [NSString stringWithFormat:@"%.0f°C", S.t_hot] : @"--";
    draw_row(y, w, @"FAN", [NSString stringWithFormat:@"%@  hot %@", fan_s, hot_s], temp_color(S.t_hot)); y += 16;

    draw_row(y, w, @"DISK", [NSString stringWithFormat:@"↓%.1f  ↑%.1f MB/s", S.rd, S.wr], c_white()); y += 16;

    draw_row(y, w, @"FRM", [NSString stringWithFormat:@"%llu  (gen %llu)", f->frames, f->generated], c_dim());
}

static void draw_hud(NSRect bounds) {
    if (mode == 1) draw_minimal(bounds);
    else if (mode == 2) draw_detailed(bounds);
    else draw_bar(bounds);
}

@interface CalvadosHUD : NSView
@end
@implementation CalvadosHUD
- (BOOL)isFlipped { return YES; }
- (void)drawRect:(NSRect)r {
    (void)r;
    @try {
        draw_hud(self.bounds);
    } @catch (NSException *ex) {
        static int logged = 0;
        if (++logged <= 3) {
            fprintf(stderr, "calvados: HUD drawRect exception: %s: %s\n",
                    ex.name.UTF8String ?: "(null)", ex.reason.UTF8String ?: "(null)");
        }
    }
}
@end

static void gather(BOOL system) {
    calvados_overlay_frames(&S.f);
    S.hist_n = (int)calvados_overlay_history(S.hist, 240);
    if (!system) return;
    cpu_loads(NULL, 64, &S.cpu);
    memory(&S.used, &S.total, &S.title);
    gpu(&S.g_load, &S.g_render, &S.g_tiler, &S.g_mem);
    temperatures(&S.t_cpu, &S.t_gpu, &S.t_hot);
    S.n_fans = fans(S.rpm, 4);
    storage(&S.rd, &S.wr);
}

static void place(void) {
    NSView *parent = hud.superview;
    if (!parent) return;
    NSRect pic = calvados_picture_rect(parent.bounds);
    CGSize sz = hud_size_for_mode(mode, pic.size.width);
    CGFloat m = 10;
    CGFloat x = (corner & 1) ? NSMaxX(pic) - sz.width - m : NSMinX(pic) + m;
    CGFloat y = (corner & 2) ? NSMinY(pic) + m : NSMaxY(pic) - m - sz.height;
    hud.frame = NSMakeRect(x, y, sz.width, sz.height);
}

// Main thread: called immediately on window resize, fullscreen, display move, or scaling change.
void calvados_overlay_relayout(void) {
    if (hud) {
        place();
        [hud setNeedsDisplay:YES];
    }
}

static void tick(void) {
    if (!hud || hud.hidden) return;
    gather(ticks++ % 2 == 0);
    place();
    [hud setNeedsDisplay:YES];
}

// Main thread, once the title's window exists: the HUD above its Metal view.
void calvados_overlay_attach(NSWindow *window) {
    if (hud) return;
    NSUserDefaults *d = [NSUserDefaults standardUserDefaults];
    corner = (int)[d integerForKey:@"CalvadosOverlayCorner"] & 3;
    mode = (int)[d integerForKey:@"CalvadosOverlayMode"];
    if (mode < 0 || mode > 2) mode = 0;
    NSView *container = window.contentView;
    CGSize sz = hud_size_for_mode(mode, container.bounds.size.width);
    hud = [[CalvadosHUD alloc] initWithFrame:NSMakeRect(0, 0, sz.width, sz.height)];
    hud.wantsLayer = YES;
    [container addSubview:hud positioned:NSWindowAbove relativeTo:nil];
    const char *on = getenv("CALVADOS_OVERLAY");
    if (on && on[0] == '0') hud.hidden = YES;
    gather(YES);
    place();
    [NSTimer scheduledTimerWithTimeInterval:0.25 repeats:YES block:^(NSTimer *t) { (void)t; tick(); }];
}

// Main thread: shows or hides the HUD, with a fade.
void calvados_overlay_toggle(void) {
    if (!hud) return;
    if (!hud.hidden) {
        [NSAnimationContext runAnimationGroup:^(NSAnimationContext *c) {
            c.duration = 0.15;
            hud.animator.alphaValue = 0;
        } completionHandler:^{ hud.hidden = YES; hud.alphaValue = 1; }];
    } else {
        hud.alphaValue = 0;
        hud.hidden = NO;
        gather(YES);
        place();
        [hud setNeedsDisplay:YES];
        [NSAnimationContext runAnimationGroup:^(NSAnimationContext *c) {
            c.duration = 0.15;
            hud.animator.alphaValue = 1;
        } completionHandler:nil];
    }
}

// Main thread: moves the HUD to the next corner of the picture (remembered).
void calvados_overlay_next_corner(void) {
    corner = (corner + 1) & 3;
    [[NSUserDefaults standardUserDefaults] setInteger:corner forKey:@"CalvadosOverlayCorner"];
    if (hud) place();
}

// Main thread: cycles HUD modes: Horizontal Bar -> Minimal FPS -> Detailed HUD (remembered).
void calvados_overlay_toggle_compact(void) {
    mode = (mode + 1) % 3;
    [[NSUserDefaults standardUserDefaults] setInteger:mode forKey:@"CalvadosOverlayMode"];
    if (hud) { place(); [hud setNeedsDisplay:YES]; }
}

// Any thread: sets HUD visibility, layout mode (0..2), and corner (0..3) live from the F10 Control Center.
void calvados_overlay_set_state(int visible, uint32_t new_mode, uint32_t new_corner) {
    void (^work)(void) = ^{
        mode = (int)(new_mode % 3);
        corner = (int)(new_corner & 3);
        NSUserDefaults *d = [NSUserDefaults standardUserDefaults];
        [d setInteger:mode forKey:@"CalvadosOverlayMode"];
        [d setInteger:corner forKey:@"CalvadosOverlayCorner"];
        if (hud) {
            hud.hidden = (visible == 0);
            hud.alphaValue = 1.0;
            place();
            [hud setNeedsDisplay:YES];
        }
    };
    if ([NSThread isMainThread]) work();
    else dispatch_async(dispatch_get_main_queue(), work);
}

// Any thread: reads current HUD visibility, mode, and corner.
void calvados_overlay_get_state(int *visible, uint32_t *out_mode, uint32_t *out_corner) {
    if (visible) *visible = hud ? (hud.hidden ? 0 : 1) : 1;
    if (out_mode) *out_mode = (uint32_t)(mode >= 0 && mode <= 2 ? mode : 0);
    if (out_corner) *out_corner = (uint32_t)(corner & 3);
}
