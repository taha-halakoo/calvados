// The performance overlay (src/gpu/overlay.m) on a window of its own, without a title:
// writes preview PNGs of all three HUD modes (overlay-bar.png, overlay-compact.png,
// overlay-full.png) after two seconds.
// clang -arch x86_64 -fno-objc-arc -framework AppKit -framework IOKit -o overlay_test spikes/overlay_test.m
#include "../src/gpu/overlay.m"
unsigned int calvados_overlay_history(float *out, unsigned int most) {
    unsigned int n = most < 240 ? most : 240;
    for (unsigned int i = 0; i < n; i++) out[i] = 16.7f + 2.5f * (float)((i * 37) % 9) / 9.0f + (i % 55 == 0 ? 14.0f : 0.0f);
    return n;
}
void calvados_overlay_frames(CalvadosFrames *out) {
    memset(out, 0, sizeof *out);
    out->fps = 59.8;
    out->low1_fps = 46.2;
    out->frame_ms = 16.7;
    out->last_ms = 16.6;
    out->worst_ms = 31.2;
    out->frames = 3710;
    out->width = 2560;
    out->height = 1440;
}
int main(void) {
    @autoreleasepool {
        [NSApplication sharedApplication];
        NSWindow *w = [[NSWindow alloc] initWithContentRect:NSMakeRect(100, 100, 1280, 720)
            styleMask:NSWindowStyleMaskTitled backing:NSBackingStoreBuffered defer:NO];
        [w makeKeyAndOrderFront:nil];
        NSView *container = [[NSView alloc] initWithFrame:w.contentView.bounds];
        container.wantsLayer = YES;
        w.contentView = container;
        NSView *mv = [[NSView alloc] initWithFrame:container.bounds];
        mv.wantsLayer = YES;
        CAMetalLayer *ml = [CAMetalLayer layer];
        ml.drawableSize = CGSizeMake(2560, 1440);
        mv.layer = ml;
        [container addSubview:mv];
        calvados_overlay_attach(w);
        [[NSRunLoop mainRunLoop] runUntilDate:[NSDate dateWithTimeIntervalSinceNow:1.5]];
        const char *names[3] = { "overlay-bar.png", "overlay-compact.png", "overlay-full.png" };
        for (int m = 0; m < 3; m++) {
            mode = m;
            CGSize sz = hud_size_for_mode(m, 1280);
            NSImage *img = [NSImage imageWithSize:sz flipped:YES drawingHandler:^BOOL(NSRect r) {
                [[NSColor colorWithSRGBRed:0.16 green:0.15 blue:0.14 alpha:1] setFill];
                NSRectFill(r);
                draw_hud(r);
                return YES;
            }];
            NSBitmapImageRep *rep = [[NSBitmapImageRep alloc] initWithData:[img TIFFRepresentation]];
            NSData *png = [rep representationUsingType:NSBitmapImageFileTypePNG properties:@{}];
            [png writeToFile:[NSString stringWithUTF8String:names[m]] atomically:YES];
        }
        printf("HUD at %.0f,%.0f in a %.0fx%.0f window\n", hud.frame.origin.x, hud.frame.origin.y, container.bounds.size.width, container.bounds.size.height);
        printf("cpu %.0f%% gpu %.0f%% mem %.1f/%.0f GB temps %.0f/%.0f fans %d disk %.1f\n", S.cpu, S.g_load, S.used, S.total, S.t_cpu, S.t_gpu, S.n_fans, S.rd);
    }
    return 0;
}
