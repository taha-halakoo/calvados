// The performance overlay (src/gpu/overlay.m) on a window of its own, without a title:
// writes a picture of the HUD (overlay.png in the working folder) after two seconds.
// clang -arch x86_64 -fno-objc-arc -framework AppKit -framework IOKit -o overlay_test spikes/overlay_test.m
#include "../src/gpu/overlay.m"
unsigned int calvados_overlay_history(float *out, unsigned int most) {
    unsigned int n = most < 240 ? most : 240;
    for (unsigned int i = 0; i < n; i++) out[i] = 33.3f + 4.0f * (float)((i * 37) % 9) / 9.0f + (i % 60 == 0 ? 25.0f : 0.0f);
    return n;
}
void calvados_overlay_frames(CalvadosFrames *out) {
    memset(out, 0, sizeof *out);
    out->fps = 30; out->frame_ms = 33.3; out->worst_ms = 36.9; out->frames = 1234; out->width = 2560; out->height = 1440;
}
int main(void) {
    @autoreleasepool {
        [NSApplication sharedApplication];
        NSWindow *w = [[NSWindow alloc] initWithContentRect:NSMakeRect(100, 100, 800, 450)
            styleMask:NSWindowStyleMaskTitled backing:NSBackingStoreBuffered defer:NO];
        [w makeKeyAndOrderFront:nil];
        // As the title's window: a container with a Metal view (16:9 frames in a wider window).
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
        [[NSRunLoop mainRunLoop] runUntilDate:[NSDate dateWithTimeIntervalSinceNow:2.2]];
        // A picture of the HUD over a dark game-like background (the frosted glass does not
        // render into a picture).
        for (int full = 0; full < 2; full++) {
            compact = !full;
            CGFloat h = compact ? COMPACT_H : FULL_H;
            NSImage *img = [NSImage imageWithSize:NSMakeSize(W, h) flipped:YES drawingHandler:^BOOL(NSRect r) {
                [[NSColor colorWithSRGBRed:0.13 green:0.12 blue:0.11 alpha:1] setFill];
                NSRectFill(r);
                draw_hud(r);
                return YES;
            }];
            NSBitmapImageRep *rep = [[NSBitmapImageRep alloc] initWithData:[img TIFFRepresentation]];
            NSData *png = [rep representationUsingType:NSBitmapImageFileTypePNG properties:@{}];
            [png writeToFile:full ? @"overlay.png" : @"overlay-compact.png" atomically:YES];
        }
        printf("HUD at %.0f,%.0f in a %.0fx%.0f window\n", hud.frame.origin.x, hud.frame.origin.y, container.bounds.size.width, container.bounds.size.height);
        printf("cpu %.0f%% gpu %.0f%% mem %.1f/%.0f GB temps %.0f/%.0f fans %d disk %.1f\n", S.cpu, S.g_load, S.used, S.total, S.t_cpu, S.t_gpu, S.n_fans, S.rd);
    }
    return 0;
}
