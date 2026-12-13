// The performance overlay (src/gpu/overlay.m) on a window of its own, without a title:
// prints what it shows after two seconds.
// clang -arch x86_64 -fno-objc-arc -framework AppKit -framework IOKit -o overlay_test spikes/overlay_test.m
#include "../src/gpu/overlay.m"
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
        calvados_overlay_attach(w);
        [[NSRunLoop mainRunLoop] runUntilDate:[NSDate dateWithTimeIntervalSinceNow:2.2]];
        printf("%s\n", text.stringValue.UTF8String);
    }
    return 0;
}
