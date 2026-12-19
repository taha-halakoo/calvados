// Calvados Control Center (`F10` / `Cmd+,`): dedicated real-time settings & Mods Manager
// overlay, completely separate from the `F12` performance HUD (`overlay.m`).
// Built without ARC (`-fno-objc-arc -Wall`).
#import <AppKit/AppKit.h>
#import <QuartzCore/QuartzCore.h>
#include <stdatomic.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>

typedef struct {
    char resolution[32];
    uint32_t display_index;
    uint32_t scaling_mode;
    int32_t ultrawide;
    int32_t loading_art_fill;
    int32_t fullscreen;
    int32_t vsync;
    uint32_t max_drawables;
    int32_t hdr;
    double fov_scale;
    double hud_scale;
    uint32_t hud_mode;

    uint32_t upscaler;
    double render_scale;
    double sharpen_strength;
    uint32_t sharpen_mode;
    uint32_t frame_gen;

    int32_t game_motion_blur;
    int32_t game_gi_quality;
    int32_t game_reflection_quality;
    int32_t game_shadow_quality;
    int32_t game_rt_shadows;
    int32_t game_volumetrics_quality;
    int32_t game_lighting_quality;
    int32_t game_bvh_quality;
    int32_t game_hair_quality;
    int32_t game_particles_quality;
    int32_t game_decals_quality;
    int32_t game_trees_quality;
    int32_t game_tree_tessellation;
    int32_t game_tessellation_quality;
    int32_t game_water_quality;
    int32_t game_subsurface_quality;
    int32_t game_mirror_quality;
    int32_t game_grass_shadows;
    int32_t game_ssro_samples;
    int32_t game_taa_mode;
    float game_mip_bias;
    float game_draw_scale;
    float game_crowd_density;
    float game_traffic_density;
    int32_t game_title_scaling_mode;
    uint32_t game_frame_rate_cap;

    int32_t rt_live_trace;
    uint32_t rt_update_rate;
    int32_t rt_bvh_startup;
    int32_t mesh_batch;
    int32_t submit_ahead;
    int32_t async_compute;
    uint32_t texture_mip_drop;
    uint32_t vram_budget_gb;
    int32_t postfx_dof;
    int32_t postfx_vignette;
    int32_t postfx_dark_edges;
    int32_t postfx_heat_haze;

    int32_t overlay_visible;
    uint32_t overlay_mode;
    uint32_t overlay_corner;

    float master_volume;
    int32_t muted;

    int32_t mnk_enabled;
    int32_t native_aim;
    float aim_sensitivity;
    int32_t invert_y;
    uint32_t prompt_mode;
    int32_t vibration_enabled;
    float vibration_intensity;

    uint32_t console_model;
    int32_t watchdog_fed;
    int32_t convert_check;
    char guard_mode[16];
    uint32_t hitch_threshold_ms;
    uint32_t list_translation;
    uint32_t auto_tune_fps;
} CalvadosCSettings;

typedef struct {
    uint32_t audio_rate;
    uint64_t audio_callbacks;
    uint64_t audio_underruns;
    uint64_t mesh_pipelines;
    uint64_t mesh_dispatches;
    uint64_t mesh_batches;
    int32_t rt_bvh_active;
    int32_t cursor_unlocked;
    uint32_t mods_enabled;
    uint32_t mods_total;
    uint32_t monitor_w;
    uint32_t monitor_h;
    uint32_t monitor_hz;
    float cam_aspect;
    float cam_fov;
    uint32_t active_console;
} CalvadosLiveStats;

typedef struct {
    char id[96];
    char name[96];
    char kind[24];
    int32_t enabled;
    uint32_t file_count;
} CalvadosModEntry;

typedef struct {
    double fps, low1_fps, frame_ms, last_ms, worst_ms;
    uint64_t frames, generated;
    uint32_t width, height;
} CalvadosFramesSnap;

extern void calvados_settings_get(CalvadosCSettings *out);
extern void calvados_settings_apply(const CalvadosCSettings *in_s);
extern void calvados_settings_reset_defaults(void);
extern void calvados_settings_apply_preset(int32_t preset);
extern void calvados_settings_live_stats(CalvadosLiveStats *out);
extern void calvados_settings_test_rumble(void);
extern int32_t calvados_settings_toggle_cursor_lock(void);

extern size_t calvados_bindings_read(char *out, size_t cap);
extern int32_t calvados_bindings_save(const char *text, char *err_out, size_t err_cap);
extern int32_t calvados_bindings_reload(void);
extern int32_t calvados_bindings_reset(void);

extern uint32_t calvados_mods_count(void);
extern int32_t calvados_mods_get(uint32_t index, CalvadosModEntry *out);
extern uint32_t calvados_mods_rescan(void);
extern int32_t calvados_mods_set_enabled(const char *id, int32_t enabled);
extern int32_t calvados_mods_move(const char *id, int32_t delta);
extern int32_t calvados_mods_remove(const char *id);
extern int32_t calvados_mods_install(const char *path, char *err_out, size_t err_cap);
extern void calvados_open_path(int32_t which);

extern void calvados_overlay_frames(CalvadosFramesSnap *out);
extern void calvados_input_force_unlock(void);
extern void calvados_input_pad_name(char *out, size_t cap);
extern uint32_t calvados_display_count(void);
extern int32_t calvados_display_info(uint32_t index, uint32_t *w, uint32_t *h, uint32_t *hz,
                                     int32_t *is_main, char *name_out, size_t name_cap);

static _Atomic int g_panel_open = 0;
static NSWindow *g_parent_window = nil;

// Flipped container so layout flows naturally top-to-bottom.
@interface CalvadosFlippedView : NSView
@end
@implementation CalvadosFlippedView
- (BOOL)isFlipped { return YES; }
@end

// Sidebar tab item using pure CALayer + NSTextField (no custom -drawRect: override on NSButton,
// avoiding macOS 26/27 AppKit Swift Observation/NSViewDrawRect exceptions inside NSVisualEffectView).
@interface CalvadosTabButton : NSView {
    NSView *_bar;
    NSTextField *_label;
    id _target;
    SEL _action;
    NSInteger _tag;
}
@property (nonatomic, assign) BOOL activeTab;
@property (nonatomic, copy) NSString *title;
- (void)setTarget:(id)t action:(SEL)a tag:(NSInteger)tag;
- (NSInteger)tag;
- (void)updateAppearance;
@end

@implementation CalvadosTabButton
- (instancetype)initWithFrame:(NSRect)frame {
    self = [super initWithFrame:frame];
    if (self) {
        self.wantsLayer = YES;
        self.layer.cornerRadius = 7.0;
        _bar = [[NSView alloc] initWithFrame:NSMakeRect(2, 6, 3, frame.size.height - 12)];
        _bar.wantsLayer = YES;
        _bar.layer.cornerRadius = 1.5;
        _bar.layer.backgroundColor = [NSColor colorWithRed:0.35 green:0.70 blue:1.0 alpha:0.95].CGColor;
        _bar.hidden = YES;
        [self addSubview:_bar];

        _label = [[NSTextField alloc] initWithFrame:NSMakeRect(14, (frame.size.height - 18) * 0.5, frame.size.width - 20, 18)];
        _label.editable = NO;
        _label.bordered = NO;
        _label.selectable = NO;
        _label.drawsBackground = NO;
        _label.lineBreakMode = NSLineBreakByTruncatingTail;
        [self addSubview:_label];
    }
    return self;
}
- (void)dealloc {
    [_bar release];
    [_label release];
    [_title release];
    [super dealloc];
}
- (void)setTarget:(id)t action:(SEL)a tag:(NSInteger)tag { _target = t; _action = a; _tag = tag; }
- (NSInteger)tag { return _tag; }
- (void)setTitle:(NSString *)title {
    if (_title != title) {
        [_title release];
        _title = [title copy];
    }
    _label.stringValue = _title ?: @"";
}
- (void)setActiveTab:(BOOL)activeTab {
    _activeTab = activeTab;
    [self updateAppearance];
}
- (void)updateAppearance {
    self.layer.backgroundColor = _activeTab
        ? [NSColor colorWithRed:0.20 green:0.55 blue:0.96 alpha:0.28].CGColor
        : [NSColor clearColor].CGColor;
    _bar.hidden = !_activeTab;
    _label.font = [NSFont systemFontOfSize:12.5 weight:_activeTab ? NSFontWeightSemibold : NSFontWeightMedium];
    _label.textColor = _activeTab
        ? [NSColor colorWithWhite:0.98 alpha:1.0]
        : [NSColor colorWithWhite:0.76 alpha:1.0];
}
- (void)mouseDown:(NSEvent *)event {
    (void)event;
    if (_target && _action) {
        [_target performSelector:_action withObject:self];
    }
}
- (void)performClick:(id)sender {
    (void)sender;
    if (_target && _action) {
        [_target performSelector:_action withObject:self];
    }
}
@end

static NSColor *col_text(void)   { return [NSColor colorWithWhite:0.95 alpha:1.0]; }
static NSColor *col_dim(void)    { return [NSColor colorWithWhite:0.65 alpha:1.0]; }
static NSColor *col_accent(void) { return [NSColor colorWithRed:0.38 green:0.74 blue:1.0 alpha:1.0]; }
static NSColor *col_live(void)   { return [NSColor colorWithRed:0.32 green:0.86 blue:0.54 alpha:1.0]; }
static NSColor *col_warn(void)   { return [NSColor colorWithRed:0.98 green:0.76 blue:0.30 alpha:1.0]; }

static NSTextField *make_label(NSRect frame, NSString *text, CGFloat size, NSFontWeight weight, NSColor *color) {
    NSTextField *tf = [[[NSTextField alloc] initWithFrame:frame] autorelease];
    tf.stringValue = text ?: @"";
    tf.editable = NO;
    tf.bordered = NO;
    tf.selectable = NO;
    tf.drawsBackground = NO;
    tf.font = [NSFont systemFontOfSize:size weight:weight];
    tf.textColor = color ?: col_text();
    tf.lineBreakMode = NSLineBreakByTruncatingTail;
    return tf;
}

static NSTextField *make_badge(NSRect frame, NSString *text, NSColor *color) {
    NSTextField *tf = make_label(frame, text, 9.5, NSFontWeightBold, color);
    tf.alignment = NSTextAlignmentRight;
    return tf;
}

static NSView *make_card(NSRect frame) {
    CalvadosFlippedView *v = [[[CalvadosFlippedView alloc] initWithFrame:frame] autorelease];
    v.wantsLayer = YES;
    v.layer.backgroundColor = [NSColor colorWithWhite:1.0 alpha:0.055].CGColor;
    v.layer.borderColor = [NSColor colorWithWhite:1.0 alpha:0.10].CGColor;
    v.layer.borderWidth = 1.0;
    v.layer.cornerRadius = 9.0;
    return v;
}

static NSButton *make_btn(NSRect frame, NSString *title, id target, SEL action, NSInteger tag) {
    NSButton *b = [[[NSButton alloc] initWithFrame:frame] autorelease];
    b.title = title;
    b.bezelStyle = NSBezelStyleRounded;
    b.font = [NSFont systemFontOfSize:11.5 weight:NSFontWeightMedium];
    b.target = target;
    b.action = action;
    b.tag = tag;
    return b;
}

static NSButton *make_check(NSRect frame, NSString *title, BOOL state, id target, SEL action, NSInteger tag) {
    NSButton *b = [[[NSButton alloc] initWithFrame:frame] autorelease];
    b.buttonType = NSButtonTypeSwitch;
    b.title = title;
    b.state = state ? NSControlStateValueOn : NSControlStateValueOff;
    b.font = [NSFont systemFontOfSize:12.5 weight:NSFontWeightRegular];
    b.target = target;
    b.action = action;
    b.tag = tag;
    return b;
}

static NSPopUpButton *make_popup(NSRect frame, NSArray<NSString *> *items, NSInteger sel, id target, SEL action, NSInteger tag) {
    NSPopUpButton *p = [[[NSPopUpButton alloc] initWithFrame:frame pullsDown:NO] autorelease];
    p.font = [NSFont systemFontOfSize:12.0];
    for (NSString *it in items) [p addItemWithTitle:it];
    if (sel >= 0 && sel < (NSInteger)items.count) [p selectItemAtIndex:sel];
    p.target = target;
    p.action = action;
    p.tag = tag;
    return p;
}

static NSSlider *make_slider(NSRect frame, double minV, double maxV, double cur, id target, SEL action, NSInteger tag) {
    NSSlider *s = [[[NSSlider alloc] initWithFrame:frame] autorelease];
    s.minValue = minV;
    s.maxValue = maxV;
    s.doubleValue = cur;
    s.continuous = YES;
    s.target = target;
    s.action = action;
    s.tag = tag;
    return s;
}

// Control tags
enum {
    TAG_VSYNC = 100,
    TAG_MAX_DRAWABLES,
    TAG_FULLSCREEN,
    TAG_HDR,
    TAG_HUD_MODE,
    TAG_RESOLUTION,
    TAG_DISPLAY_INDEX,
    TAG_SCALING_MODE,
    TAG_ULTRAWIDE,
    TAG_LOADING_ART,
    TAG_FOV_SCALE,
    TAG_HUD_SCALE,

    TAG_UPSCALER = 200,
    TAG_RENDER_SCALE,
    TAG_SCALE_PRESET_BASE, // +0..5
    TAG_SHARPEN_MODE = 220,
    TAG_SHARPEN_STRENGTH,
    TAG_FRAME_GEN,
    TAG_GAME_TITLE_SCALE,
    TAG_GAME_FPS_CAP,

    TAG_RT_LIVE = 300,
    TAG_RT_UPDATE_RATE,
    TAG_RT_BVH,
    TAG_MESH_BATCH,
    TAG_SUBMIT_AHEAD,
    TAG_ASYNC_COMPUTE,
    TAG_MIP_DROP,
    TAG_VRAM_BUDGET,
    TAG_POSTFX_DOF,
    TAG_POSTFX_VIG,
    TAG_POSTFX_EDGES,
    TAG_POSTFX_HAZE,
    TAG_GAME_MOTION_BLUR = 320,
    TAG_GAME_GI,
    TAG_GAME_REFL,
    TAG_GAME_SHADOWS,
    TAG_GAME_RT_SHADOWS,
    TAG_GAME_VOLUMETRICS,
    TAG_GAME_LIGHTING,
    TAG_GAME_BVH,
    TAG_GAME_HAIR,
    TAG_GAME_DRAW_SCALE,
    TAG_GAME_CROWD_DENSITY,
    TAG_GAME_TRAFFIC_DENSITY,
    TAG_GAME_PARTICLES,
    TAG_GAME_DECALS,
    TAG_GAME_TREES,
    TAG_GAME_TREE_TESS,
    TAG_GAME_TESSELLATION,
    TAG_GAME_WATER,
    TAG_GAME_SUBSURFACE,
    TAG_GAME_MIRROR,
    TAG_GAME_GRASS_SHADOWS,
    TAG_GAME_SSRO,
    TAG_GAME_TAA_MODE,
    TAG_GAME_MIP_BIAS,

    TAG_AUDIO_VOL = 400,
    TAG_AUDIO_MUTE,

    TAG_MNK_ENABLED = 500,
    TAG_NATIVE_AIM,
    TAG_AIM_SENS,
    TAG_INVERT_Y,
    TAG_PROMPT_MODE,
    TAG_VIB_ENABLED,
    TAG_VIB_INTENSITY,
    TAG_CURSOR_LOCK,
    TAG_TEST_RUMBLE,

    TAG_OV_VISIBLE = 600,
    TAG_OV_MODE,
    TAG_OV_CORNER,
    TAG_CONSOLE_MODEL,
    TAG_WATCHDOG,
    TAG_CONVERT_CHECK,
    TAG_GUARD_MODE,
    TAG_HITCH_THRESHOLD,
    TAG_LIST_TRANSLATION,
    TAG_AUTO_TUNE,
};

static const char *kResPresets[] = {
    "auto", "native",
    "3840x2160", "2560x1440", "1920x1080", "1280x720",
    "3456x2234", "3024x1964", "2560x1600", "1920x1200",
    "5120x2160", "3440x1440", "2560x1080", "2048x858", "1920x804",
    "5120x1440", "3840x1080"
};
static const int kResCount = 17;

static const uint32_t kHitchValues[] = { 0, 65, 100, 150, 250, 500 };
static const int kHitchCount = 6;

static const uint32_t kVramValues[] = { 0, 8, 12, 16, 20, 24 };
static const int kVramCount = 6;

@interface CalvadosControlCenter : NSObject <NSWindowDelegate> {
    NSWindow *_panel;
    NSMutableArray<CalvadosTabButton *> *_tabButtons;
    NSScrollView *_scroll;
    NSTextField *_statusLabel;
    NSTextField *_liveSummaryLabel;
    NSTextView *_bindingsTextView;
    NSTimer *_refreshTimer;
    NSInteger _activeTab;
    CalvadosCSettings _cfg;
    // Live value labels updated while dragging sliders
    NSMutableDictionary<NSNumber *, NSTextField *> *_valLabels;
}
@end

static CalvadosControlCenter *g_cc = nil;

@implementation CalvadosControlCenter

- (instancetype)init {
    self = [super init];
    if (!self) return nil;
    _activeTab = 0;
    _tabButtons = [[NSMutableArray alloc] init];
    _valLabels = [[NSMutableDictionary alloc] init];
    calvados_settings_get(&_cfg);

    NSRect rect = NSMakeRect(0, 0, 900, 620);
    // Standard solid dark NSWindow (no transparent NSPanel / NSVisualEffectView / FullSizeContentView,
    // avoiding macOS 27.2 Liquid Glass NSViewDrawRect exceptions during compositing).
    _panel = [[NSWindow alloc]
        initWithContentRect:rect
                  styleMask:NSWindowStyleMaskTitled | NSWindowStyleMaskClosable
                    backing:NSBackingStoreBuffered
                      defer:NO];
    _panel.title = @"Calvados Control Center";
    _panel.releasedWhenClosed = NO;
    _panel.level = NSFloatingWindowLevel;
    _panel.collectionBehavior = NSWindowCollectionBehaviorMoveToActiveSpace | NSWindowCollectionBehaviorFullScreenAuxiliary;
    _panel.appearance = [NSAppearance appearanceNamed:NSAppearanceNameDarkAqua];
    _panel.delegate = self;
    _panel.backgroundColor = [NSColor colorWithRed:0.10 green:0.11 blue:0.14 alpha:1.0];
    _panel.opaque = YES;

    NSView *bg = [[[NSView alloc] initWithFrame:rect] autorelease];
    bg.wantsLayer = YES;
    bg.layer.backgroundColor = [NSColor colorWithRed:0.10 green:0.11 blue:0.14 alpha:1.0].CGColor;
    _panel.contentView = bg;

    // Header bar
    NSView *header = [[[NSView alloc] initWithFrame:NSMakeRect(0, rect.size.height - 54, rect.size.width, 54)] autorelease];
    header.wantsLayer = YES;
    header.layer.backgroundColor = [NSColor colorWithRed:0.07 green:0.08 blue:0.10 alpha:1.0].CGColor;
    [bg addSubview:header];

    [header addSubview:make_label(NSMakeRect(18, 24, 300, 22), @"Calvados Control Center", 15.5, NSFontWeightBold, col_text())];
    [header addSubview:make_label(NSMakeRect(18, 6, 480, 16), @"Real-time GPU, Ray Tracing, Audio, Input & Mods  •  Home / Ins / Cmd+, / F10", 10.5, NSFontWeightRegular, col_dim())];

    _liveSummaryLabel = [make_label(NSMakeRect(510, 14, 370, 26), @"", 11.0, NSFontWeightMedium, col_accent()) retain];
    _liveSummaryLabel.alignment = NSTextAlignmentRight;
    [header addSubview:_liveSummaryLabel];

    // Sidebar
    CGFloat sideW = 198.0;
    CGFloat bodyH = rect.size.height - 54 - 46;
    NSView *sidebar = [[[CalvadosFlippedView alloc] initWithFrame:NSMakeRect(0, 46, sideW, bodyH)] autorelease];
    sidebar.wantsLayer = YES;
    sidebar.layer.backgroundColor = [NSColor colorWithWhite:0.0 alpha:0.22].CGColor;
    [bg addSubview:sidebar];

    NSArray<NSString *> *tabs = @[
        @"Overview & Presets",
        @"Display & Graphics",
        @"Upscaler & Frame Gen",
        @"Ray Tracing & Shaders",
        @"Audio",
        @"Input & Keybindings",
        @"Mods Manager",
        @"HUD & System"
    ];
    for (NSInteger i = 0; i < (NSInteger)tabs.count; i++) {
        CalvadosTabButton *tb = [[[CalvadosTabButton alloc] initWithFrame:NSMakeRect(6, 10 + i * 38, sideW - 12, 32)] autorelease];
        tb.title = tabs[i];
        [tb setTarget:self action:@selector(selectTabAction:) tag:i];
        tb.activeTab = (i == 0);
        [sidebar addSubview:tb];
        [_tabButtons addObject:tb];
    }

    // Content scroll view
    _scroll = [[NSScrollView alloc] initWithFrame:NSMakeRect(sideW + 1, 46, rect.size.width - sideW - 1, bodyH)];
    _scroll.hasVerticalScroller = YES;
    _scroll.drawsBackground = NO;
    _scroll.borderType = NSNoBorder;
    [bg addSubview:_scroll];

    // Footer bar
    NSView *footer = [[[NSView alloc] initWithFrame:NSMakeRect(0, 0, rect.size.width, 46)] autorelease];
    footer.wantsLayer = YES;
    footer.layer.backgroundColor = [NSColor colorWithWhite:0.0 alpha:0.30].CGColor;
    [bg addSubview:footer];

    _statusLabel = [make_label(NSMakeRect(16, 14, 520, 18), @"Ready  •  Changes auto-save to ~/Games/calvados/settings.ini", 11.0, NSFontWeightRegular, col_dim()) retain];
    [footer addSubview:_statusLabel];

    [footer addSubview:make_btn(NSMakeRect(560, 10, 120, 26), @"Reset Defaults", self, @selector(resetDefaultsAction:), 0)];
    [footer addSubview:make_btn(NSMakeRect(690, 10, 95, 26), @"Open Folder", self, @selector(openPathAction:), 0)];
    [footer addSubview:make_btn(NSMakeRect(795, 10, 90, 26), @"Close (F10)", self, @selector(closeAction:), 0)];

    [self rebuildTabContent];
    return self;
}

- (void)setStatus:(NSString *)msg isError:(BOOL)err {
    _statusLabel.stringValue = msg ?: @"";
    _statusLabel.textColor = err ? [NSColor colorWithRed:1.0 green:0.42 blue:0.42 alpha:1.0] : col_live();
}

- (void)windowWillClose:(NSNotification *)note {
    (void)note;
    atomic_store(&g_panel_open, 0);
    [_refreshTimer invalidate];
    [_refreshTimer release];
    _refreshTimer = nil;
    if (g_parent_window) {
        [g_parent_window makeKeyAndOrderFront:nil];
    }
}

- (void)showPanel {
    calvados_settings_get(&_cfg);
    atomic_store(&g_panel_open, 1);
    calvados_input_force_unlock();
    [self rebuildTabContent];
    [self updateLiveTelemetry];
    if (g_parent_window) {
        NSRect pf = g_parent_window.frame;
        NSRect sf = _panel.frame;
        CGFloat x = pf.origin.x + (pf.size.width - sf.size.width) * 0.5;
        CGFloat y = pf.origin.y + (pf.size.height - sf.size.height) * 0.5;
        [_panel setFrameOrigin:NSMakePoint(x, y)];
    } else {
        [_panel center];
    }
    [_panel makeKeyAndOrderFront:nil];
    [NSApp activateIgnoringOtherApps:YES];
    [_refreshTimer invalidate];
    [_refreshTimer release];
    _refreshTimer = [[NSTimer scheduledTimerWithTimeInterval:0.5 repeats:YES block:^(NSTimer *t) {
        (void)t;
        if (atomic_load(&g_panel_open)) [self updateLiveTelemetry];
    }] retain];
}

- (void)hidePanel {
    atomic_store(&g_panel_open, 0);
    [_refreshTimer invalidate];
    [_refreshTimer release];
    _refreshTimer = nil;
    [_panel orderOut:nil];
    if (g_parent_window) {
        [g_parent_window makeKeyAndOrderFront:nil];
    }
}

- (void)togglePanel {
    if (atomic_load(&g_panel_open)) [self hidePanel];
    else [self showPanel];
}

- (void)closeAction:(id)sender { (void)sender; [self hidePanel]; }

- (void)scheduleRebuild {
    // Defer replacing _scroll.documentView to the next runloop turn so AppKit never tears down
    // the clicked NSButton/NSControl while its mouse-tracking / display pass is still active.
    dispatch_async(dispatch_get_main_queue(), ^{
        [self rebuildTabContent];
    });
}

- (void)selectTabAction:(id)sender {
    NSInteger idx = [sender tag];
    _activeTab = idx;
    for (NSInteger i = 0; i < (NSInteger)_tabButtons.count; i++) {
        _tabButtons[i].activeTab = (i == idx);
    }
    calvados_settings_get(&_cfg);
    [self scheduleRebuild];
}

- (void)updateLiveTelemetry {
    CalvadosFramesSnap fr;
    memset(&fr, 0, sizeof fr);
    calvados_overlay_frames(&fr);
    CalvadosLiveStats st;
    memset(&st, 0, sizeof st);
    calvados_settings_live_stats(&st);
    _liveSummaryLabel.stringValue = [NSString stringWithFormat:@"%s  •  %.1f FPS (1%% %.1f)  •  %ux%u  •  Mods %u/%u",
        st.active_console ? "Series S" : "Series X",
        fr.fps, fr.low1_fps, fr.width, fr.height, st.mods_enabled, st.mods_total];
    // Refresh dynamic live labels inside Overview / RT / Audio tabs if present
    NSTextField *ovStats = _valLabels[@9001];
    if (ovStats) {
        char padName[96] = {0};
        calvados_input_pad_name(padName, sizeof padName);
        ovStats.stringValue = [NSString stringWithFormat:
            @"Console: %s   |   FPS: %.1f (1%% low: %.1f)   |   Frame: %.1f ms (worst %.1f ms)   |   Output: %ux%u\n"
            @"Mesh Batch: %s (%llu dispatches / %llu batches)   |   BVH RT: %s   |   Mods: %u active / %u total\n"
            @"Audio: %u Hz (%llu callbacks, %llu underruns)   |   Controller: %s",
            st.active_console ? "Xbox Series S (High FPS)" : "Xbox Series X",
            fr.fps, fr.low1_fps, fr.frame_ms, fr.worst_ms, fr.width, fr.height,
            _cfg.mesh_batch ? "ON" : "OFF",
            (unsigned long long)st.mesh_dispatches, (unsigned long long)st.mesh_batches,
            st.rt_bvh_active ? (_cfg.rt_live_trace ? "ON (Live)" : "BYPASSED (Empty TLAS)") : "OFF (Startup)",
            st.mods_enabled, st.mods_total,
            st.audio_rate, (unsigned long long)st.audio_callbacks, (unsigned long long)st.audio_underruns,
            padName[0] ? padName : "None"];
    }
    NSTextField *audioLbl = _valLabels[@9002];
    if (audioLbl) {
        audioLbl.stringValue = [NSString stringWithFormat:@"CoreAudio DefaultOutput  •  %u Hz  •  %llu callbacks  •  %llu underruns",
            st.audio_rate, (unsigned long long)st.audio_callbacks, (unsigned long long)st.audio_underruns];
    }
    NSTextField *meshLbl = _valLabels[@9003];
    if (meshLbl) {
        meshLbl.stringValue = [NSString stringWithFormat:@"Mesh Fallback: %llu pipelines  •  %llu dispatches  •  %llu batched passes",
            (unsigned long long)st.mesh_pipelines, (unsigned long long)st.mesh_dispatches, (unsigned long long)st.mesh_batches];
    }
    NSTextField *dispLbl = _valLabels[@9004];
    if (dispLbl) {
        double monA = st.monitor_h > 0 ? (double)st.monitor_w / st.monitor_h : 0.0;
        double outA = fr.height > 0 ? (double)fr.width / fr.height : 0.0;
        NSString *camStr = (st.cam_aspect > 0.1f)
            ? [NSString stringWithFormat:@"Camera: %.3f:1 (FOV %.1f°)", st.cam_aspect, st.cam_fov]
            : @"Camera: waiting for in-world";
        dispLbl.stringValue = [NSString stringWithFormat:@"Monitor: %ux%u (%.2f:1 @ %u Hz)   |   Output: %ux%u (%.2f:1)   |   %@",
            st.monitor_w, st.monitor_h, monA, st.monitor_hz, fr.width, fr.height, outA, camStr];
    }
}

- (void)commitConfigWithNote:(NSString *)note {
    calvados_settings_apply(&_cfg);
    [self setStatus:note isError:NO];
    [self updateLiveTelemetry];
}

// ---- Actions ----

- (void)checkChanged:(NSButton *)sender {
    BOOL on = (sender.state == NSControlStateValueOn);
    switch (sender.tag) {
    case TAG_VSYNC:         _cfg.vsync = on; [self commitConfigWithNote:on ? @"VSync ON (live)" : @"VSync OFF — lowest latency (live)"]; break;
    case TAG_FULLSCREEN:    _cfg.fullscreen = on; [self commitConfigWithNote:on ? @"Switched to Fullscreen (live)" : @"Switched to Windowed (live)"]; break;
    case TAG_HDR:           _cfg.hdr = on; [self commitConfigWithNote:on ? @"HDR requested (live)" : @"HDR off (live)"]; break;
    case TAG_ULTRAWIDE:     _cfg.ultrawide = on; [self commitConfigWithNote:@"Any-Aspect / Ultrawide patches updated (applies on next launch)"]; break;
    case TAG_LOADING_ART:   _cfg.loading_art_fill = on; [self commitConfigWithNote:on ? @"Loading art: Fill / Zoom (applies on next launch)" : @"Loading art: Fit 16:9 Pillarboxed (applies on next launch)"]; break;
    case TAG_RT_LIVE:       _cfg.rt_live_trace = on; [self commitConfigWithNote:on ? @"Hardware Ray Queries ON (live)" : @"Ray Queries BYPASSED — empty TLAS (live)"]; break;
    case TAG_GAME_MOTION_BLUR: _cfg.game_motion_blur = on; [self commitConfigWithNote:on ? @"GTA VI Motion Blur ON (live/reset)" : @"GTA VI Motion Blur OFF — crisp characters (live/reset)"]; break;
    case TAG_RT_BVH:        _cfg.rt_bvh_startup = on; [self commitConfigWithNote:@"Startup BVH building saved (applies on next launch)"]; break;
    case TAG_MESH_BATCH:    _cfg.mesh_batch = on; [self commitConfigWithNote:on ? @"Mesh Fallback Batching ON (live)" : @"Mesh Fallback Batching OFF (live)"]; break;
    case TAG_SUBMIT_AHEAD:  _cfg.submit_ahead = on; [self commitConfigWithNote:@"Async Submit-Ahead Thread saved (applies on next launch)"]; break;
    case TAG_ASYNC_COMPUTE: _cfg.async_compute = on; [self commitConfigWithNote:@"Async Compute Queue saved (applies on next launch)"]; break;
    case TAG_POSTFX_DOF:    _cfg.postfx_dof = on; [self commitConfigWithNote:@"Depth of Field saved (applies on next launch)"]; break;
    case TAG_POSTFX_VIG:    _cfg.postfx_vignette = on; [self commitConfigWithNote:@"Vignette saved (applies on next launch)"]; break;
    case TAG_POSTFX_EDGES:  _cfg.postfx_dark_edges = on; [self commitConfigWithNote:@"Dark Edges saved (applies on next launch)"]; break;
    case TAG_POSTFX_HAZE:   _cfg.postfx_heat_haze = on; [self commitConfigWithNote:@"Heat Haze saved (applies on next launch)"]; break;
    case TAG_AUDIO_MUTE:    _cfg.muted = on; [self commitConfigWithNote:on ? @"Audio Muted (live)" : @"Audio Unmuted (live)"]; break;
    case TAG_MNK_ENABLED:   _cfg.mnk_enabled = on; [self commitConfigWithNote:on ? @"Mouse & Keyboard ON (live)" : @"Mouse & Keyboard OFF (live)"]; break;
    case TAG_NATIVE_AIM:    _cfg.native_aim = on; [self commitConfigWithNote:on ? @"1:1 Native Mouse Aim ON (live)" : @"1:1 Native Mouse Aim OFF (live)"]; break;
    case TAG_INVERT_Y:      _cfg.invert_y = on; [self commitConfigWithNote:on ? @"Invert Y-Axis ON (live)" : @"Invert Y-Axis OFF (live)"]; break;
    case TAG_VIB_ENABLED:   _cfg.vibration_enabled = on; [self commitConfigWithNote:on ? @"Controller Vibration ON (live)" : @"Controller Vibration OFF (live)"]; break;
    case TAG_OV_VISIBLE:    _cfg.overlay_visible = on; [self commitConfigWithNote:on ? @"F12 HUD Visible (live)" : @"F12 HUD Hidden (live)"]; break;
    case TAG_WATCHDOG:      _cfg.watchdog_fed = on; [self commitConfigWithNote:@"Watchdog mode saved (applies on next launch)"]; break;
    case TAG_CONVERT_CHECK: _cfg.convert_check = on; [self commitConfigWithNote:@"Convert Check saved (applies on next launch)"]; break;
    default: break;
    }
}

- (void)popupChanged:(NSPopUpButton *)sender {
    NSInteger idx = sender.indexOfSelectedItem;
    switch (sender.tag) {
    case TAG_MAX_DRAWABLES:
        _cfg.max_drawables = (idx == 1) ? 3 : 2;
        [self commitConfigWithNote:_cfg.max_drawables == 2 ? @"Max Drawables = 2 (lowest latency, live)" : @"Max Drawables = 3 (triple-buffered, live)"];
        break;
    case TAG_HUD_MODE:
        _cfg.hud_mode = (idx == 1) ? 1 : 0;
        [self commitConfigWithNote:_cfg.hud_mode == 0 ? @"Ultrawide UI: Scaled 4K Proportions (applies on next launch)" : @"Ultrawide UI: Native 1:1 Unscaled (applies on next launch)"];
        break;
    case TAG_RESOLUTION:
        if (idx >= 0 && idx < kResCount) {
            strncpy(_cfg.resolution, kResPresets[idx], sizeof(_cfg.resolution) - 1);
            _cfg.resolution[sizeof(_cfg.resolution) - 1] = 0;
            [self commitConfigWithNote:[NSString stringWithFormat:@"Resolution set to %s (applies on next launch)", kResPresets[idx]]];
        }
        break;
    case TAG_DISPLAY_INDEX:
        _cfg.display_index = (uint32_t)(idx >= 0 ? idx : 0);
        [self commitConfigWithNote:_cfg.display_index == 0 ? @"Target monitor: Primary Display (live move; auto-res on next launch)" : [NSString stringWithFormat:@"Target monitor: Display %u (live move; auto-res on next launch)", _cfg.display_index]];
        break;
    case TAG_SCALING_MODE:
        _cfg.scaling_mode = (uint32_t)(idx >= 0 && idx <= 2 ? idx : 0);
        [self commitConfigWithNote:_cfg.scaling_mode == 0 ? @"Window scaling: Aspect Fit — never stretches (live)" : (_cfg.scaling_mode == 1 ? @"Window scaling: Fill / Crop (live)" : @"Window scaling: Stretch to Fill (live)")];
        break;
    case TAG_UPSCALER:
        _cfg.upscaler = (idx == 0) ? 2 : ((idx == 1) ? 1 : 0);
        [self commitConfigWithNote:_cfg.upscaler == 2 ? @"Upscaler: AMD FSR 3.1 (live)" : (_cfg.upscaler == 1 ? @"Upscaler: MetalFX Temporal Scaler (live)" : @"Upscaler: Game TAA2 (live; Frame Gen gets no inputs)")];
        break;
    case TAG_SHARPEN_MODE:
        _cfg.sharpen_mode = (uint32_t)idx;
        [self commitConfigWithNote:idx == 0 ? @"Sharpening filter: AMD RCAS (live)" : @"Sharpening filter: AMD CAS (live)"];
        break;
    case TAG_FRAME_GEN:
        _cfg.frame_gen = (uint32_t)idx;
        [self commitConfigWithNote:idx == 0 ? @"Frame Gen OFF — minimum latency (live)" : @"Frame Gen 2x ON: AMD FSR 3.1 when its runtime is installed (live)"];
        break;
    case TAG_GAME_TITLE_SCALE: {
        const int32_t vals[] = { -1, 1, 2, 3, 0 };
        if (idx >= 0 && idx < 5) {
            _cfg.game_title_scaling_mode = vals[idx];
            [self commitConfigWithNote:@"GTA VI TAA2 internal render scale updated (live/reset)"];
        }
        break;
    }
    case TAG_GAME_FPS_CAP: {
        const uint32_t vals[] = { 0, 30, 40, 60 };
        if (idx >= 0 && idx < 4) {
            _cfg.game_frame_rate_cap = vals[idx];
            [self commitConfigWithNote:vals[idx] == 0 ? @"GTA VI frame-rate cap: Title Default (live)" : [NSString stringWithFormat:@"GTA VI frame-rate cap = %u FPS (live)", vals[idx]]];
        }
        break;
    }
    case TAG_GAME_GI:          _cfg.game_gi_quality = (int32_t)idx - 1; [self commitConfigWithNote:@"GTA VI Global Illumination quality updated (live/reset)"]; break;
    case TAG_GAME_REFL:        _cfg.game_reflection_quality = (int32_t)idx - 1; [self commitConfigWithNote:@"GTA VI Reflection quality updated (live/reset)"]; break;
    case TAG_GAME_SHADOWS:     _cfg.game_shadow_quality = (int32_t)idx - 1; [self commitConfigWithNote:@"GTA VI Shadow quality updated (live/reset)"]; break;
    case TAG_GAME_RT_SHADOWS:  _cfg.game_rt_shadows = (int32_t)idx - 1; [self commitConfigWithNote:@"GTA VI RT Shadows quality updated (live)"]; break;
    case TAG_GAME_VOLUMETRICS: _cfg.game_volumetrics_quality = (int32_t)idx - 1; [self commitConfigWithNote:@"GTA VI Volumetrics quality updated (live/reset)"]; break;
    case TAG_GAME_LIGHTING:    _cfg.game_lighting_quality = (int32_t)idx - 1; [self commitConfigWithNote:@"GTA VI Lighting quality updated (live)"]; break;
    case TAG_GAME_BVH:         _cfg.game_bvh_quality = (int32_t)idx - 1; [self commitConfigWithNote:@"GTA VI RT BVH quality updated (live)"]; break;
    case TAG_GAME_HAIR:        _cfg.game_hair_quality = (int32_t)idx - 1; [self commitConfigWithNote:@"GTA VI Hair Simulation quality updated (live)"]; break;
    case TAG_GAME_PARTICLES:   _cfg.game_particles_quality = (int32_t)idx - 1; [self commitConfigWithNote:@"GTA VI Particles quality updated (live)"]; break;
    case TAG_GAME_DECALS:      _cfg.game_decals_quality = (int32_t)idx - 1; [self commitConfigWithNote:@"GTA VI Decals quality updated (live)"]; break;
    case TAG_GAME_TREES:       _cfg.game_trees_quality = (int32_t)idx - 1; [self commitConfigWithNote:@"GTA VI Trees quality updated (live)"]; break;
    case TAG_GAME_TREE_TESS:   _cfg.game_tree_tessellation = (int32_t)idx - 1; [self commitConfigWithNote:@"GTA VI Tree Tessellation updated (live)"]; break;
    case TAG_GAME_TESSELLATION:_cfg.game_tessellation_quality = (int32_t)idx - 1; [self commitConfigWithNote:@"GTA VI Tessellation quality updated (live)"]; break;
    case TAG_GAME_WATER:       _cfg.game_water_quality = (int32_t)idx - 1; [self commitConfigWithNote:@"GTA VI Water & Water SSR quality updated (live)"]; break;
    case TAG_GAME_SUBSURFACE:  _cfg.game_subsurface_quality = (int32_t)idx - 1; [self commitConfigWithNote:@"GTA VI Subsurface Scattering updated (live/reset)"]; break;
    case TAG_GAME_MIRROR:      _cfg.game_mirror_quality = (int32_t)idx - 1; [self commitConfigWithNote:@"GTA VI Mirror Reflections updated (live/reset)"]; break;
    case TAG_GAME_GRASS_SHADOWS:_cfg.game_grass_shadows = (int32_t)idx - 1; [self commitConfigWithNote:@"GTA VI Grass Shadows updated (live)"]; break;
    case TAG_GAME_SSRO: {
        const int32_t vals[] = { 0, 1, 2, 4, 8 };
        if (idx >= 0 && idx < 5) {
            _cfg.game_ssro_samples = vals[idx];
            [self commitConfigWithNote:vals[idx] == 0 ? @"GTA VI SSRO Samples: Title Default (live)" : [NSString stringWithFormat:@"GTA VI SSRO Samples = %d (live)", vals[idx]]];
        }
        break;
    }
    case TAG_GAME_TAA_MODE:    _cfg.game_taa_mode = (int32_t)idx - 1; [self commitConfigWithNote:@"GTA VI In-Game TAA mode updated (live/reset)"]; break;
    case TAG_CONSOLE_MODEL:
        _cfg.console_model = (idx == 1) ? 1 : 0;
        [self commitConfigWithNote:_cfg.console_model == 1
            ? @"Xbox Console Model = Xbox Series S (High FPS lightweight profile — applies on next launch)"
            : @"Xbox Console Model = Xbox Series X (Stock 13.5 GB profile — applies on next launch)"];
        break;
    case TAG_RT_UPDATE_RATE:
        _cfg.rt_update_rate = (uint32_t)((idx >= 0 && idx <= 3) ? (idx + 1) : 1);
        [self commitConfigWithNote:[NSString stringWithFormat:@"RT BVH/TLAS update rate: 1/%u frame(s) (live)", _cfg.rt_update_rate]];
        break;
    case TAG_MIP_DROP:
        _cfg.texture_mip_drop = (uint32_t)idx;
        [self commitConfigWithNote:[NSString stringWithFormat:@"Texture Mip Drop = %ld (live)", (long)idx]];
        break;
    case TAG_VRAM_BUDGET:
        if (idx >= 0 && idx < kVramCount) {
            _cfg.vram_budget_gb = kVramValues[idx];
            [self commitConfigWithNote:_cfg.vram_budget_gb == 0 ? @"VRAM Budget: Auto (live)" : [NSString stringWithFormat:@"VRAM Budget capped to %u GB (live)", _cfg.vram_budget_gb]];
        }
        break;
    case TAG_PROMPT_MODE:
        _cfg.prompt_mode = (uint32_t)idx;
        [self commitConfigWithNote:@"On-screen button prompts switched (live)"];
        break;
    case TAG_OV_MODE:
        _cfg.overlay_mode = (uint32_t)idx;
        [self commitConfigWithNote:@"Performance HUD mode updated (live)"];
        break;
    case TAG_OV_CORNER:
        _cfg.overlay_corner = (uint32_t)idx;
        [self commitConfigWithNote:@"Performance HUD corner moved (live)"];
        break;
    case TAG_GUARD_MODE: {
        const char *modes[] = { "arena", "off", "all" };
        if (idx >= 0 && idx < 3) {
            strncpy(_cfg.guard_mode, modes[idx], sizeof(_cfg.guard_mode) - 1);
            [self commitConfigWithNote:[NSString stringWithFormat:@"XMem Guard = %s (applies on next launch)", modes[idx]]];
        }
        break;
    }
    case TAG_AUTO_TUNE: {
        const uint32_t vals[] = { 0, 30, 40, 60 };
        if (idx >= 0 && idx < 4) {
            _cfg.auto_tune_fps = vals[idx];
            [self commitConfigWithNote:vals[idx] ? [NSString stringWithFormat:@"Auto-tune: aims for %u raw fps once in the world (stand or drive steadily for ~2 minutes)", vals[idx]] : @"Auto-tune off"];
        }
        break;
    }
    case TAG_LIST_TRANSLATION:
        if (idx >= 0 && idx < 3) {
            _cfg.list_translation = (uint32_t)idx;
            const char *names[] = { "Auto (measured while playing)", "larp-gpu threads", "the game's own threads" };
            [self commitConfigWithNote:[NSString stringWithFormat:@"List translation: %s (applies on next launch)", names[idx]]];
        }
        break;
    case TAG_HITCH_THRESHOLD:
        if (idx >= 0 && idx < kHitchCount) {
            _cfg.hitch_threshold_ms = kHitchValues[idx];
            [self commitConfigWithNote:_cfg.hitch_threshold_ms == 0 ? @"Hitch WARN logging disabled (live)" : [NSString stringWithFormat:@"Hitch WARN threshold = %u ms (live)", _cfg.hitch_threshold_ms]];
        }
        break;
    default: break;
    }
}

- (void)sliderChanged:(NSSlider *)sender {
    double v = sender.doubleValue;
    NSTextField *lbl = _valLabels[@(sender.tag)];
    switch (sender.tag) {
    case TAG_FOV_SCALE:
        _cfg.fov_scale = v;
        if (lbl) lbl.stringValue = [NSString stringWithFormat:@"%.2fx", v];
        [self commitConfigWithNote:@"Camera FOV saved (applies on next launch)"];
        break;
    case TAG_HUD_SCALE:
        _cfg.hud_scale = v;
        if (lbl) lbl.stringValue = [NSString stringWithFormat:@"%.2fx", v];
        [self commitConfigWithNote:@"HUD scale saved (applies on next launch)"];
        break;
    case TAG_RENDER_SCALE:
        _cfg.render_scale = v;
        if (lbl) lbl.stringValue = [NSString stringWithFormat:@"%.0f%%", v * 100.0];
        [self commitConfigWithNote:[NSString stringWithFormat:@"Render Scale = %.0f%% (live)", v * 100.0]];
        break;
    case TAG_GAME_DRAW_SCALE:
        _cfg.game_draw_scale = (float)v;
        if (lbl) lbl.stringValue = [NSString stringWithFormat:@"%.0f%%", v * 100.0];
        [self commitConfigWithNote:[NSString stringWithFormat:@"GTA VI Draw Distance / LOD Scale = %.0f%% (live)", v * 100.0]];
        break;
    case TAG_GAME_CROWD_DENSITY:
        _cfg.game_crowd_density = (float)v;
        if (lbl) lbl.stringValue = [NSString stringWithFormat:@"%.0f%%", v * 100.0];
        [self commitConfigWithNote:[NSString stringWithFormat:@"GTA VI Pedestrian Crowd Density = %.0f%% (live)", v * 100.0]];
        break;
    case TAG_GAME_TRAFFIC_DENSITY:
        _cfg.game_traffic_density = (float)v;
        if (lbl) lbl.stringValue = [NSString stringWithFormat:@"%.0f%%", v * 100.0];
        [self commitConfigWithNote:[NSString stringWithFormat:@"GTA VI Vehicle Traffic Density = %.0f%% (live)", v * 100.0]];
        break;
    case TAG_GAME_MIP_BIAS:
        _cfg.game_mip_bias = (float)v;
        if (lbl) lbl.stringValue = [NSString stringWithFormat:@"%+.2f", v];
        [self commitConfigWithNote:[NSString stringWithFormat:@"GTA VI Manual Texture Mip Bias = %+.2f (live)", v]];
        break;
    case TAG_SHARPEN_STRENGTH:
        _cfg.sharpen_strength = v;
        if (lbl) lbl.stringValue = [NSString stringWithFormat:@"%.2f", v];
        [self commitConfigWithNote:[NSString stringWithFormat:@"Sharpening = %.2f (live)", v]];
        break;
    case TAG_AUDIO_VOL:
        _cfg.master_volume = (float)v;
        if (lbl) lbl.stringValue = [NSString stringWithFormat:@"%.0f%%", v * 100.0];
        [self commitConfigWithNote:[NSString stringWithFormat:@"Master Volume = %.0f%% (live)", v * 100.0]];
        break;
    case TAG_AIM_SENS:
        _cfg.aim_sensitivity = (float)v;
        if (lbl) lbl.stringValue = [NSString stringWithFormat:@"%.4f", v];
        [self commitConfigWithNote:[NSString stringWithFormat:@"Mouse Aim Sensitivity = %.4f (live)", v]];
        break;
    case TAG_VIB_INTENSITY:
        _cfg.vibration_intensity = (float)v;
        if (lbl) lbl.stringValue = [NSString stringWithFormat:@"%.0f%%", v * 100.0];
        [self commitConfigWithNote:[NSString stringWithFormat:@"Vibration Intensity = %.0f%% (live)", v * 100.0]];
        break;
    default: break;
    }
}

- (void)scalePresetAction:(NSButton *)sender {
    const double presets[] = { 0.50, 0.58, 0.67, 0.77, 0.87, 1.00 };
    NSInteger i = sender.tag - TAG_SCALE_PRESET_BASE;
    if (i >= 0 && i < 6) {
        _cfg.render_scale = presets[i];
        [self commitConfigWithNote:[NSString stringWithFormat:@"Render Scale set to %.0f%% (live)", presets[i] * 100.0]];
        [self scheduleRebuild];
    }
}

- (void)presetProfileAction:(NSButton *)sender {
    calvados_settings_apply_preset((int32_t)sender.tag);
    calvados_settings_get(&_cfg);
    const char *names[] = { "Performance (Low Detail)", "Balanced", "Quality (Console)" };
    NSInteger idx = sender.tag;
    [self setStatus:[NSString stringWithFormat:@"Applied preset: %s (live + saved)", (idx >= 0 && idx < 3) ? names[idx] : "Preset"] isError:NO];
    [self scheduleRebuild];
}

- (void)resetDefaultsAction:(id)sender {
    (void)sender;
    calvados_settings_reset_defaults();
    calvados_settings_get(&_cfg);
    [self setStatus:@"All settings reset to defaults (live + saved)" isError:NO];
    [self scheduleRebuild];
}

- (void)openPathAction:(NSButton *)sender {
    calvados_open_path((int32_t)sender.tag);
}

- (void)testRumbleAction:(id)sender {
    (void)sender;
    calvados_settings_test_rumble();
    [self setStatus:@"Sent test rumble pulse to controller" isError:NO];
}

- (void)toggleCursorLockAction:(id)sender {
    (void)sender;
    int32_t unlocked = calvados_settings_toggle_cursor_lock();
    [self setStatus:unlocked ? @"Cursor lock OFF (F6) — cursor stays free" : @"Cursor lock AUTO (F6) — click canvas in-world to aim" isError:NO];
    [self scheduleRebuild];
}

// ---- Keybindings Actions ----

- (void)saveBindingsAction:(id)sender {
    (void)sender;
    if (!_bindingsTextView) return;
    const char *utf8 = [_bindingsTextView.string UTF8String];
    char err[256] = {0};
    if (calvados_bindings_save(utf8, err, sizeof err)) {
        [self setStatus:@"Saved & live-reloaded bindings.ini (+ updated keyboard prompt glyphs)" isError:NO];
    } else {
        [self setStatus:[NSString stringWithFormat:@"bindings.ini error: %s", err] isError:YES];
    }
}

- (void)reloadBindingsAction:(id)sender {
    (void)sender;
    if (calvados_bindings_reload()) {
        [self setStatus:@"Reloaded bindings.ini from disk" isError:NO];
        [self scheduleRebuild];
    } else {
        [self setStatus:@"Failed to reload bindings.ini" isError:YES];
    }
}

- (void)resetBindingsAction:(id)sender {
    (void)sender;
    if (calvados_bindings_reset()) {
        [self setStatus:@"Restored default GTA VI bindings.ini (live)" isError:NO];
        [self scheduleRebuild];
    }
}

// ---- Mods Manager Actions ----

- (void)installModAction:(id)sender {
    (void)sender;
    NSOpenPanel *op = [NSOpenPanel openPanel];
    op.title = @"Install Calvados Mod";
    op.message = @"Select a .zip archive, mod folder, .dxil/.hlsl shader, bindings .ini, or loose game file";
    op.canChooseFiles = YES;
    op.canChooseDirectories = YES;
    op.allowsMultipleSelection = YES;
    if ([op runModal] == NSModalResponseOK) {
        int okCount = 0;
        char lastErr[256] = {0};
        for (NSURL *url in op.URLs) {
            if (calvados_mods_install(url.path.UTF8String, lastErr, sizeof lastErr)) {
                okCount++;
            }
        }
        if (okCount > 0) {
            [self setStatus:[NSString stringWithFormat:@"Installed %d mod(s) into ~/Games/calvados/mods/", okCount] isError:NO];
        } else {
            [self setStatus:[NSString stringWithFormat:@"Mod install failed: %s", lastErr] isError:YES];
        }
        [self scheduleRebuild];
        [self updateLiveTelemetry];
    }
}

- (void)rescanModsAction:(id)sender {
    (void)sender;
    uint32_t n = calvados_mods_rescan();
    [self setStatus:[NSString stringWithFormat:@"Rescanned ~/Games/calvados/mods/ (%u mod(s))", n] isError:NO];
    [self scheduleRebuild];
    [self updateLiveTelemetry];
}

- (void)modToggleAction:(NSButton *)sender {
    CalvadosModEntry m;
    if (calvados_mods_get((uint32_t)sender.tag, &m)) {
        BOOL on = (sender.state == NSControlStateValueOn);
        calvados_mods_set_enabled(m.id, on ? 1 : 0);
        [self setStatus:[NSString stringWithFormat:@"Mod '%s' %s", m.name, on ? "enabled" : "disabled"] isError:NO];
        [self updateLiveTelemetry];
    }
}

- (void)modMoveUpAction:(NSButton *)sender {
    CalvadosModEntry m;
    if (calvados_mods_get((uint32_t)sender.tag, &m)) {
        calvados_mods_move(m.id, -1);
        [self scheduleRebuild];
    }
}

- (void)modMoveDownAction:(NSButton *)sender {
    CalvadosModEntry m;
    if (calvados_mods_get((uint32_t)sender.tag, &m)) {
        calvados_mods_move(m.id, 1);
        [self scheduleRebuild];
    }
}

- (void)modRemoveAction:(NSButton *)sender {
    CalvadosModEntry m;
    if (calvados_mods_get((uint32_t)sender.tag, &m)) {
        if (calvados_mods_remove(m.id)) {
            [self setStatus:[NSString stringWithFormat:@"Removed mod '%s'", m.name] isError:NO];
            [self scheduleRebuild];
            [self updateLiveTelemetry];
        }
    }
}

// ---- Layout Helpers ----

- (CGFloat)addSectionHeader:(NSView *)doc y:(CGFloat)y title:(NSString *)title sub:(NSString *)sub {
    [doc addSubview:make_label(NSMakeRect(20, y, 640, 22), title, 14.5, NSFontWeightBold, col_text())];
    y += 22;
    if (sub) {
        [doc addSubview:make_label(NSMakeRect(20, y, 640, 16), sub, 11.0, NSFontWeightRegular, col_dim())];
        y += 20;
    } else {
        y += 6;
    }
    return y;
}

- (CGFloat)addToggleRow:(NSView *)card y:(CGFloat)y title:(NSString *)title on:(BOOL)on tag:(NSInteger)tag live:(BOOL)live {
    [card addSubview:make_check(NSMakeRect(14, y, 470, 22), title, on, self, @selector(checkChanged:), tag)];
    [card addSubview:make_badge(NSMakeRect(500, y + 3, 130, 16), live ? @"LIVE" : @"NEXT LAUNCH", live ? col_live() : col_warn())];
    return y + 30;
}

- (CGFloat)addPopupRow:(NSView *)card y:(CGFloat)y title:(NSString *)title items:(NSArray<NSString *> *)items sel:(NSInteger)sel tag:(NSInteger)tag live:(BOOL)live {
    [card addSubview:make_label(NSMakeRect(14, y + 4, 240, 18), title, 12.5, NSFontWeightRegular, col_text())];
    [card addSubview:make_popup(NSMakeRect(260, y, 240, 26), items, sel, self, @selector(popupChanged:), tag)];
    [card addSubview:make_badge(NSMakeRect(510, y + 5, 120, 16), live ? @"LIVE" : @"NEXT LAUNCH", live ? col_live() : col_warn())];
    return y + 34;
}

- (CGFloat)addSliderRow:(NSView *)card y:(CGFloat)y title:(NSString *)title min:(double)minV max:(double)maxV val:(double)cur fmt:(NSString *)valText tag:(NSInteger)tag live:(BOOL)live {
    [card addSubview:make_label(NSMakeRect(14, y + 3, 210, 18), title, 12.5, NSFontWeightRegular, col_text())];
    [card addSubview:make_slider(NSMakeRect(225, y + 1, 215, 22), minV, maxV, cur, self, @selector(sliderChanged:), tag)];
    NSTextField *vl = make_label(NSMakeRect(448, y + 3, 72, 18), valText, 12.0, NSFontWeightSemibold, col_accent());
    vl.alignment = NSTextAlignmentRight;
    [card addSubview:vl];
    _valLabels[@(tag)] = vl;
    [card addSubview:make_badge(NSMakeRect(525, y + 4, 105, 16), live ? @"LIVE" : @"NEXT LAUNCH", live ? col_live() : col_warn())];
    return y + 34;
}

// ---- Tab Content Builder ----

- (void)rebuildTabContent {
    @try {
    [_valLabels removeAllObjects];
    [_bindingsTextView release];
    _bindingsTextView = nil;

    CGFloat docW = _scroll.frame.size.width - 14;
    CalvadosFlippedView *doc = [[[CalvadosFlippedView alloc] initWithFrame:NSMakeRect(0, 0, docW, 600)] autorelease];
    CGFloat y = 16;

    if (_activeTab == 0) {
        // ---- TAB 0: OVERVIEW & PRESETS ----
        y = [self addSectionHeader:doc y:y title:@"Overview & Performance Presets" sub:@"Live status and one-click profiles for GTA VI on Apple Silicon."];

        NSView *c1 = make_card(NSMakeRect(20, y, docW - 40, 86));
        NSTextField *stLbl = make_label(NSMakeRect(14, 10, docW - 68, 66), @"Loading telemetry...", 11.5, NSFontWeightMedium, col_text());
        stLbl.lineBreakMode = NSLineBreakByWordWrapping;
        stLbl.maximumNumberOfLines = 4;
        [c1 addSubview:stLbl];
        _valLabels[@9001] = stLbl;
        [doc addSubview:c1];
        y += 100;

        NSView *c2 = make_card(NSMakeRect(20, y, docW - 40, 170));
        [c2 addSubview:make_label(NSMakeRect(14, 10, 400, 18), @"One-Click Real-Time Profiles & Console Tier", 12.5, NSFontWeightSemibold, col_text())];
        [c2 addSubview:make_label(NSMakeRect(14, 30, 610, 16), @"Instantly tunes Render Scale, GI, Shadows, Volumetrics, BVH, Draw Distance, Crowd/Traffic & Motion Blur.", 11.0, NSFontWeightRegular, col_dim())];
        [c2 addSubview:make_btn(NSMakeRect(14, 56, 195, 30), @"Performance (Low Detail)", self, @selector(presetProfileAction:), 0)];
        [c2 addSubview:make_btn(NSMakeRect(220, 56, 195, 30), @"Balanced", self, @selector(presetProfileAction:), 1)];
        [c2 addSubview:make_btn(NSMakeRect(426, 56, 195, 30), @"Quality (Console)", self, @selector(presetProfileAction:), 2)];
        [c2 addSubview:make_label(NSMakeRect(14, 92, 610, 16), @"Open-World FPS: Game TAA2 + Low BVH/RT Shadows + 65% Draw + 60% Crowd/Traffic  |  Balanced: 85%  |  Quality: Stock", 10.0, NSFontWeightRegular, col_dim())];
        [self addPopupRow:c2 y:122 title:@"Xbox Console Model" items:@[@"Xbox Series X (Stock 13.5 GB — Default)", @"Xbox Series S (High FPS Lightweight Open-World Profile)"] sel:(_cfg.console_model == 1 ? 1 : 0) tag:TAG_CONSOLE_MODEL live:NO];
        [doc addSubview:c2];
        y += 184;

        NSView *c3 = make_card(NSMakeRect(20, y, docW - 40, 134));
        [c3 addSubview:make_label(NSMakeRect(14, 10, 400, 18), @"Hotkeys Reference", 12.5, NSFontWeightSemibold, col_text())];
        NSTextField *hk = make_label(NSMakeRect(14, 34, 610, 90),
            @"Home / Ins / Cmd+, Toggle this Control Center overlay (also Fn+F10, Esc closes)\n"
            @"F12  /  Ctrl+Opt+O Show or hide the Performance HUD overlay (Fn+F12 on Mac keyboards)\n"
            @"Shift+F12 / Opt+F12 Move HUD corner / cycle Bar, Pill, Detailed HUD mode\n"
            @"F6                 Toggle cursor capture lock (click canvas to re-capture)\n"
            @"[  /  ]            Decrease / increase 1:1 mouse aim sensitivity live by 10%",
            11.5, NSFontWeightRegular, col_dim());
        hk.font = [NSFont monospacedSystemFontOfSize:11.0 weight:NSFontWeightRegular];
        hk.maximumNumberOfLines = 6;
        [c3 addSubview:hk];
        [doc addSubview:c3];
        y += 148;

    } else if (_activeTab == 1) {
        // ---- TAB 1: DISPLAY & GRAPHICS ----
        y = [self addSectionHeader:doc y:y title:@"Display & Graphics" sub:@"True multi-monitor & any-aspect support (16:9, 16:10, 21:9, 32:9), aspect-fit scaling, FOV, and HUD."];

        NSView *c0 = make_card(NSMakeRect(20, y, docW - 40, 38));
        NSTextField *dispLbl = make_label(NSMakeRect(14, 10, docW - 68, 18), @"Reading monitor & camera aspect...", 11.5, NSFontWeightMedium, col_accent());
        [c0 addSubview:dispLbl];
        _valLabels[@9004] = dispLbl;
        [doc addSubview:c0];
        y += 50;

        NSView *c1 = make_card(NSMakeRect(20, y, docW - 40, 250));
        CGFloat cy = 12;
        NSMutableArray<NSString *> *monItems = [NSMutableArray arrayWithObject:@"Primary Display (Main)"];
        uint32_t dCount = calvados_display_count();
        for (uint32_t i = 0; i < dCount && i < 16; i++) {
            uint32_t mw = 0, mh = 0, mhz = 60;
            int32_t isMain = 0;
            char mname[96] = {0};
            if (calvados_display_info(i, &mw, &mh, &mhz, &isMain, mname, sizeof mname)) {
                [monItems addObject:[NSString stringWithFormat:@"%u: %s (%ux%u @ %uHz)", i + 1, mname, mw, mh, mhz]];
            }
        }
        NSInteger monSel = (_cfg.display_index < monItems.count) ? (NSInteger)_cfg.display_index : 0;
        cy = [self addPopupRow:c1 y:cy title:@"Target Monitor" items:monItems sel:monSel tag:TAG_DISPLAY_INDEX live:YES];
        cy = [self addPopupRow:c1 y:cy title:@"Window Scaling Mode" items:@[@"Aspect Fit (Never Stretch — Bars if Diff)", @"Fill / Crop (Keep Aspect)", @"Stretch to Fill Window"] sel:_cfg.scaling_mode tag:TAG_SCALING_MODE live:YES];
        cy = [self addToggleRow:c1 y:cy title:@"VSync (CAMetalLayer displaySyncEnabled)" on:_cfg.vsync tag:TAG_VSYNC live:YES];
        cy = [self addPopupRow:c1 y:cy title:@"Swapchain Drawables" items:@[@"2 — Double-Buffered (Lowest Latency)", @"3 — Triple-Buffered (Smoother Pacing)"] sel:(_cfg.max_drawables == 3 ? 1 : 0) tag:TAG_MAX_DRAWABLES live:YES];
        cy = [self addToggleRow:c1 y:cy title:@"Fullscreen Window" on:_cfg.fullscreen tag:TAG_FULLSCREEN live:YES];
        cy = [self addToggleRow:c1 y:cy title:@"HDR Output (High Dynamic Range)" on:_cfg.hdr tag:TAG_HDR live:YES];
        [self addPopupRow:c1 y:cy title:@"Ultrawide UI Layout Mode" items:@[@"Scaled (4K Proportions — Recommended)", @"Native (1:1 Unscaled — Full Width)"] sel:(_cfg.hud_mode == 1 ? 1 : 0) tag:TAG_HUD_MODE live:NO];
        [doc addSubview:c1];
        y += 264;

        NSView *c2 = make_card(NSMakeRect(20, y, docW - 40, 184));
        cy = 12;
        NSInteger resIdx = 0;
        for (int i = 0; i < kResCount; i++) {
            if (strcasecmp(_cfg.resolution, kResPresets[i]) == 0) { resIdx = i; break; }
        }
        NSArray<NSString *> *resLabels = @[
            @"Auto (Match Monitor Aspect)",
            @"Native Display (Raw Pixels)",
            @"3840x2160 (16:9 4K UHD)",
            @"2560x1440 (16:9 QHD)",
            @"1920x1080 (16:9 FHD)",
            @"1280x720 (16:9 HD)",
            @"3456x2234 (16:10 MacBook Pro 16\")",
            @"3024x1964 (16:10 MacBook Pro 14\")",
            @"2560x1600 (16:10 WQXGA)",
            @"1920x1200 (16:10 WUXGA)",
            @"5120x2160 (21:9 5K2K Ultrawide)",
            @"3440x1440 (21:9 UWQHD)",
            @"2560x1080 (21:9 UWFHD — Recommended)",
            @"2048x858 (21:9 Performance)",
            @"1920x804 (21:9 Max FPS)",
            @"5120x1440 (32:9 Super-Ultrawide)",
            @"3840x1080 (32:9 DFHD)"
        ];
        cy = [self addPopupRow:c2 y:cy title:@"Target Output Resolution" items:resLabels sel:resIdx tag:TAG_RESOLUTION live:NO];
        cy = [self addToggleRow:c2 y:cy title:@"Auto-Enable Any-Aspect / Ultrawide Camera & UI Patches" on:_cfg.ultrawide tag:TAG_ULTRAWIDE live:NO];
        cy = [self addToggleRow:c2 y:cy title:@"Zoom Loading Screen Art to Fill (Unchecked = 16:9 Pillarboxed)" on:_cfg.loading_art_fill tag:TAG_LOADING_ART live:NO];
        cy = [self addSliderRow:c2 y:cy title:@"Camera FOV Scale" min:0.50 max:2.00 val:_cfg.fov_scale fmt:[NSString stringWithFormat:@"%.2fx", _cfg.fov_scale] tag:TAG_FOV_SCALE live:NO];
        [self addSliderRow:c2 y:cy title:@"HUD Scale Multiplier" min:0.80 max:2.00 val:_cfg.hud_scale fmt:[NSString stringWithFormat:@"%.2fx", _cfg.hud_scale] tag:TAG_HUD_SCALE live:NO];
        [doc addSubview:c2];
        y += 198;

    } else if (_activeTab == 2) {
        // ---- TAB 2: UPSCALER & FRAME GENERATION ----
        y = [self addSectionHeader:doc y:y title:@"Upscaler & Frame Generation" sub:@"Frame Generation is AMD FSR 3.1 (its runtime in ~/Games/calvados/vendor). It doubles shown frames but holds one back: AMD advises 60+ real fps for it to feel smooth."];

        NSView *c1 = make_card(NSMakeRect(20, y, docW - 40, 230));
        CGFloat cy = 12;
        cy = [self addPopupRow:c1 y:cy title:@"Upscaler Backend" items:@[@"AMD FSR 3.1 (also feeds Frame Gen)", @"Apple MetalFX Temporal Scaler", @"Game Built-in TAA2 (no Frame Gen)"] sel:(_cfg.upscaler == 2 ? 0 : (_cfg.upscaler == 1 ? 1 : 2)) tag:TAG_UPSCALER live:YES];
        cy = [self addSliderRow:c1 y:cy title:@"MetalFX Render Scale (<=2x)" min:0.50 max:1.00 val:_cfg.render_scale fmt:[NSString stringWithFormat:@"%.0f%%", _cfg.render_scale * 100.0] tag:TAG_RENDER_SCALE live:YES];
        [c1 addSubview:make_label(NSMakeRect(14, cy + 4, 120, 18), @"Quick Presets:", 11.5, NSFontWeightRegular, col_dim())];
        NSArray<NSString *> *pLabels = @[@"50% Perf", @"58% Bal", @"67% Qual", @"77% UQ", @"87% High", @"100% Native"];
        for (NSInteger i = 0; i < 6; i++) {
            [c1 addSubview:make_btn(NSMakeRect(130 + i * 84, cy, 80, 24), pLabels[i], self, @selector(scalePresetAction:), TAG_SCALE_PRESET_BASE + i)];
        }
        cy += 34;
        NSInteger tsSel = 0;
        if (_cfg.game_title_scaling_mode == 1) tsSel = 1;
        else if (_cfg.game_title_scaling_mode == 2) tsSel = 2;
        else if (_cfg.game_title_scaling_mode == 3) tsSel = 3;
        else if (_cfg.game_title_scaling_mode == 0) tsSel = 4;
        cy = [self addPopupRow:c1 y:cy title:@"Game TAA2 Render Scale" items:@[@"Title Default (2/3)", @"1/2 Scale (Fastest TAA2)", @"2/3 Scale (Stock)", @"3/4 Scale", @"1/1 Scale (Full Native)"] sel:tsSel tag:TAG_GAME_TITLE_SCALE live:YES];
        NSInteger fpsSel = 0;
        if (_cfg.game_frame_rate_cap == 30) fpsSel = 1;
        else if (_cfg.game_frame_rate_cap == 40) fpsSel = 2;
        else if (_cfg.game_frame_rate_cap >= 60) fpsSel = 3;
        cy = [self addPopupRow:c1 y:cy title:@"In-Game Frame-Rate Cap" items:@[@"Title Default (30)", @"30 FPS", @"40 FPS", @"60 FPS"] sel:fpsSel tag:TAG_GAME_FPS_CAP live:YES];
        [c1 addSubview:make_label(NSMakeRect(14, cy, 610, 18), @"MetalFX enforces even dimensions & <=3.0x ratio; TAA2 scale applies when Game Built-in TAA2 is active.", 10.5, NSFontWeightRegular, col_dim())];
        [doc addSubview:c1];
        y += 244;

        NSView *c2 = make_card(NSMakeRect(20, y, docW - 40, 128));
        cy = 12;
        cy = [self addPopupRow:c2 y:cy title:@"Sharpening Filter" items:@[@"AMD FidelityFX RCAS (Anti-Ringing)", @"AMD FidelityFX CAS (Contrast Adaptive)"] sel:_cfg.sharpen_mode tag:TAG_SHARPEN_MODE live:YES];
        cy = [self addSliderRow:c2 y:cy title:@"Sharpening Strength" min:0.0 max:1.0 val:_cfg.sharpen_strength fmt:[NSString stringWithFormat:@"%.2f", _cfg.sharpen_strength] tag:TAG_SHARPEN_STRENGTH live:YES];
        [self addPopupRow:c2 y:cy title:@"Frame Generation" items:@[@"Off (Recommended under 40 real fps)", @"2x AMD FSR 3.1 Frame Gen (built-in if not installed; ~1 frame of delay)"] sel:_cfg.frame_gen tag:TAG_FRAME_GEN live:YES];
        [doc addSubview:c2];
        y += 142;

    } else if (_activeTab == 3) {
        // ---- TAB 3: RAY TRACING & SHADERS ----
        y = [self addSectionHeader:doc y:y title:@"Ray Tracing, Shaders & GPU Memory" sub:@"Hardware DXR ray-query bypass, mesh-fallback batching, mip drop, VRAM cap, and shader strips."];

        NSView *c0 = make_card(NSMakeRect(20, y, docW - 40, 434));
        CGFloat cy0 = 10;
        [c0 addSubview:make_label(NSMakeRect(14, cy0, 560, 18), @"GTA VI Core Engine & Open-World Population (Live)", 12.5, NSFontWeightSemibold, col_text())];
        cy0 += 24;
        NSArray<NSString *> *qItems = @[@"Title Default", @"Low (Fastest)", @"Medium", @"High", @"Ultra"];
        cy0 = [self addToggleRow:c0 y:cy0 title:@"Motion Blur (Off removes low-FPS character smearing)" on:_cfg.game_motion_blur tag:TAG_GAME_MOTION_BLUR live:YES];
        cy0 = [self addPopupRow:c0 y:cy0 title:@"Global Illumination (RTGI) (Exp)" items:qItems sel:(_cfg.game_gi_quality + 1) tag:TAG_GAME_GI live:YES];
        cy0 = [self addPopupRow:c0 y:cy0 title:@"Reflection Quality" items:qItems sel:(_cfg.game_reflection_quality + 1) tag:TAG_GAME_REFL live:YES];
        cy0 = [self addPopupRow:c0 y:cy0 title:@"Shadow Quality (Exp; Low=glitches)" items:qItems sel:(_cfg.game_shadow_quality + 1) tag:TAG_GAME_SHADOWS live:YES];
        cy0 = [self addPopupRow:c0 y:cy0 title:@"RT Shadows Quality" items:qItems sel:(_cfg.game_rt_shadows + 1) tag:TAG_GAME_RT_SHADOWS live:YES];
        cy0 = [self addPopupRow:c0 y:cy0 title:@"Volumetrics & Fog (Exp; Low=seams)" items:qItems sel:(_cfg.game_volumetrics_quality + 1) tag:TAG_GAME_VOLUMETRICS live:YES];
        cy0 = [self addPopupRow:c0 y:cy0 title:@"Lighting Quality (Exp)" items:qItems sel:(_cfg.game_lighting_quality + 1) tag:TAG_GAME_LIGHTING live:YES];
        cy0 = [self addPopupRow:c0 y:cy0 title:@"RT BVH Structure Quality" items:qItems sel:(_cfg.game_bvh_quality + 1) tag:TAG_GAME_BVH live:YES];
        cy0 = [self addPopupRow:c0 y:cy0 title:@"Hair Simulation Quality" items:qItems sel:(_cfg.game_hair_quality + 1) tag:TAG_GAME_HAIR live:YES];
        cy0 = [self addSliderRow:c0 y:cy0 title:@"Draw Distance / LOD Scale" min:0.20 max:1.50 val:_cfg.game_draw_scale fmt:[NSString stringWithFormat:@"%.0f%%", _cfg.game_draw_scale * 100.0] tag:TAG_GAME_DRAW_SCALE live:YES];
        cy0 = [self addSliderRow:c0 y:cy0 title:@"Crowd Density (Ambient Peds)" min:0.00 max:1.50 val:_cfg.game_crowd_density fmt:[NSString stringWithFormat:@"%.0f%%", _cfg.game_crowd_density * 100.0] tag:TAG_GAME_CROWD_DENSITY live:YES];
        [self addSliderRow:c0 y:cy0 title:@"Traffic Density (Road & Parked Cars)" min:0.00 max:1.50 val:_cfg.game_traffic_density fmt:[NSString stringWithFormat:@"%.0f%%", _cfg.game_traffic_density * 100.0] tag:TAG_GAME_TRAFFIC_DENSITY live:YES];
        [doc addSubview:c0];
        y += 448;

        NSView *c0b = make_card(NSMakeRect(20, y, docW - 40, 446));
        CGFloat cy0b = 10;
        [c0b addSubview:make_label(NSMakeRect(14, cy0b, 560, 18), @"GTA VI Advanced World & Detail Quality (Hands-On Engine Knobs)", 12.5, NSFontWeightSemibold, col_text())];
        cy0b += 24;
        cy0b = [self addPopupRow:c0b y:cy0b title:@"Particles Quality" items:qItems sel:(_cfg.game_particles_quality + 1) tag:TAG_GAME_PARTICLES live:YES];
        cy0b = [self addPopupRow:c0b y:cy0b title:@"Decals Quality" items:qItems sel:(_cfg.game_decals_quality + 1) tag:TAG_GAME_DECALS live:YES];
        cy0b = [self addPopupRow:c0b y:cy0b title:@"Trees & Foliage Quality (Exp)" items:qItems sel:(_cfg.game_trees_quality + 1) tag:TAG_GAME_TREES live:YES];
        cy0b = [self addPopupRow:c0b y:cy0b title:@"Tree Tessellation" items:@[@"Title Default", @"Off (Faster Open-World)", @"On"] sel:(_cfg.game_tree_tessellation + 1) tag:TAG_GAME_TREE_TESS live:YES];
        cy0b = [self addPopupRow:c0b y:cy0b title:@"Terrain & Surface Tessellation (Exp)" items:qItems sel:(_cfg.game_tessellation_quality + 1) tag:TAG_GAME_TESSELLATION live:YES];
        cy0b = [self addPopupRow:c0b y:cy0b title:@"Water & Water SSR Quality" items:qItems sel:(_cfg.game_water_quality + 1) tag:TAG_GAME_WATER live:YES];
        cy0b = [self addPopupRow:c0b y:cy0b title:@"Subsurface Scattering (Exp)" items:qItems sel:(_cfg.game_subsurface_quality + 1) tag:TAG_GAME_SUBSURFACE live:YES];
        cy0b = [self addPopupRow:c0b y:cy0b title:@"Mirror Reflections Quality" items:qItems sel:(_cfg.game_mirror_quality + 1) tag:TAG_GAME_MIRROR live:YES];
        cy0b = [self addPopupRow:c0b y:cy0b title:@"Grass Shadows Quality" items:qItems sel:(_cfg.game_grass_shadows + 1) tag:TAG_GAME_GRASS_SHADOWS live:YES];
        NSInteger ssroSel = 0;
        if (_cfg.game_ssro_samples == 1) ssroSel = 1;
        else if (_cfg.game_ssro_samples == 2) ssroSel = 2;
        else if (_cfg.game_ssro_samples == 4) ssroSel = 3;
        else if (_cfg.game_ssro_samples >= 8) ssroSel = 4;
        cy0b = [self addPopupRow:c0b y:cy0b title:@"Screen-Space Samples (SSRO)" items:@[@"Title Default", @"1 Sample (Fastest)", @"2 Samples", @"4 Samples", @"8 Samples"] sel:ssroSel tag:TAG_GAME_SSRO live:YES];
        cy0b = [self addPopupRow:c0b y:cy0b title:@"In-Game TAA Mode" items:@[@"Title Default", @"Off", @"TAA 1", @"TAA 2"] sel:(_cfg.game_taa_mode + 1) tag:TAG_GAME_TAA_MODE live:YES];
        [self addSliderRow:c0b y:cy0b title:@"Manual Texture Mip Bias" min:-2.0 max:1.0 val:_cfg.game_mip_bias fmt:[NSString stringWithFormat:@"%+.2f", _cfg.game_mip_bias] tag:TAG_GAME_MIP_BIAS live:YES];
        [doc addSubview:c0b];
        y += 460;

        NSView *c1 = make_card(NSMakeRect(20, y, docW - 40, 308));
        CGFloat cy = 12;
        cy = [self addToggleRow:c1 y:cy title:@"Live Hardware Ray Queries (Required for GTA VI lighting — off = black interiors)" on:_cfg.rt_live_trace tag:TAG_RT_LIVE live:YES];
        NSInteger rtRateSel = (_cfg.rt_update_rate >= 1 && _cfg.rt_update_rate <= 4) ? (NSInteger)(_cfg.rt_update_rate - 1) : 0;
        cy = [self addPopupRow:c1 y:cy title:@"RT BVH/TLAS Update Rate (LARP_RT_THROTTLE)" items:@[@"Every Frame (1x — Recommended, Clean Faces)", @"Half Rate (1/2 — Exp: May Flicker Faces)", @"Third Rate (1/3 — Exp)", @"Quarter Rate (1/4 — Exp)"] sel:rtRateSel tag:TAG_RT_UPDATE_RATE live:YES];
        cy = [self addToggleRow:c1 y:cy title:@"Build RT Acceleration Structures at Startup (CALVADOS_RT)" on:_cfg.rt_bvh_startup tag:TAG_RT_BVH live:NO];
        cy = [self addToggleRow:c1 y:cy title:@"Mesh Fallback Render-Pass Batching (LARP_MESH_BATCH)" on:_cfg.mesh_batch tag:TAG_MESH_BATCH live:YES];
        cy = [self addToggleRow:c1 y:cy title:@"Async Submit-Ahead Thread (LARP_SUBMIT_AHEAD — Overlaps CPU & GPU)" on:_cfg.submit_ahead tag:TAG_SUBMIT_AHEAD live:NO];
        cy = [self addToggleRow:c1 y:cy title:@"Async Compute Queue (LARP_ASYNC_COMPUTE)" on:_cfg.async_compute tag:TAG_ASYNC_COMPUTE live:NO];
        cy = [self addPopupRow:c1 y:cy title:@"Texture Mip Drop Level" items:@[@"0 — Full Resolution", @"1 — Drop 1 Mip (High)", @"2 — Drop 2 Mips (Medium)", @"3 — Drop 3 Mips (Low)", @"4 — Drop 4 Mips (Ultra Low)"] sel:_cfg.texture_mip_drop tag:TAG_MIP_DROP live:YES];
        NSInteger vIdx = 0;
        for (int i = 0; i < kVramCount; i++) if (_cfg.vram_budget_gb == kVramValues[i]) { vIdx = i; break; }
        cy = [self addPopupRow:c1 y:cy title:@"GPU Memory Budget Cap" items:@[@"Auto (Unified Memory Target)", @"8 GB", @"12 GB", @"16 GB", @"20 GB", @"24 GB"] sel:vIdx tag:TAG_VRAM_BUDGET live:YES];
        NSTextField *meshLbl = make_label(NSMakeRect(14, cy + 2, 610, 18), @"", 11.0, NSFontWeightMedium, col_accent());
        [c1 addSubview:meshLbl];
        _valLabels[@9003] = meshLbl;
        [doc addSubview:c1];
        y += 322;

        NSView *c2 = make_card(NSMakeRect(20, y, docW - 40, 178));
        cy = 10;
        [c2 addSubview:make_label(NSMakeRect(14, cy, 400, 18), @"Post-Processing Shader Strips", 12.5, NSFontWeightSemibold, col_text())];
        cy += 24;
        cy = [self addToggleRow:c2 y:cy title:@"Keep Depth of Field" on:_cfg.postfx_dof tag:TAG_POSTFX_DOF live:NO];
        cy = [self addToggleRow:c2 y:cy title:@"Keep Screen Vignette" on:_cfg.postfx_vignette tag:TAG_POSTFX_VIG live:NO];
        cy = [self addToggleRow:c2 y:cy title:@"Keep Dark Screen Edges Gradient" on:_cfg.postfx_dark_edges tag:TAG_POSTFX_EDGES live:NO];
        [self addToggleRow:c2 y:cy title:@"Keep Heat Haze Shimmer" on:_cfg.postfx_heat_haze tag:TAG_POSTFX_HAZE live:NO];
        [doc addSubview:c2];
        y += 192;

        NSView *c3 = make_card(NSMakeRect(20, y, docW - 40, 56));
        [c3 addSubview:make_btn(NSMakeRect(14, 14, 190, 28), @"Open shader-replace/", self, @selector(openPathAction:), 2)];
        [c3 addSubview:make_btn(NSMakeRect(216, 14, 190, 28), @"Open Shader Cache/", self, @selector(openPathAction:), 3)];
        [c3 addSubview:make_btn(NSMakeRect(418, 14, 200, 28), @"Open convert-check/", self, @selector(openPathAction:), 4)];
        [doc addSubview:c3];
        y += 70;

    } else if (_activeTab == 4) {
        // ---- TAB 4: AUDIO ----
        y = [self addSectionHeader:doc y:y title:@"Audio (CoreAudio WASAPI / Spatial / XAudio2)" sub:@"Lock-free master gain, mute, and live CoreAudio render stream diagnostics."];

        NSView *c1 = make_card(NSMakeRect(20, y, docW - 40, 118));
        CGFloat cy = 14;
        cy = [self addSliderRow:c1 y:cy title:@"Master Output Volume" min:0.0 max:1.5 val:_cfg.master_volume fmt:[NSString stringWithFormat:@"%.0f%%", _cfg.master_volume * 100.0] tag:TAG_AUDIO_VOL live:YES];
        cy = [self addToggleRow:c1 y:cy title:@"Mute All Game Audio" on:_cfg.muted tag:TAG_AUDIO_MUTE live:YES];
        NSTextField *aLbl = make_label(NSMakeRect(14, cy + 4, 610, 18), @"", 11.5, NSFontWeightMedium, col_accent());
        [c1 addSubview:aLbl];
        _valLabels[@9002] = aLbl;
        [doc addSubview:c1];
        y += 132;

    } else if (_activeTab == 5) {
        // ---- TAB 5: INPUT, CONTROLLER, VIBRATION & KEYBINDINGS ----
        y = [self addSectionHeader:doc y:y title:@"Input, Mouse, Controller & Keybindings" sub:@"1:1 mouse aiming, Scaleform prompt glyphs, CoreHaptics controller rumble, and live bindings.ini editor."];

        NSView *c1 = make_card(NSMakeRect(20, y, docW - 40, 276));
        CGFloat cy = 10;
        cy = [self addToggleRow:c1 y:cy title:@"Enable Mouse & Keyboard Emulation (MnK)" on:_cfg.mnk_enabled tag:TAG_MNK_ENABLED live:YES];
        cy = [self addToggleRow:c1 y:cy title:@"1:1 Native Raw Mouse Aiming" on:_cfg.native_aim tag:TAG_NATIVE_AIM live:YES];
        cy = [self addSliderRow:c1 y:cy title:@"Mouse Aim Sensitivity" min:0.0002 max:0.0080 val:_cfg.aim_sensitivity fmt:[NSString stringWithFormat:@"%.4f", _cfg.aim_sensitivity] tag:TAG_AIM_SENS live:YES];
        cy = [self addToggleRow:c1 y:cy title:@"Invert Mouse Y-Axis" on:_cfg.invert_y tag:TAG_INVERT_Y live:YES];
        cy = [self addPopupRow:c1 y:cy title:@"On-Screen Button Prompts" items:@[@"Auto (Live Switch KBM / PS / Xbox)", @"Keyboard & Mouse Key Caps", @"PlayStation DualSense Symbols", @"Stock Xbox Symbols"] sel:_cfg.prompt_mode tag:TAG_PROMPT_MODE live:YES];
        cy = [self addToggleRow:c1 y:cy title:@"Controller Vibration / Rumble (CoreHaptics)" on:_cfg.vibration_enabled tag:TAG_VIB_ENABLED live:YES];
        cy = [self addSliderRow:c1 y:cy title:@"Vibration Intensity" min:0.0 max:1.0 val:_cfg.vibration_intensity fmt:[NSString stringWithFormat:@"%.0f%%", _cfg.vibration_intensity * 100.0] tag:TAG_VIB_INTENSITY live:YES];

        CalvadosLiveStats st;
        memset(&st, 0, sizeof st);
        calvados_settings_live_stats(&st);
        char padName[96] = {0};
        calvados_input_pad_name(padName, sizeof padName);
        [c1 addSubview:make_btn(NSMakeRect(14, cy, 185, 26), st.cursor_unlocked ? @"Cursor Lock: OFF (Enable)" : @"Cursor Lock: AUTO (Unlock)", self, @selector(toggleCursorLockAction:), TAG_CURSOR_LOCK)];
        [c1 addSubview:make_btn(NSMakeRect(208, cy, 130, 26), @"Test Rumble", self, @selector(testRumbleAction:), TAG_TEST_RUMBLE)];
        [c1 addSubview:make_label(NSMakeRect(348, cy + 5, 280, 18), [NSString stringWithFormat:@"Pad: %s", padName[0] ? padName : "None connected"], 11.0, NSFontWeightMedium, col_dim())];
        [doc addSubview:c1];
        y += 290;

        NSView *c2 = make_card(NSMakeRect(20, y, docW - 40, 250));
        [c2 addSubview:make_label(NSMakeRect(14, 10, 420, 18), @"Keybindings Editor (~/Games/calvados/bindings.ini)", 12.5, NSFontWeightSemibold, col_text())];
        [c2 addSubview:make_badge(NSMakeRect(500, 11, 130, 16), @"LIVE RELOAD", col_live())];

        NSScrollView *tvScroll = [[[NSScrollView alloc] initWithFrame:NSMakeRect(14, 34, docW - 68, 170)] autorelease];
        tvScroll.hasVerticalScroller = YES;
        tvScroll.borderType = NSBezelBorder;
        NSTextView *tv = [[[NSTextView alloc] initWithFrame:NSMakeRect(0, 0, docW - 84, 170)] autorelease];
        tv.editable = YES;
        tv.richText = NO;
        tv.automaticQuoteSubstitutionEnabled = NO;
        tv.automaticDashSubstitutionEnabled = NO;
        tv.font = [NSFont monospacedSystemFontOfSize:11.5 weight:NSFontWeightRegular];
        tv.textColor = col_text();
        tv.backgroundColor = [NSColor colorWithWhite:0.08 alpha:0.95];
        char buf[16384] = {0};
        calvados_bindings_read(buf, sizeof buf);
        tv.string = [NSString stringWithUTF8String:buf] ?: @"";
        tvScroll.documentView = tv;
        _bindingsTextView = [tv retain];
        [c2 addSubview:tvScroll];

        [c2 addSubview:make_btn(NSMakeRect(14, 212, 165, 26), @"Apply & Reload Live", self, @selector(saveBindingsAction:), 0)];
        [c2 addSubview:make_btn(NSMakeRect(188, 212, 130, 26), @"Reload From Disk", self, @selector(reloadBindingsAction:), 0)];
        [c2 addSubview:make_btn(NSMakeRect(326, 212, 145, 26), @"Reset Defaults", self, @selector(resetBindingsAction:), 0)];
        [c2 addSubview:make_btn(NSMakeRect(480, 212, 145, 26), @"Open bindings.ini", self, @selector(openPathAction:), 6)];
        [doc addSubview:c2];
        y += 264;

    } else if (_activeTab == 6) {
        // ---- TAB 6: MODS MANAGER ----
        y = [self addSectionHeader:doc y:y title:@"Mods Manager" sub:@"Install, toggle, and prioritize file overrides, shader overrides (.dxil/.hlsl), and input presets in ~/Games/calvados/mods/."];

        NSView *bar = make_card(NSMakeRect(20, y, docW - 40, 52));
        [bar addSubview:make_btn(NSMakeRect(14, 12, 155, 28), @"+ Install Mod...", self, @selector(installModAction:), 0)];
        [bar addSubview:make_btn(NSMakeRect(180, 12, 110, 28), @"Rescan", self, @selector(rescanModsAction:), 0)];
        [bar addSubview:make_btn(NSMakeRect(300, 12, 160, 28), @"Open Mods Folder", self, @selector(openPathAction:), 1)];
        [bar addSubview:make_label(NSMakeRect(470, 17, 165, 18), @"Supports .zip, folder, .dxil, .ini", 10.5, NSFontWeightRegular, col_dim())];
        [doc addSubview:bar];
        y += 64;

        uint32_t count = calvados_mods_count();
        CGFloat listH = (count == 0) ? 92.0 : (16.0 + count * 42.0);
        NSView *listCard = make_card(NSMakeRect(20, y, docW - 40, listH));
        if (count == 0) {
            [listCard addSubview:make_label(NSMakeRect(18, 18, 600, 22), @"No mods installed yet.", 13.0, NSFontWeightSemibold, col_text())];
            [listCard addSubview:make_label(NSMakeRect(18, 44, 600, 34),
                @"Click '+ Install Mod...' to pick a .zip, folder, .dxil shader, or bindings.ini preset.\n"
                @"File mods override G:\\<relative path> via <mod>/files/...; shaders sync into shader-replace/.",
                11.0, NSFontWeightRegular, col_dim())];
        } else {
            for (uint32_t i = 0; i < count; i++) {
                CalvadosModEntry m;
                if (!calvados_mods_get(i, &m)) continue;
                CGFloat ry = 10.0 + i * 42.0;
                NSString *title = [NSString stringWithFormat:@"%u. %s", i + 1, m.name];
                [listCard addSubview:make_check(NSMakeRect(14, ry + 6, 275, 22), title, m.enabled != 0, self, @selector(modToggleAction:), i)];
                [listCard addSubview:make_label(NSMakeRect(295, ry + 9, 130, 18),
                    [NSString stringWithFormat:@"%s  •  %u file%s", m.kind, m.file_count, m.file_count == 1 ? "" : "s"],
                    11.0, NSFontWeightMedium, col_accent())];
                [listCard addSubview:make_btn(NSMakeRect(435, ry + 4, 42, 26), @"Up", self, @selector(modMoveUpAction:), i)];
                [listCard addSubview:make_btn(NSMakeRect(481, ry + 4, 52, 26), @"Down", self, @selector(modMoveDownAction:), i)];
                [listCard addSubview:make_btn(NSMakeRect(540, ry + 4, 86, 26), @"Remove", self, @selector(modRemoveAction:), i)];
            }
        }
        [doc addSubview:listCard];
        y += listH + 16;

    } else if (_activeTab == 7) {
        // ---- TAB 7: HUD OVERLAY & SYSTEM ----
        y = [self addSectionHeader:doc y:y title:@"Performance HUD (F12) & System" sub:@"Configure the separate F12 telemetry HUD, watchdog, pipeline convert check, and diagnostic files."];

        NSView *c1 = make_card(NSMakeRect(20, y, docW - 40, 118));
        CGFloat cy = 12;
        cy = [self addToggleRow:c1 y:cy title:@"Show Performance HUD Overlay (F12)" on:_cfg.overlay_visible tag:TAG_OV_VISIBLE live:YES];
        cy = [self addPopupRow:c1 y:cy title:@"HUD Layout Mode" items:@[@"Horizontal Bar (Ultra-Clean)", @"Minimal FPS Pill", @"Detailed Telemetry Card"] sel:_cfg.overlay_mode tag:TAG_OV_MODE live:YES];
        [self addPopupRow:c1 y:cy title:@"HUD Corner Position" items:@[@"Top-Left", @"Top-Right", @"Bottom-Right", @"Bottom-Left"] sel:_cfg.overlay_corner tag:TAG_OV_CORNER live:YES];
        [doc addSubview:c1];
        y += 132;

        NSView *c2 = make_card(NSMakeRect(20, y, docW - 40, 258));
        cy = 12;
        cy = [self addPopupRow:c2 y:cy title:@"Xbox Console Model (CALVADOS_CONSOLE)" items:@[@"Xbox Series X (Stock 13.5 GB — Default)", @"Xbox Series S (High FPS Lightweight Open-World Profile)"] sel:(_cfg.console_model == 1 ? 1 : 0) tag:TAG_CONSOLE_MODEL live:NO];
        cy = [self addToggleRow:c2 y:cy title:@"Feed Game Watchdog (CALVADOS_WATCHDOG=fed — prevents compile timeouts)" on:_cfg.watchdog_fed tag:TAG_WATCHDOG live:NO];
        cy = [self addToggleRow:c2 y:cy title:@"D3DMetal Pipeline Convert Check (CALVADOS_CONVERT_CHECK)" on:_cfg.convert_check tag:TAG_CONVERT_CHECK live:NO];
        NSInteger gIdx = 0;
        if (strcasecmp(_cfg.guard_mode, "off") == 0) gIdx = 1;
        else if (strcasecmp(_cfg.guard_mode, "all") == 0) gIdx = 2;
        cy = [self addPopupRow:c2 y:cy title:@"XMem Memory Guard Mode" items:@[@"arena (Recommended on Rosetta)", @"off (Copy Whole)", @"all (Debug Only)"] sel:gIdx tag:TAG_GUARD_MODE live:NO];
        NSInteger tIdx = _cfg.auto_tune_fps >= 60 ? 3 : _cfg.auto_tune_fps >= 40 ? 2 : _cfg.auto_tune_fps >= 30 ? 1 : 0;
        cy = [self addPopupRow:c2 y:cy title:@"Auto-Tune Graphics for Raw FPS (in the world)" items:@[@"Off", @"30 fps (lowers settings step by step, keeps only what helps)", @"40 fps", @"60 fps"] sel:tIdx tag:TAG_AUTO_TUNE live:YES];
        cy = [self addPopupRow:c2 y:cy title:@"Draw-Call Translation (CPU)" items:@[@"Auto: measured while playing (Recommended)", @"larp-gpu's threads (one per fast core)", @"The game's own threads"] sel:_cfg.list_translation tag:TAG_LIST_TRANSLATION live:NO];
        NSInteger hIdx = 3; // 150 ms default
        for (int i = 0; i < kHitchCount; i++) {
            if (_cfg.hitch_threshold_ms == kHitchValues[i]) { hIdx = i; break; }
        }
        [self addPopupRow:c2 y:cy title:@"Hitch Warning Log Threshold" items:@[@"Off (No Hitch Log Spam)", @"65 ms (Strict 60 FPS)", @"100 ms", @"150 ms (Recommended)", @"250 ms (Major Stutters)", @"500 ms (Freezes Only)"] sel:hIdx tag:TAG_HITCH_THRESHOLD live:YES];
        [doc addSubview:c2];
        y += 272;

        NSView *c3 = make_card(NSMakeRect(20, y, docW - 40, 56));
        [c3 addSubview:make_btn(NSMakeRect(14, 14, 190, 28), @"Open settings.ini", self, @selector(openPathAction:), 5)];
        [c3 addSubview:make_btn(NSMakeRect(216, 14, 190, 28), @"Open last-run.log", self, @selector(openPathAction:), 7)];
        [c3 addSubview:make_btn(NSMakeRect(418, 14, 200, 28), @"Open ~/Games/calvados/", self, @selector(openPathAction:), 0)];
        [doc addSubview:c3];
        y += 70;
    }

    if (y < _scroll.frame.size.height) y = _scroll.frame.size.height;
    doc.frame = NSMakeRect(0, 0, docW, y);
    _scroll.documentView = doc;
    [self updateLiveTelemetry];
    } @catch (NSException *ex) {
        fprintf(stderr, "calvados: Control Center UI exception: %s: %s\n", ex.name.UTF8String, ex.reason.UTF8String);
        [self setStatus:[NSString stringWithFormat:@"UI error: %@", ex.reason] isError:YES];
    }
}

@end

// ---- C Entry Points (called from appkit.m and Rust) ----

void calvados_settings_ui_attach(NSWindow *window) {
    // Record the parent game window; instantiate the Control Center lazily on first open so
    // it adds zero AppKit views during startup / pipeline compilation.
    g_parent_window = window;
}

void calvados_settings_ui_toggle(void) {
    void (^work)(void) = ^{
        @try {
            if (!g_cc) g_cc = [[CalvadosControlCenter alloc] init];
            [g_cc togglePanel];
            fprintf(stderr, "calvados: Control Center %s\n", atomic_load(&g_panel_open) ? "opened" : "closed");
            fflush(stderr);
        } @catch (NSException *ex) {
            fprintf(stderr, "calvados: Control Center toggle exception: %s: %s\n", ex.name.UTF8String, ex.reason.UTF8String);
            fflush(stderr);
        }
    };
    if ([NSThread isMainThread]) work();
    else dispatch_async(dispatch_get_main_queue(), work);
}

void calvados_settings_ui_close(void) {
    void (^work)(void) = ^{
        if (g_cc && atomic_load(&g_panel_open)) [g_cc hidePanel];
    };
    if ([NSThread isMainThread]) work();
    else dispatch_async(dispatch_get_main_queue(), work);
}

int calvados_settings_ui_is_open(void) {
    return atomic_load(&g_panel_open);
}
