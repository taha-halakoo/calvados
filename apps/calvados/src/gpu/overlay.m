// The performance overlay over the title's window (F12 shows or hides it; CALVADOS_OVERLAY=0
// starts it hidden): frames (from Calvados, counted at each present: `overlay.rs`), CPU load
// (whole and by core), memory (the Mac's unified memory, the title's footprint), the GPU's
// load and memory (IOAccelerator statistics), temperatures (the SoC's sensors, IOHID), fans
// (the SMC) and storage throughput (IOBlockStorageDriver statistics). Refreshed twice a second
// on the main thread. Built with -fno-objc-arc, like appkit.m.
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

// ---- the panel ----

static NSPanel *panel;
static NSTextField *text;

static NSString *bar(double percent) {
    int n = percent < 0 ? 0 : (int)(percent / 10.0 + 0.5);
    if (n > 10) n = 10;
    NSMutableString *s = [NSMutableString string];
    for (int i = 0; i < 10; i++) [s appendString:i < n ? @"▮" : @"▯"];
    return s;
}

static NSString *temp(double t) { return t < 0 ? @"--" : [NSString stringWithFormat:@"%.0f°C", t]; }

static void refresh(void) {
    if (!panel || !panel.visible) return;
    CalvadosFrames f = {0};
    calvados_overlay_frames(&f);
    double cores[64], cpu_total = 0;
    int n_cores = cpu_loads(cores, 64, &cpu_total);
    double used, total, title;
    memory(&used, &total, &title);
    double g_load, g_render, g_tiler, g_mem;
    gpu(&g_load, &g_render, &g_tiler, &g_mem);
    double t_cpu, t_gpu, t_hot;
    temperatures(&t_cpu, &t_gpu, &t_hot);
    double rpm[4];
    int n_fans = fans(rpm, 4);
    double rd, wr;
    storage(&rd, &wr);

    NSMutableString *s = [NSMutableString string];
    [s appendFormat:@"FPS %5.1f   frame %5.1f ms   worst %5.1f ms\n", f.fps, f.frame_ms, f.worst_ms];
    [s appendFormat:@"frames %llu real  %llu generated  %llu total   %ux%u\n", f.frames - f.generated, f.generated, f.frames, f.width, f.height];
    [s appendFormat:@"CPU %3.0f%% %@  %@\n", cpu_total, bar(cpu_total), temp(t_cpu)];
    NSMutableString *core_line = [NSMutableString stringWithString:@"cores"];
    for (int i = 0; i < n_cores; i++) [core_line appendFormat:@" %2.0f", cores[i]];
    [s appendFormat:@"%@\n", core_line];
    if (g_load >= 0)
        [s appendFormat:@"GPU %3.0f%% %@  %@  render %.0f%% tiler %.0f%%\n", g_load, bar(g_load), temp(t_gpu), g_render, g_tiler];
    else
        [s appendFormat:@"GPU  --  %@\n", temp(t_gpu)];
    [s appendFormat:@"unified memory %.1f / %.0f GB  (GPU %.1f GB, title %.1f GB)\n", used, total, g_mem < 0 ? 0 : g_mem, title];
    NSMutableString *fan_line = [NSMutableString stringWithString:@"fans"];
    if (n_fans == 0) [fan_line appendString:@" --"];
    for (int i = 0; i < n_fans; i++) [fan_line appendFormat:@" %.0f rpm", rpm[i]];
    [s appendFormat:@"%@   hottest %@\n", fan_line, temp(t_hot)];
    [s appendFormat:@"storage read %.1f MB/s  write %.1f MB/s", rd, wr];
    text.stringValue = s;
    [text sizeToFit];
    NSRect r = text.frame;
    [panel setContentSize:NSMakeSize(r.size.width + 16, r.size.height + 12)];
    text.frameOrigin = NSMakePoint(8, 6);
    NSWindow *parent = panel.parentWindow;
    if (parent) {
        NSRect c = [parent contentRectForFrameRect:parent.frame];
        [panel setFrameTopLeftPoint:NSMakePoint(NSMinX(c) + 12, NSMaxY(c) - 12)];
    }
}

// Main thread, once the title's window exists: the panel as its child.
void calvados_overlay_attach(NSWindow *window) {
    if (panel) return;
    panel = [[NSPanel alloc] initWithContentRect:NSMakeRect(0, 0, 420, 180)
                                       styleMask:NSWindowStyleMaskBorderless | NSWindowStyleMaskNonactivatingPanel
                                         backing:NSBackingStoreBuffered
                                           defer:NO];
    panel.opaque = NO;
    panel.backgroundColor = [NSColor colorWithWhite:0 alpha:0.55];
    panel.ignoresMouseEvents = YES;
    panel.hasShadow = NO;
    text = [[NSTextField alloc] initWithFrame:NSMakeRect(8, 6, 400, 160)];
    text.editable = NO;
    text.bordered = NO;
    text.drawsBackground = NO;
    text.textColor = [NSColor colorWithRed:0.75 green:1.0 blue:0.75 alpha:1];
    text.font = [NSFont monospacedSystemFontOfSize:12 weight:NSFontWeightMedium];
    [panel.contentView addSubview:text];
    [window addChildWindow:panel ordered:NSWindowAbove];
    const char *on = getenv("CALVADOS_OVERLAY");
    if (on && on[0] == '0') [panel orderOut:nil];
    [NSTimer scheduledTimerWithTimeInterval:0.5 repeats:YES block:^(NSTimer *t) { (void)t; refresh(); }];
    refresh();
}

// Main thread: F12 shows or hides the panel.
void calvados_overlay_toggle(void) {
    if (!panel) return;
    if (panel.visible) [panel orderOut:nil];
    else {
        [panel.parentWindow addChildWindow:panel ordered:NSWindowAbove];
        [panel orderFront:nil];
        refresh();
    }
}
