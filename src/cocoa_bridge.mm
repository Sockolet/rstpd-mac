#include "cocoa_bridge.h"

#import <Cocoa/Cocoa.h>
#import <objc/runtime.h>

#include "ScintillaView.h"

#include <cmath>
#include <cstdlib>
#include <cstring>

#pragma clang diagnostic ignored "-Wdeprecated-declarations"

static char rstpdWindowStateKey;
static char rstpdWindowDelegateKey;
static char rstpdActionTargetKey;
static char rstpdToolbarDelegateKey;
static char rstpdAlertTargetKey;

static bool g_initialized = false;
static bool g_finishedLaunching = false;
static bool g_testMode = false;
static RstpdVoidFn g_themeCallback = nullptr;
static void *g_themeUserData = nullptr;
static RstpdOpenFilesFn g_openFilesCallback = nullptr;
static void *g_openFilesUserData = nullptr;
static NSMutableArray<NSString *> *g_pendingOpenPaths = nil;
static NSMutableArray<NSNumber *> *g_alertResponses = nil;
static NSTimer *g_tickTimer = nil;
static __weak NSWindow *g_mainWindow = nil;

static bool g_fontResponseSet = false;
static bool g_fontResponseAccepted = false;
static RstpdFontC g_fontResponse;
static bool g_fontOpened = false;
static bool g_fontInitialRecorded = false;
static RstpdFontC g_fontInitial;

static bool g_compareResponseSet = false;
static bool g_compareResponseAccepted = false;
static RstpdCompareOptionsC g_compareResponse;
static bool g_compareOpened = false;
static bool g_compareInitialRecorded = false;
static RstpdCompareOptionsC g_compareInitial;

static NSString *rstpd_string(const char *text) {
    if (text == nullptr) {
        return @"";
    }
    NSString *value = [NSString stringWithUTF8String:text];
    return value ?: @"";
}

static uint32_t rstpd_pack_color(NSColor *color) {
    if (color == nil) {
        return 0;
    }
    NSColor *converted = [color colorUsingColorSpace:[NSColorSpace sRGBColorSpace]];
    if (converted == nil) {
        return 0;
    }
    CGFloat red = 0, green = 0, blue = 0, alpha = 0;
    [converted getRed:&red green:&green blue:&blue alpha:&alpha];
    uint32_t r = (uint32_t)lround(MAX(0.0, MIN(1.0, red)) * 255.0);
    uint32_t g = (uint32_t)lround(MAX(0.0, MIN(1.0, green)) * 255.0);
    uint32_t b = (uint32_t)lround(MAX(0.0, MIN(1.0, blue)) * 255.0);
    return r | (g << 8) | (b << 16);
}

static NSEventModifierFlags rstpd_modifier_flags(uint32_t modifiers) {
    NSEventModifierFlags flags = 0;
    if (modifiers & RSTPD_MOD_SHIFT) flags |= NSEventModifierFlagShift;
    if (modifiers & RSTPD_MOD_CONTROL) flags |= NSEventModifierFlagControl;
    if (modifiers & RSTPD_MOD_OPTION) flags |= NSEventModifierFlagOption;
    if (modifiers & RSTPD_MOD_COMMAND) flags |= NSEventModifierFlagCommand;
    if (modifiers & RSTPD_MOD_FUNCTION) flags |= NSEventModifierFlagFunction;
    return flags;
}

static uint32_t rstpd_portable_modifiers(NSEventModifierFlags flags) {
    uint32_t modifiers = 0;
    if (flags & NSEventModifierFlagShift) modifiers |= RSTPD_MOD_SHIFT;
    if (flags & NSEventModifierFlagControl) modifiers |= RSTPD_MOD_CONTROL;
    if (flags & NSEventModifierFlagOption) modifiers |= RSTPD_MOD_OPTION;
    if (flags & NSEventModifierFlagCommand) modifiers |= RSTPD_MOD_COMMAND;
    if (flags & NSEventModifierFlagFunction) modifiers |= RSTPD_MOD_FUNCTION;
    return modifiers;
}

static bool rstpd_responder_is_text_input(NSWindow *window) {
    NSResponder *responder = window.firstResponder;
    if ([responder isKindOfClass:[NSTextView class]]) {
        return [(NSTextView *)responder isFieldEditor];
    }
    return false;
}

static void rstpd_deliver_open_paths(NSArray<NSString *> *paths) {
    if (paths.count == 0) {
        return;
    }
    if (g_openFilesCallback == nullptr) {
        if (g_pendingOpenPaths == nil) {
            g_pendingOpenPaths = [NSMutableArray array];
        }
        [g_pendingOpenPaths addObjectsFromArray:paths];
        return;
    }
    const char **values = (const char **)calloc(paths.count, sizeof(char *));
    if (values == nullptr) {
        return;
    }
    for (NSUInteger i = 0; i < paths.count; i++) {
        values[i] = paths[i].fileSystemRepresentation;
    }
    g_openFilesCallback(g_openFilesUserData, values, paths.count);
    free((void *)values);
}

@interface RstpdAppDelegate : NSObject <NSApplicationDelegate>
@end

@implementation RstpdAppDelegate
- (void)application:(NSApplication *)sender openURLs:(NSArray<NSURL *> *)urls {
    NSMutableArray<NSString *> *paths = [NSMutableArray array];
    for (NSURL *url in urls) {
        if ([url isFileURL]) {
            [paths addObject:url.path];
        }
    }
    rstpd_deliver_open_paths(paths);
}

- (NSApplicationTerminateReply)applicationShouldTerminate:(NSApplication *)sender {
    NSWindow *window = g_mainWindow;
    if (window != nil) {
        id delegate = window.delegate;
        if ([delegate respondsToSelector:@selector(requestClose)]) {
            [delegate performSelector:@selector(requestClose)];
        }
    }
    return NSTerminateCancel;
}

- (BOOL)applicationShouldHandleReopen:(NSApplication *)sender hasVisibleWindows:(BOOL)flag {
    NSWindow *window = g_mainWindow;
    if (window != nil) {
        [window makeKeyAndOrderFront:nil];
    }
    return YES;
}

- (void)observeValueForKeyPath:(NSString *)keyPath
                      ofObject:(id)object
                        change:(NSDictionary<NSKeyValueChangeKey, id> *)change
                       context:(void *)context {
    if (context == &rstpdWindowStateKey) {
        if (g_themeCallback != nullptr) {
            g_themeCallback(g_themeUserData);
        }
        return;
    }
    [super observeValueForKeyPath:keyPath ofObject:object change:change context:context];
}
@end

static RstpdAppDelegate *g_appDelegate = nil;

@interface RstpdDropState : NSObject
@property(nonatomic, assign) RstpdStrFn callback;
@property(nonatomic, assign) void *userData;
@end

@implementation RstpdDropState
@end

@interface RstpdRootView : NSView
@end

@implementation RstpdRootView
- (BOOL)isFlipped {
    return YES;
}

- (instancetype)initWithFrame:(NSRect)frame {
    self = [super initWithFrame:frame];
    if (self != nil) {
        [self registerForDraggedTypes:@[ NSPasteboardTypeFileURL ]];
    }
    return self;
}

- (NSDragOperation)draggingEntered:(id<NSDraggingInfo>)sender {
    return NSDragOperationCopy;
}

- (BOOL)performDragOperation:(id<NSDraggingInfo>)sender {
    RstpdDropState *state = objc_getAssociatedObject(self.window, &rstpdWindowStateKey);
    if (state == nil || state.callback == nullptr) {
        return NO;
    }
    NSArray<NSURL *> *urls = [sender.draggingPasteboard
        readObjectsForClasses:@[ [NSURL class] ]
                      options:@{ NSPasteboardURLReadingFileURLsOnlyKey : @YES }];
    BOOL accepted = NO;
    for (NSURL *url in urls) {
        if ([url isFileURL]) {
            state.callback(state.userData, url.path.fileSystemRepresentation);
            accepted = YES;
        }
    }
    return accepted;
}
@end

@interface RstpdHostView : NSView
@property(nonatomic, strong) NSArray<NSView *> *hostedViews;
@end

@implementation RstpdHostView
- (BOOL)isFlipped {
    return YES;
}

- (void)layout {
    [super layout];
    NSArray<NSView *> *views = self.hostedViews;
    if (views.count == 0) {
        return;
    }
    CGFloat width = self.bounds.size.width / views.count;
    for (NSUInteger i = 0; i < views.count; i++) {
        views[i].frame = NSMakeRect(i * width, 0, width, self.bounds.size.height);
    }
}
@end

@interface RstpdWindowDelegate : NSObject <NSWindowDelegate>
@property(nonatomic, assign) RstpdVoidFn onClose;
@property(nonatomic, assign) void *userData;
@property(nonatomic, strong) id keyMonitor;
@property(nonatomic, assign) BOOL destroyed;
- (void)requestClose;
@end

@implementation RstpdWindowDelegate
- (BOOL)windowShouldClose:(NSWindow *)sender {
    [self requestClose];
    return NO;
}

- (void)requestClose {
    if (!self.destroyed && self.onClose != nullptr) {
        self.onClose(self.userData);
    }
}

- (void)dealloc {
    if (self.keyMonitor != nil) {
        [NSEvent removeMonitor:self.keyMonitor];
        self.keyMonitor = nil;
    }
}
@end

bool rstpd_app_init(bool headless_test_mode) {
    if (![NSThread isMainThread] && !headless_test_mode) {
        return false;
    }
    g_testMode = headless_test_mode;
    if (g_initialized) {
        return true;
    }
    NSApplication *application = [NSApplication sharedApplication];
    application.activationPolicy = headless_test_mode ? NSApplicationActivationPolicyAccessory
                                                      : NSApplicationActivationPolicyRegular;
    g_appDelegate = [RstpdAppDelegate new];
    application.delegate = g_appDelegate;
    [application addObserver:g_appDelegate
                  forKeyPath:@"effectiveAppearance"
                     options:NSKeyValueObservingOptionNew
                     context:&rstpdWindowStateKey];
    g_alertResponses = [NSMutableArray array];
    if (!g_finishedLaunching) {
        [application finishLaunching];
        g_finishedLaunching = true;
    }
    g_initialized = true;
    return true;
}

bool rstpd_app_is_test_mode(void) {
    return g_testMode;
}

bool rstpd_app_is_initialized(void) {
    return g_initialized;
}

void rstpd_app_set_theme_cb(RstpdVoidFn callback, void *user_data) {
    g_themeCallback = callback;
    g_themeUserData = user_data;
}

void rstpd_app_hide(void) {
    [NSApp hide:nil];
}

void rstpd_app_hide_others(void) {
    [NSApp hideOtherApplications:nil];
}

void rstpd_app_show_all(void) {
    [NSApp unhideAllApplications:nil];
}

void rstpd_app_set_open_files_cb(RstpdOpenFilesFn callback, void *user_data) {
    g_openFilesCallback = callback;
    g_openFilesUserData = user_data;
    if (callback != nullptr && g_pendingOpenPaths.count > 0) {
        NSArray<NSString *> *pending = [g_pendingOpenPaths copy];
        [g_pendingOpenPaths removeAllObjects];
        rstpd_deliver_open_paths(pending);
    }
}

void rstpd_app_run(uint32_t interval_ms, RstpdVoidFn tick, void *user_data) {
    if (!g_initialized) {
        return;
    }
    if (!g_finishedLaunching) {
        [NSApp finishLaunching];
        g_finishedLaunching = true;
    }
    if (tick != nullptr) {
        g_tickTimer = [NSTimer timerWithTimeInterval:(NSTimeInterval)interval_ms / 1000.0
                                             repeats:YES
                                               block:^(NSTimer *timer) {
                                                   tick(user_data);
                                               }];
        [[NSRunLoop mainRunLoop] addTimer:g_tickTimer forMode:NSRunLoopCommonModes];
    }
    [NSApp run];
    if (g_tickTimer != nil) {
        [g_tickTimer invalidate];
        g_tickTimer = nil;
    }
}

void rstpd_app_stop(void) {
    if (g_tickTimer != nil) {
        [g_tickTimer invalidate];
        g_tickTimer = nil;
    }
    [NSApp stop:nil];
    NSEvent *event = [NSEvent otherEventWithType:NSEventTypeApplicationDefined
                                        location:NSZeroPoint
                                   modifierFlags:0
                                       timestamp:0
                                    windowNumber:0
                                         context:nil
                                         subtype:0
                                           data1:0
                                           data2:0];
    [NSApp postEvent:event atStart:YES];
}

void rstpd_app_pump_events(uint32_t max_iterations) {
    if (!g_initialized) {
        return;
    }
    for (uint32_t i = 0; i < max_iterations; i++) {
        NSEvent *event = [NSApp nextEventMatchingMask:NSEventMaskAny
                                            untilDate:[NSDate distantPast]
                                               inMode:NSDefaultRunLoopMode
                                              dequeue:YES];
        if (event == nil) {
            break;
        }
        [NSApp sendEvent:event];
    }
}

bool rstpd_app_is_dark_system_appearance(void) {
    NSAppearance *appearance = NSApp.effectiveAppearance;
    NSAppearanceName name =
        [appearance bestMatchFromAppearancesWithNames:@[ NSAppearanceNameAqua,
                                                         NSAppearanceNameDarkAqua ]];
    return [name isEqualToString:NSAppearanceNameDarkAqua];
}

void rstpd_app_set_main_menu(void *menu_bar) {
    if (menu_bar != nullptr) {
        [NSApp setMainMenu:(__bridge NSMenu *)menu_bar];
    }
}

void *rstpd_window_new(const char *title, int32_t width, int32_t height, int32_t min_width,
                       int32_t min_height, RstpdVoidFn on_close, RstpdKeyFn on_key,
                       void *user_data) {
    if (!g_initialized || (![NSThread isMainThread] && !g_testMode)) {
        return nullptr;
    }
    NSWindow *window = [[NSWindow alloc]
        initWithContentRect:NSMakeRect(0, 0, width, height)
                  styleMask:NSWindowStyleMaskTitled | NSWindowStyleMaskClosable |
                            NSWindowStyleMaskMiniaturizable | NSWindowStyleMaskResizable
                    backing:NSBackingStoreBuffered
                      defer:NO];
    window.title = rstpd_string(title);
    window.minSize = NSMakeSize(min_width, min_height);
    window.releasedWhenClosed = NO;
    window.tabbingMode = NSWindowTabbingModeDisallowed;
    RstpdRootView *root = [[RstpdRootView alloc]
        initWithFrame:NSMakeRect(0, 0, width, height)];
    window.contentView = root;
    RstpdWindowDelegate *delegate = [RstpdWindowDelegate new];
    delegate.onClose = on_close;
    delegate.userData = user_data;
    window.delegate = delegate;
    objc_setAssociatedObject(window, &rstpdWindowDelegateKey, delegate,
                             OBJC_ASSOCIATION_RETAIN_NONATOMIC);
    if (on_key != nullptr) {
        __weak NSWindow *weakWindow = window;
        delegate.keyMonitor = [NSEvent
            addLocalMonitorForEventsMatchingMask:NSEventMaskKeyDown
                                         handler:^NSEvent *(NSEvent *event) {
                                             NSWindow *strongWindow = weakWindow;
                                             if (strongWindow == nil || event.window != strongWindow) {
                                                 return event;
                                             }
                                             bool textInput =
                                                 rstpd_responder_is_text_input(strongWindow);
                                             NSString *characters =
                                                 event.charactersIgnoringModifiers ?: @"";
                                             bool handled = on_key(
                                                 user_data,
                                                 (uint32_t)event.keyCode,
                                                 rstpd_portable_modifiers(event.modifierFlags),
                                                 characters.UTF8String,
                                                 textInput);
                                             return handled ? nil : event;
                                         }];
    }
    [window center];
    g_mainWindow = window;
    return (__bridge_retained void *)window;
}

void rstpd_window_set_title(void *window, const char *title) {
    if (window != nullptr) {
        ((__bridge NSWindow *)window).title = rstpd_string(title);
    }
}

void rstpd_window_show(void *window) {
    if (window != nullptr) {
        [((__bridge NSWindow *)window) makeKeyAndOrderFront:nil];
    }
}

void rstpd_window_present(void *window) {
    if (window != nullptr) {
        NSWindow *value = (__bridge NSWindow *)window;
        [value deminiaturize:nil];
        [NSApp activateIgnoringOtherApps:YES];
        [value makeKeyAndOrderFront:nil];
    }
}

void rstpd_window_hide(void *window) {
    if (window != nullptr) {
        [((__bridge NSWindow *)window) orderOut:nil];
    }
}

void rstpd_window_destroy(void *window) {
    if (window == nullptr) {
        return;
    }
    NSWindow *value = (__bridge NSWindow *)window;
    RstpdWindowDelegate *delegate = objc_getAssociatedObject(value, &rstpdWindowDelegateKey);
    if (delegate != nil) {
        delegate.destroyed = YES;
        delegate.onClose = nullptr;
        delegate.userData = nullptr;
        if (delegate.keyMonitor != nil) {
            [NSEvent removeMonitor:delegate.keyMonitor];
            delegate.keyMonitor = nil;
        }
    }
    value.delegate = nil;
    objc_setAssociatedObject(value, &rstpdWindowDelegateKey, nil, OBJC_ASSOCIATION_RETAIN_NONATOMIC);
    objc_setAssociatedObject(value, &rstpdWindowStateKey, nil, OBJC_ASSOCIATION_RETAIN_NONATOMIC);
    [value orderOut:nil];
    if (g_mainWindow == value) {
        g_mainWindow = nil;
    }
    CFRelease(window);
}

void rstpd_window_set_appearance(void *window, int32_t mode) {
    if (window == nullptr) {
        return;
    }
    NSWindow *value = (__bridge NSWindow *)window;
    switch (mode) {
        case 1:
            value.appearance = [NSAppearance appearanceNamed:NSAppearanceNameAqua];
            break;
        case 2:
            value.appearance = [NSAppearance appearanceNamed:NSAppearanceNameDarkAqua];
            break;
        default:
            value.appearance = nil;
            break;
    }
}

RstpdPaletteC rstpd_window_resolve_palette(void *window, bool dark) {
    RstpdPaletteC palette = {};
    NSWindow *value = window != nullptr ? (__bridge NSWindow *)window : nil;
    NSString *name = dark ? NSAppearanceNameDarkAqua : NSAppearanceNameAqua;
    NSAppearance *appearance = [NSAppearance appearanceNamed:name];
    __block RstpdPaletteC resolved = {};
    [appearance performAsCurrentDrawingAppearance:^{
        resolved.background = rstpd_pack_color(NSColor.textBackgroundColor);
        resolved.panel = rstpd_pack_color(NSColor.windowBackgroundColor);
        resolved.text = rstpd_pack_color(NSColor.textColor);
        resolved.muted = rstpd_pack_color(NSColor.secondaryLabelColor);
        resolved.border = rstpd_pack_color(NSColor.separatorColor);
        resolved.accent = rstpd_pack_color(NSColor.controlAccentColor);
        resolved.selection = rstpd_pack_color(NSColor.selectedTextBackgroundColor);
    }];
    (void)value;
    return resolved;
}

void rstpd_window_register_file_drop(void *window, RstpdStrFn callback, void *user_data) {
    if (window == nullptr) {
        return;
    }
    NSWindow *value = (__bridge NSWindow *)window;
    RstpdDropState *state = [RstpdDropState new];
    state.callback = callback;
    state.userData = user_data;
    objc_setAssociatedObject(value, &rstpdWindowStateKey, state,
                             OBJC_ASSOCIATION_RETAIN_NONATOMIC);
    [value.contentView registerForDraggedTypes:@[ NSPasteboardTypeFileURL ]];
}

void rstpd_window_resize(void *window, int32_t width, int32_t height) {
    if (window != nullptr) {
        [((__bridge NSWindow *)window) setContentSize:NSMakeSize(width, height)];
    }
}

int32_t rstpd_window_width(void *window) {
    return window != nullptr ? (int32_t)((__bridge NSWindow *)window).contentView.bounds.size.width
                             : 0;
}

int32_t rstpd_window_height(void *window) {
    return window != nullptr ? (int32_t)((__bridge NSWindow *)window).contentView.bounds.size.height
                             : 0;
}

int32_t rstpd_window_preferred_height(void *window) {
    return window != nullptr ? (int32_t)((__bridge NSWindow *)window).minSize.height : 0;
}

bool rstpd_window_is_visible(void *window) {
    return window != nullptr && ((__bridge NSWindow *)window).visible;
}

void rstpd_window_set_host_views(void *window, void *const *views, size_t count) {
    if (window == nullptr) {
        return;
    }
    NSWindow *value = (__bridge NSWindow *)window;
    RstpdHostView *host = [[RstpdHostView alloc]
        initWithFrame:value.contentView.bounds];
    NSMutableArray<NSView *> *hosted = [NSMutableArray array];
    for (size_t i = 0; i < count; i++) {
        if (views[i] != nullptr) {
            [hosted addObject:(__bridge NSView *)views[i]];
        }
    }
    host.hostedViews = hosted;
    for (NSView *view in hosted) {
        [host addSubview:view];
    }
    value.contentView = host;
    [host layoutSubtreeIfNeeded];
}

bool rstpd_view_is_first_responder(void *view) {
    if (view == nullptr) {
        return false;
    }
    NSView *value = (__bridge NSView *)view;
    NSResponder *responder = value.window.firstResponder;
    if ([value isKindOfClass:[ScintillaView class]]) {
        ScintillaView *scintilla = (ScintillaView *)value;
        return responder == scintilla || responder == [scintilla content];
    }
    return responder == value;
}

@interface RstpdActionTarget : NSObject
@property(nonatomic, assign) RstpdCmdFn callback;
@property(nonatomic, assign) void *userData;
@property(nonatomic, assign) uint32_t command;
- (void)fire:(id)sender;
@end

@implementation RstpdActionTarget
- (void)fire:(id)sender {
    if (self.callback != nullptr) {
        self.callback(self.userData, self.command);
    }
}
@end

void *rstpd_menubar_new(void) {
    NSMenu *menu = [[NSMenu alloc] initWithTitle:@""];
    menu.autoenablesItems = NO;
    return (__bridge_retained void *)menu;
}

void *rstpd_menu_add_submenu(void *parent_menu, const char *title) {
    if (parent_menu == nullptr) {
        return nullptr;
    }
    NSMenu *parent = (__bridge NSMenu *)parent_menu;
    NSMenuItem *item = [[NSMenuItem alloc] initWithTitle:rstpd_string(title)
                                                 action:nil
                                          keyEquivalent:@""];
    NSMenu *submenu = [[NSMenu alloc] initWithTitle:rstpd_string(title)];
    submenu.autoenablesItems = NO;
    item.submenu = submenu;
    [parent addItem:item];
    return (__bridge_retained void *)submenu;
}

void *rstpd_menu_add_item(void *menu, const char *title, uint32_t command,
                          const char *key_equivalent, uint32_t modifiers, bool checkable,
                          RstpdCmdFn callback, void *user_data) {
    if (menu == nullptr) {
        return nullptr;
    }
    NSMenu *parent = (__bridge NSMenu *)menu;
    NSMenuItem *item = [[NSMenuItem alloc] initWithTitle:rstpd_string(title)
                                                 action:@selector(fire:)
                                          keyEquivalent:rstpd_string(key_equivalent)];
    item.tag = (NSInteger)command;
    item.keyEquivalentModifierMask = rstpd_modifier_flags(modifiers);
    if (checkable) {
        item.state = NSControlStateValueOff;
    }
    RstpdActionTarget *target = [RstpdActionTarget new];
    target.callback = callback;
    target.userData = user_data;
    target.command = command;
    item.target = target;
    objc_setAssociatedObject(item, &rstpdActionTargetKey, target,
                             OBJC_ASSOCIATION_RETAIN_NONATOMIC);
    [parent addItem:item];
    return (__bridge_retained void *)item;
}

void rstpd_menu_add_separator(void *menu) {
    if (menu != nullptr) {
        [(__bridge NSMenu *)menu addItem:[NSMenuItem separatorItem]];
    }
}

void rstpd_menu_item_set_checked(void *item, bool checked) {
    if (item != nullptr) {
        ((__bridge NSMenuItem *)item).state =
            checked ? NSControlStateValueOn : NSControlStateValueOff;
    }
}

bool rstpd_menu_item_is_checked(void *item) {
    return item != nullptr && ((__bridge NSMenuItem *)item).state == NSControlStateValueOn;
}

void rstpd_menu_item_activate(void *item) {
    if (item == nullptr) {
        return;
    }
    NSMenuItem *value = (__bridge NSMenuItem *)item;
    RstpdActionTarget *target = objc_getAssociatedObject(value, &rstpdActionTargetKey);
    if (target != nil) {
        [target fire:value];
    } else if (value.target != nil && value.action != nil) {
        [NSApp sendAction:value.action to:value.target from:value];
    }
}

void rstpd_menu_item_release(void *item) {
    if (item == nullptr) {
        return;
    }
    NSMenuItem *value = (__bridge NSMenuItem *)item;
    RstpdActionTarget *target = objc_getAssociatedObject(value, &rstpdActionTargetKey);
    if (target != nil) {
        target.callback = nullptr;
        target.userData = nullptr;
    }
    CFRelease(item);
}

void rstpd_menu_release(void *menu) {
    if (menu != nullptr) {
        CFRelease(menu);
    }
}

void rstpd_menubar_release(void *menu_bar) {
    if (menu_bar != nullptr) {
        CFRelease(menu_bar);
    }
}

static bool rstpd_activate_menu_command(NSMenu *menu, uint32_t command) {
    for (NSMenuItem *item in menu.itemArray) {
        if (item.submenu != nil && rstpd_activate_menu_command(item.submenu, command)) {
            return true;
        }
        if ((uint32_t)item.tag == command && item.target != nil && item.action != nil) {
            RstpdActionTarget *target = objc_getAssociatedObject(item, &rstpdActionTargetKey);
            if (target != nil) {
                [target fire:item];
            } else {
                [NSApp sendAction:item.action to:item.target from:item];
            }
            return true;
        }
    }
    return false;
}

bool rstpd_menu_activate_command(uint32_t command) {
    NSMenu *menu = NSApp.mainMenu;
    return menu != nil && rstpd_activate_menu_command(menu, command);
}

@interface RstpdToolbarDelegate : NSObject <NSToolbarDelegate>
@property(nonatomic, strong) NSArray<NSDictionary<NSString *, id> *> *entries;
@property(nonatomic, assign) RstpdCmdFn callback;
@property(nonatomic, assign) void *userData;
- (void)fire:(NSToolbarItem *)item;
@end

@implementation RstpdToolbarDelegate
// Consecutive entries with the same group become one NSToolbarItemGroup, so they share a
// single capsule. A flexible space after the first group keeps it beside the title and
// pushes the remaining groups to the trailing edge, as standard Mac toolbars do.
- (NSArray<NSArray<NSNumber *> *> *)groups {
    NSMutableArray<NSArray<NSNumber *> *> *groups = [NSMutableArray array];
    NSMutableArray<NSNumber *> *current = nil;
    NSNumber *currentGroup = nil;
    for (NSUInteger i = 0; i < self.entries.count; i++) {
        NSNumber *group = self.entries[i][@"group"];
        if (current == nil || ![group isEqualToNumber:currentGroup]) {
            current = [NSMutableArray array];
            currentGroup = group;
            [groups addObject:current];
        }
        [current addObject:@(i)];
    }
    return groups;
}

- (NSArray<NSToolbarItemIdentifier> *)toolbarAllowedItemIdentifiers:(NSToolbar *)toolbar {
    NSMutableArray<NSToolbarItemIdentifier> *identifiers = [NSMutableArray array];
    NSArray<NSArray<NSNumber *> *> *groups = [self groups];
    for (NSUInteger g = 0; g < groups.count; g++) {
        [identifiers addObject:[NSString stringWithFormat:@"rstpd.group.%lu", (unsigned long)g]];
        if (g == 0 && groups.count > 1) {
            [identifiers addObject:NSToolbarFlexibleSpaceItemIdentifier];
        }
    }
    return identifiers;
}

- (NSArray<NSToolbarItemIdentifier> *)toolbarDefaultItemIdentifiers:(NSToolbar *)toolbar {
    return [self toolbarAllowedItemIdentifiers:toolbar];
}

- (NSToolbarItem *)buttonItemAt:(NSUInteger)index {
    NSDictionary<NSString *, id> *entry = self.entries[index];
    NSString *name = entry[@"name"];
    NSToolbarItem *item = [[NSToolbarItem alloc]
        initWithItemIdentifier:[NSString stringWithFormat:@"rstpd.tool.%lu", (unsigned long)index]];
    item.label = name;
    item.paletteLabel = name;
    item.toolTip = entry[@"tooltip"];
    NSImage *image = [NSImage imageWithSystemSymbolName:entry[@"symbol"]
                              accessibilityDescription:name];
    if (image == nil) {
        image = [NSImage imageNamed:NSImageNameActionTemplate];
    }
    item.image = image;
    item.bordered = YES;
    item.autovalidates = NO;
    item.target = self;
    item.action = @selector(fire:);
    item.tag = [entry[@"command"] integerValue];
    return item;
}

- (NSToolbarItem *)toolbar:(NSToolbar *)toolbar
        itemForItemIdentifier:(NSToolbarItemIdentifier)itemIdentifier
    willBeInsertedIntoToolbar:(BOOL)flag {
    NSArray<NSArray<NSNumber *> *> *groups = [self groups];
    for (NSUInteger g = 0; g < groups.count; g++) {
        if (![[NSString stringWithFormat:@"rstpd.group.%lu", (unsigned long)g]
                isEqualToString:itemIdentifier]) {
            continue;
        }
        NSMutableArray<NSToolbarItem *> *subitems = [NSMutableArray array];
        NSMutableArray<NSString *> *labels = [NSMutableArray array];
        for (NSNumber *index in groups[g]) {
            NSToolbarItem *item = [self buttonItemAt:index.unsignedIntegerValue];
            [subitems addObject:item];
            [labels addObject:item.label];
        }
        NSToolbarItemGroup *group = [[NSToolbarItemGroup alloc] initWithItemIdentifier:itemIdentifier];
        group.subitems = subitems;
        group.label = [labels componentsJoinedByString:@", "];
        group.paletteLabel = group.label;
        return group;
    }
    return nil;
}

- (void)fire:(NSToolbarItem *)item {
    if (self.callback != nullptr) {
        self.callback(self.userData, (uint32_t)item.tag);
    }
}
@end

// The buttons in entry order, without spaces and with groups flattened, so that index-based
// queries address the same buttons that rstpd_toolbar_attach was given.
static NSArray<NSToolbarItem *> *rstpd_toolbar_buttons(NSToolbar *toolbar) {
    NSMutableArray<NSToolbarItem *> *buttons = [NSMutableArray array];
    for (NSToolbarItem *item in toolbar.items) {
        if ([item isKindOfClass:[NSToolbarItemGroup class]]) {
            [buttons addObjectsFromArray:((NSToolbarItemGroup *)item).subitems];
        } else if ([item.itemIdentifier hasPrefix:@"rstpd.tool."]) {
            [buttons addObject:item];
        }
    }
    return buttons;
}

void *rstpd_toolbar_attach(void *window, const RstpdToolbarButtonC *buttons, size_t count,
                           RstpdCmdFn callback, void *user_data) {
    if (window == nullptr) {
        return nullptr;
    }
    NSWindow *value = (__bridge NSWindow *)window;
    RstpdToolbarDelegate *delegate = [RstpdToolbarDelegate new];
    delegate.callback = callback;
    delegate.userData = user_data;
    NSMutableArray<NSDictionary<NSString *, id> *> *entries = [NSMutableArray array];
    for (size_t i = 0; i < count; i++) {
        [entries addObject:@{
            @"command" : @(buttons[i].command),
            @"name" : rstpd_string(buttons[i].name),
            @"tooltip" : rstpd_string(buttons[i].tooltip),
            @"symbol" : rstpd_string(buttons[i].sf_symbol),
            @"group" : @(buttons[i].group),
        }];
    }
    delegate.entries = entries;
    NSToolbar *toolbar = [[NSToolbar alloc]
        initWithIdentifier:[NSString stringWithFormat:@"rstpd.toolbar.%p", window]];
    toolbar.delegate = delegate;
    toolbar.displayMode = NSToolbarDisplayModeIconOnly;
    toolbar.allowsUserCustomization = NO;
    objc_setAssociatedObject(toolbar, &rstpdToolbarDelegateKey, delegate,
                             OBJC_ASSOCIATION_RETAIN_NONATOMIC);
    value.toolbarStyle = NSWindowToolbarStyleUnified;
    value.toolbar = toolbar;
    return (__bridge_retained void *)toolbar;
}

size_t rstpd_toolbar_item_count(void *toolbar) {
    return toolbar != nullptr ? rstpd_toolbar_buttons((__bridge NSToolbar *)toolbar).count : 0;
}

bool rstpd_toolbar_item_info(void *toolbar, size_t index, const char **name,
                             const char **tooltip, const char **sf_symbol, uint32_t *command) {
    if (toolbar == nullptr) {
        return false;
    }
    NSToolbar *value = (__bridge NSToolbar *)toolbar;
    NSArray<NSToolbarItem *> *buttons = rstpd_toolbar_buttons(value);
    if (index >= buttons.count) {
        return false;
    }
    NSToolbarItem *item = buttons[index];
    if (name != nullptr) *name = item.label.UTF8String;
    if (tooltip != nullptr) *tooltip = item.toolTip.UTF8String;
    RstpdToolbarDelegate *delegate =
        objc_getAssociatedObject(value, &rstpdToolbarDelegateKey);
    if (sf_symbol != nullptr) {
        *sf_symbol = "";
        if (delegate != nil && index < delegate.entries.count) {
            *sf_symbol = ((NSString *)delegate.entries[index][@"symbol"]).UTF8String;
        }
    }
    if (command != nullptr) *command = (uint32_t)item.tag;
    return true;
}

void rstpd_toolbar_trigger_item(void *toolbar, size_t index) {
    if (toolbar == nullptr) {
        return;
    }
    NSToolbar *value = (__bridge NSToolbar *)toolbar;
    NSArray<NSToolbarItem *> *buttons = rstpd_toolbar_buttons(value);
    if (index >= buttons.count) {
        return;
    }
    NSToolbarItem *item = buttons[index];
    RstpdToolbarDelegate *delegate = (RstpdToolbarDelegate *)value.delegate;
    if (delegate != nil) {
        [delegate fire:item];
    }
}

bool rstpd_toolbar_item_has_image(void *toolbar, size_t index) {
    if (toolbar == nullptr) {
        return false;
    }
    NSToolbar *value = (__bridge NSToolbar *)toolbar;
    NSArray<NSToolbarItem *> *buttons = rstpd_toolbar_buttons(value);
    return index < buttons.count && buttons[index].image != nil;
}

void rstpd_toolbar_destroy(void *toolbar) {
    if (toolbar == nullptr) {
        return;
    }
    NSToolbar *value = (__bridge NSToolbar *)toolbar;
    RstpdToolbarDelegate *delegate = objc_getAssociatedObject(value, &rstpdToolbarDelegateKey);
    if (delegate != nil) {
        delegate.callback = nullptr;
        delegate.userData = nullptr;
    }
    for (NSWindow *window in NSApp.windows) {
        if (window.toolbar == value) {
            window.toolbar = nil;
        }
    }
    objc_setAssociatedObject(value, &rstpdToolbarDelegateKey, nil,
                             OBJC_ASSOCIATION_RETAIN_NONATOMIC);
    CFRelease(toolbar);
}

@class RstpdTabBarView;

@interface RstpdTabItemView : NSView
@property(nonatomic, weak) RstpdTabBarView *bar;
@property(nonatomic, assign) uint64_t documentID;
@property(nonatomic, assign) BOOL pinned;
@property(nonatomic, assign) BOOL selected;
@property(nonatomic, strong) NSTextField *titleField;
@property(nonatomic, strong) NSButton *closeButton;
@property(nonatomic, assign) CGFloat dragStartX;
@property(nonatomic, assign) BOOL dragging;
- (instancetype)initWithBar:(RstpdTabBarView *)bar documentID:(uint64_t)documentID;
- (void)updateTitle:(NSString *)title pinned:(BOOL)pinned selected:(BOOL)selected;
- (CGFloat)preferredWidth;
@end

@interface RstpdTabBarView : NSView
@property(nonatomic, assign) uint32_t pane;
@property(nonatomic, assign) uint64_t currentID;
@property(nonatomic, assign) CGFloat scrollOffset;
@property(nonatomic, strong) NSMutableArray<RstpdTabItemView *> *items;
@property(nonatomic, strong) NSButton *leftOverflow;
@property(nonatomic, strong) NSButton *rightOverflow;
@property(nonatomic, assign) RstpdTabSelectFn onSelect;
@property(nonatomic, assign) RstpdTabCloseFn onClose;
@property(nonatomic, assign) RstpdTabMoveFn onMove;
@property(nonatomic, assign) RstpdTabNewFn onNew;
@property(nonatomic, assign) RstpdTabActionFn onAction;
@property(nonatomic, assign) void *userData;
@property(nonatomic, assign) uint64_t contextDocumentID;
- (void)setTabsFromSpecs:(const RstpdTabSpec *)tabs count:(size_t)count;
- (void)selectID:(uint64_t)documentID;
- (void)dragItem:(RstpdTabItemView *)item toX:(CGFloat)windowX;
- (void)finishDrag:(RstpdTabItemView *)item;
- (NSMenu *)contextMenuFor:(uint64_t)documentID;
- (void)ensureSelectedVisible;
@end

@implementation RstpdTabItemView
- (instancetype)initWithBar:(RstpdTabBarView *)bar documentID:(uint64_t)documentID {
    self = [super initWithFrame:NSZeroRect];
    if (self != nil) {
        _bar = bar;
        _documentID = documentID;
        _titleField = [NSTextField labelWithString:@""];
        _titleField.font = [NSFont systemFontOfSize:11];
        _titleField.lineBreakMode = NSLineBreakByTruncatingTail;
        _titleField.textColor = NSColor.labelColor;
        _titleField.autoresizingMask = NSViewWidthSizable;
        [self addSubview:_titleField];
        _closeButton = [NSButton buttonWithImage:[NSImage imageWithSystemSymbolName:@"xmark"
                                                             accessibilityDescription:@"Close tab"]
                                          target:self
                                          action:@selector(closeSelf:)];
        _closeButton.bordered = NO;
        _closeButton.imageScaling = NSImageScaleProportionallyDown;
        _closeButton.toolTip = @"Close tab";
        _closeButton.accessibilityLabel = @"Close tab";
        [self addSubview:_closeButton];
    }
    return self;
}

- (BOOL)isFlipped {
    return YES;
}

- (BOOL)acceptsFirstResponder {
    return NO;
}

- (void)updateTitle:(NSString *)title pinned:(BOOL)pinned selected:(BOOL)selected {
    self.pinned = pinned;
    self.selected = selected;
    self.titleField.stringValue = title;
    self.titleField.textColor = selected ? NSColor.labelColor : NSColor.secondaryLabelColor;
    [self setNeedsDisplay:YES];
    [self setNeedsLayout:YES];
    [self.bar setNeedsLayout:YES];
}

- (CGFloat)preferredWidth {
    // Fixed tab widths keep the native viewport stable while dirty markers,
    // pin prefixes and truncated titles change.
    return 150.0;
}

- (void)layout {
    [super layout];
    CGFloat closeWidth = 18;
    self.closeButton.frame = NSMakeRect(MAX(0, self.bounds.size.width - closeWidth - 4), 5,
                                        closeWidth, 18);
    self.titleField.frame = NSMakeRect(8, 4, MAX(1, self.bounds.size.width - closeWidth - 16),
                                       18);
}

- (void)drawRect:(NSRect)dirtyRect {
    NSColor *background = self.selected ? NSColor.controlBackgroundColor
                                        : NSColor.windowBackgroundColor;
    [background setFill];
    NSBezierPath *path = [NSBezierPath bezierPathWithRoundedRect:NSInsetRect(self.bounds, 1, 2)
                                                         xRadius:4
                                                         yRadius:4];
    [path fill];
    if (self.selected) {
        [NSColor.controlAccentColor setFill];
        NSRectFill(NSMakeRect(4, self.bounds.size.height - 2, self.bounds.size.width - 8, 2));
    }
}

- (void)closeSelf:(id)sender {
    if (self.bar != nil && self.bar.onClose != nullptr) {
        self.bar.onClose(self.bar.userData, self.bar.pane, self.documentID);
    }
}

- (void)mouseDown:(NSEvent *)event {
    if (event.buttonNumber != 0) {
        [super mouseDown:event];
        return;
    }
    self.dragStartX = [event locationInWindow].x;
    self.dragging = NO;
    [self.bar selectID:self.documentID];
}

- (void)mouseDragged:(NSEvent *)event {
    CGFloat x = [event locationInWindow].x;
    if (!self.dragging && fabs(x - self.dragStartX) > 6.0) {
        self.dragging = YES;
    }
    if (self.dragging) {
        [self.bar dragItem:self toX:x];
    }
}

- (void)mouseUp:(NSEvent *)event {
    if (self.dragging) {
        self.dragging = NO;
        [self.bar finishDrag:self];
    }
}

- (NSMenu *)menuForEvent:(NSEvent *)event {
    return [self.bar contextMenuFor:self.documentID];
}
@end

@implementation RstpdTabBarView

- (BOOL)isFlipped {
    return YES;
}

- (instancetype)initWithFrame:(NSRect)frame {
    self = [super initWithFrame:frame];
    if (self != nil) {
        _items = [NSMutableArray array];
        _leftOverflow = [NSButton buttonWithImage:[NSImage imageWithSystemSymbolName:@"chevron.left"
                                                            accessibilityDescription:@"Scroll tabs left"]
                                           target:self
                                           action:@selector(scrollLeft:)];
        _leftOverflow.bordered = NO;
        _leftOverflow.hidden = YES;
        _rightOverflow = [NSButton buttonWithImage:[NSImage imageWithSystemSymbolName:@"chevron.right"
                                                             accessibilityDescription:@"Scroll tabs right"]
                                            target:self
                                            action:@selector(scrollRight:)];
        _rightOverflow.bordered = NO;
        _rightOverflow.hidden = YES;
        [self addSubview:_leftOverflow];
        [self addSubview:_rightOverflow];
    }
    return self;
}

- (void)drawRect:(NSRect)dirtyRect {
    [NSColor.windowBackgroundColor setFill];
    NSRectFill(self.bounds);
    [NSColor.separatorColor setFill];
    NSRectFill(NSMakeRect(0, self.bounds.size.height - 1, self.bounds.size.width, 1));
}

- (void)setTabsFromSpecs:(const RstpdTabSpec *)tabs count:(size_t)count {
    NSMutableDictionary<NSNumber *, RstpdTabItemView *> *existing = [NSMutableDictionary dictionary];
    for (RstpdTabItemView *item in self.items) {
        existing[@(item.documentID)] = item;
    }
    NSMutableArray<RstpdTabItemView *> *ordered = [NSMutableArray array];
    uint64_t selected = 0;
    for (size_t i = 0; i < count; i++) {
        uint64_t identifier = tabs[i].id;
        RstpdTabItemView *item = existing[@(identifier)];
        if (item == nil) {
            item = [[RstpdTabItemView alloc] initWithBar:self documentID:identifier];
            [self addSubview:item];
        }
        [existing removeObjectForKey:@(identifier)];
        [item updateTitle:rstpd_string(tabs[i].title)
                   pinned:tabs[i].pinned
                 selected:tabs[i].selected];
        [ordered addObject:item];
        if (tabs[i].selected) {
            selected = identifier;
        }
    }
    for (RstpdTabItemView *stale in existing.allValues) {
        [stale removeFromSuperview];
    }
    self.items = ordered;
    if (selected != 0) {
        self.currentID = selected;
    }
    [self setNeedsLayout:YES];
    [self layoutSubtreeIfNeeded];
    [self ensureSelectedVisible];
}

- (void)selectID:(uint64_t)documentID {
    if (self.currentID == documentID) {
        return;
    }
    self.currentID = documentID;
    for (RstpdTabItemView *item in self.items) {
        item.selected = item.documentID == documentID;
        [item updateTitle:item.titleField.stringValue pinned:item.pinned selected:item.selected];
    }
    [self ensureSelectedVisible];
    if (self.onSelect != nullptr) {
        self.onSelect(self.userData, self.pane, documentID);
    }
}

- (CGFloat)availableWidth {
    return MAX(1.0, self.bounds.size.width - 48.0);
}

- (CGFloat)totalWidth {
    CGFloat width = 0;
    for (RstpdTabItemView *item in self.items) {
        width += [item preferredWidth] + 2;
    }
    return width;
}

- (void)layout {
    [super layout];
    CGFloat height = self.bounds.size.height;
    CGFloat available = [self availableWidth];
    CGFloat total = [self totalWidth];
    BOOL overflow = total > available;
    CGFloat maxOffset = MAX(0, total - available);
    self.scrollOffset = MAX(0, MIN(self.scrollOffset, maxOffset));
    CGFloat x = -self.scrollOffset;
    for (RstpdTabItemView *item in self.items) {
        CGFloat width = [item preferredWidth];
        item.frame = NSMakeRect(x, 1, width, MAX(1, height - 2));
        x += width + 2;
    }
    self.leftOverflow.hidden = !overflow;
    self.rightOverflow.hidden = !overflow;
    self.leftOverflow.frame = NSMakeRect(0, 0, 16, height);
    self.rightOverflow.frame = NSMakeRect(MAX(0, self.bounds.size.width - 16), 0, 16, height);
    self.leftOverflow.alphaValue = self.scrollOffset > 0 ? 1.0 : 0.35;
    self.rightOverflow.alphaValue = self.scrollOffset < maxOffset ? 1.0 : 0.35;
}

- (void)resizeSubviewsWithOldSize:(NSSize)oldSize {
    [super resizeSubviewsWithOldSize:oldSize];
    [self layout];
    [self ensureSelectedVisible];
}

- (void)setFrameSize:(NSSize)newSize {
    [super setFrameSize:newSize];
    [self layout];
    [self ensureSelectedVisible];
}

- (void)ensureSelectedVisible {
    if (self.items.count == 0) {
        self.scrollOffset = 0;
        [self setNeedsLayout:YES];
        return;
    }
    CGFloat available = [self availableWidth];
    CGFloat right = 0;
    CGFloat left = 0;
    for (RstpdTabItemView *item in self.items) {
        CGFloat width = [item preferredWidth] + 2;
        if (item.documentID == self.currentID) {
            left = right;
            right += width;
            break;
        }
        right += width;
    }
    if (right > available) {
        self.scrollOffset = right - available;
    } else if (left < self.scrollOffset) {
        self.scrollOffset = MAX(0, left);
    }
    [self setNeedsLayout:YES];
    [self layoutSubtreeIfNeeded];
}

- (void)scrollLeft:(id)sender {
    self.scrollOffset = MAX(0, self.scrollOffset - 120);
    [self setNeedsLayout:YES];
}

- (void)scrollRight:(id)sender {
    CGFloat maxOffset = MAX(0, [self totalWidth] - [self availableWidth]);
    self.scrollOffset = MIN(maxOffset, self.scrollOffset + 120);
    [self setNeedsLayout:YES];
}

- (void)dragItem:(RstpdTabItemView *)item toX:(CGFloat)windowX {
    NSPoint local = [self convertPoint:NSMakePoint(windowX, 0) fromView:nil];
    CGFloat target = local.x + self.scrollOffset;
    NSUInteger destination = 0;
    CGFloat cursor = 0;
    for (RstpdTabItemView *candidate in self.items) {
        CGFloat width = [candidate preferredWidth] + 2;
        if (target < cursor + width / 2) {
            break;
        }
        cursor += width;
        destination++;
    }
    NSUInteger current = [self.items indexOfObject:item];
    if (current == NSNotFound || destination == current) {
        return;
    }
    [self.items removeObjectAtIndex:current];
    if (destination > self.items.count) {
        destination = self.items.count;
    }
    [self.items insertObject:item atIndex:destination];
    [self setNeedsLayout:YES];
    [self layoutSubtreeIfNeeded];
}

- (void)finishDrag:(RstpdTabItemView *)item {
    NSUInteger position = [self.items indexOfObject:item];
    if (position != NSNotFound && self.onMove != nullptr) {
        self.onMove(self.userData, self.pane, item.documentID, (uint32_t)position);
    }
}

- (NSMenu *)contextMenuFor:(uint64_t)documentID {
    self.contextDocumentID = documentID;
    BOOL pinned = NO;
    for (RstpdTabItemView *item in self.items) {
        if (item.documentID == documentID) {
            pinned = item.pinned;
            break;
        }
    }
    NSMenu *menu = [[NSMenu alloc] initWithTitle:@""];
    menu.autoenablesItems = NO;
    NSArray<NSString *> *titles = @[
        pinned ? @"Unpin tab" : @"Pin tab", @"Move tab left", @"Move tab right",
        @"Open in split view", @"Compare with current view", @"Clone to other pane"
    ];
    for (NSUInteger i = 0; i < titles.count; i++) {
        NSMenuItem *item = [[NSMenuItem alloc] initWithTitle:titles[i]
                                                     action:@selector(menuAction:)
                                              keyEquivalent:@""];
        item.tag = (NSInteger)i;
        item.target = self;
        if (i == RSTPD_TAB_COMPARE) {
            item.enabled = self.currentID != documentID;
        }
        [menu addItem:item];
    }
    return menu;
}

- (void)menuAction:(NSMenuItem *)sender {
    if (self.onAction != nullptr) {
        self.onAction(self.userData, self.pane, self.contextDocumentID,
                      (uint32_t)sender.tag);
    }
}

- (void)mouseDown:(NSEvent *)event {
    if (event.clickCount == 2) {
        NSPoint point = [self convertPoint:event.locationInWindow fromView:nil];
        CGFloat end = 0;
        for (RstpdTabItemView *item in self.items) {
            end = MAX(end, NSMaxX(item.frame));
        }
        if (point.x >= end && self.onNew != nullptr) {
            self.onNew(self.userData, self.pane);
            return;
        }
    }
    [super mouseDown:event];
}

@end

static RstpdTabBarView *rstpd_tab_bar(void *bar) {
    return bar != nullptr ? (__bridge RstpdTabBarView *)bar : nil;
}

void *rstpd_tab_bar_new(uint32_t pane, RstpdTabSelectFn on_select, RstpdTabCloseFn on_close,
                        RstpdTabMoveFn on_move, RstpdTabNewFn on_new,
                        RstpdTabActionFn on_action, void *user_data) {
    RstpdTabBarView *bar = [[RstpdTabBarView alloc] initWithFrame:NSMakeRect(0, 0, 100, 28)];
    bar.pane = pane;
    bar.onSelect = on_select;
    bar.onClose = on_close;
    bar.onMove = on_move;
    bar.onNew = on_new;
    bar.onAction = on_action;
    bar.userData = user_data;
    return (__bridge_retained void *)bar;
}

void rstpd_tab_bar_set_tabs(void *bar, const RstpdTabSpec *tabs, size_t count) {
    RstpdTabBarView *value = rstpd_tab_bar(bar);
    if (value != nil) {
        [value setTabsFromSpecs:tabs count:count];
    }
}

void rstpd_tab_bar_set_current(void *bar, uint64_t current) {
    RstpdTabBarView *value = rstpd_tab_bar(bar);
    if (value != nil) {
        value.currentID = current;
    }
}

void rstpd_tab_bar_set_visible(void *bar, bool visible) {
    RstpdTabBarView *value = rstpd_tab_bar(bar);
    if (value != nil) {
        value.hidden = !visible;
    }
}

bool rstpd_tab_bar_is_visible(void *bar) {
    RstpdTabBarView *value = rstpd_tab_bar(bar);
    return value != nil && !value.hidden && value.window != nil;
}

int32_t rstpd_tab_bar_height(void *bar) {
    RstpdTabBarView *value = rstpd_tab_bar(bar);
    return value != nil ? (int32_t)value.bounds.size.height : 0;
}

size_t rstpd_tab_bar_visible_bounds(void *bar, RstpdTabBounds *out, size_t max) {
    RstpdTabBarView *value = rstpd_tab_bar(bar);
    if (value == nil || out == nullptr) {
        return 0;
    }
    size_t count = 0;
    for (RstpdTabItemView *item in value.items) {
        if (count >= max) {
            break;
        }
        CGRect frame = item.frame;
        if (frame.origin.x >= 0 && CGRectGetMaxX(frame) <= value.bounds.size.width &&
            frame.size.width > 0) {
            out[count].id = item.documentID;
            out[count].left = (int32_t)frame.origin.x;
            out[count].right = (int32_t)CGRectGetMaxX(frame);
            count++;
        }
    }
    return count;
}

void rstpd_tab_bar_simulate_double_click_empty(void *bar) {
    RstpdTabBarView *value = rstpd_tab_bar(bar);
    if (value != nil && value.onNew != nullptr) {
        value.onNew(value.userData, value.pane);
    }
}

void rstpd_tab_bar_select_index(void *bar, size_t index) {
    RstpdTabBarView *value = rstpd_tab_bar(bar);
    if (value != nil && index < value.items.count) {
        [value selectID:value.items[index].documentID];
    }
}

size_t rstpd_tab_bar_context_menu_items(void *bar, uint64_t id, uint32_t *actions,
                                        bool *enabled, size_t max) {
    RstpdTabBarView *value = rstpd_tab_bar(bar);
    if (value == nil) {
        return 0;
    }
    BOOL compare = value.currentID != id;
    size_t count = 0;
    for (uint32_t action = 0; action < 6 && count < max; action++) {
        if (actions != nullptr) {
            actions[count] = action;
        }
        if (enabled != nullptr) {
            enabled[count] = action != RSTPD_TAB_COMPARE || compare;
        }
        count++;
    }
    return count;
}

void rstpd_tab_bar_invoke_context_action(void *bar, uint64_t id, uint32_t action) {
    RstpdTabBarView *value = rstpd_tab_bar(bar);
    if (value != nil && value.onAction != nullptr) {
        value.onAction(value.userData, value.pane, id, action);
    }
}

void rstpd_tab_bar_destroy(void *bar) {
    RstpdTabBarView *value = rstpd_tab_bar(bar);
    if (value == nil) {
        return;
    }
    value.onSelect = nullptr;
    value.onClose = nullptr;
    value.onMove = nullptr;
    value.onNew = nullptr;
    value.onAction = nullptr;
    value.userData = nullptr;
    [value removeFromSuperview];
    CFRelease(bar);
}

/* Command IDs shared with src/ui.rs. */
enum {
    RSTPD_CMD_FIND_NEXT = 1041,
    RSTPD_CMD_FIND_PREVIOUS = 1042,
    RSTPD_CMD_REPLACE = 1043,
    RSTPD_CMD_REPLACE_ALL = 1044,
    RSTPD_CMD_SEARCH_CLOSE = 1160,
    RSTPD_CMD_FIND_ALL_CURRENT = 1170,
    RSTPD_CMD_FIND_ALL_OPEN = 1171,
    RSTPD_CMD_FIND_FILES_RUN = 1180,
    RSTPD_CMD_FIND_FOLDER = 1181,
};

@interface RstpdLengthFormatter : NSFormatter
@property(nonatomic, assign) NSUInteger maximum;
@end

@implementation RstpdLengthFormatter
- (NSString *)stringForObjectValue:(id)object {
    return [object isKindOfClass:[NSString class]] ? object : @"";
}

- (BOOL)getObjectValue:(id *)object
             forString:(NSString *)string
      errorDescription:(NSString **)error {
    if (object != nullptr) {
        *object = string;
    }
    return YES;
}

- (BOOL)isPartialStringValid:(NSString **)partialStringPtr
       proposedSelectedRange:(NSRangePointer)proposedSelRangePtr
              originalString:(NSString *)origString
       originalSelectedRange:(NSRange)origSelRange
            errorDescription:(NSString **)error {
    return (*partialStringPtr).length <= self.maximum;
}
@end

@interface RstpdSearchBarView : NSView <NSTextFieldDelegate>
@property(nonatomic, assign) RstpdCmdFn callback;
@property(nonatomic, assign) void *userData;
@property(nonatomic, assign) uint32_t enterFind;
@property(nonatomic, assign) uint32_t enterReplace;
@property(nonatomic, strong) NSTextField *query;
@property(nonatomic, strong) NSTextField *replace;
@property(nonatomic, strong) NSPopUpButton *mode;
@property(nonatomic, strong) NSButton *caseButton;
@property(nonatomic, strong) NSButton *wordButton;
@property(nonatomic, strong) NSTextField *directory;
@property(nonatomic, strong) NSTextField *filters;
@property(nonatomic, strong) NSButton *recursive;
@property(nonatomic, strong) NSButton *hiddenFiles;
@property(nonatomic, strong) NSMutableDictionary<NSNumber *, NSButton *> *buttons;
@property(nonatomic, strong) NSMutableArray<NSView *> *folderViews;
@property(nonatomic, assign) BOOL folderVisible;
- (void)emit:(uint32_t)command;
- (void)buttonClicked:(NSButton *)sender;
- (void)queryEntered:(id)sender;
- (void)replaceEntered:(id)sender;
- (int32_t)preferredHeight;
- (BOOL)controlsDoNotOverlap;
@end

@implementation RstpdSearchBarView

- (BOOL)isFlipped {
    return YES;
}

- (instancetype)initWithFrame:(NSRect)frame {
    self = [super initWithFrame:frame];
    if (self == nil) {
        return nil;
    }
    _buttons = [NSMutableDictionary dictionary];
    _folderViews = [NSMutableArray array];
    RstpdLengthFormatter *formatter = [RstpdLengthFormatter new];
    formatter.maximum = 32768;

    NSTextField *findLabel = [NSTextField labelWithString:@"Find:"];
    findLabel.font = [NSFont systemFontOfSize:11];
    [self addSubview:findLabel];
    _query = [[NSTextField alloc] initWithFrame:NSZeroRect];
    _query.placeholderString = @"Find text or expression";
    _query.toolTip = @"Find text or expression";
    _query.formatter = formatter;
    _query.target = self;
    _query.action = @selector(queryEntered:);
    _query.font = [NSFont systemFontOfSize:12];
    [self addSubview:_query];

    NSTextField *replaceLabel = [NSTextField labelWithString:@"Replace:"];
    replaceLabel.font = [NSFont systemFontOfSize:11];
    [self addSubview:replaceLabel];
    _replace = [[NSTextField alloc] initWithFrame:NSZeroRect];
    _replace.placeholderString = @"Replace with";
    _replace.toolTip = @"Replacement text; regex captures use $1 or ${name}";
    _replace.formatter = formatter;
    _replace.target = self;
    _replace.action = @selector(replaceEntered:);
    _replace.font = [NSFont systemFontOfSize:12];
    [self addSubview:_replace];

    _mode = [[NSPopUpButton alloc] initWithFrame:NSZeroRect pullsDown:NO];
    [_mode addItemsWithTitles:@[ @"Normal", @"Extended (\\n, \\t)", @"Regex ($1 captures)" ]];
    _mode.font = [NSFont systemFontOfSize:11];
    [self addSubview:_mode];
    _caseButton = [NSButton buttonWithTitle:@"Match case"
                                     target:nil
                                     action:nil];
    [_caseButton setButtonType:NSButtonTypeSwitch];
    _wordButton = [NSButton buttonWithTitle:@"Whole word"
                                     target:nil
                                     action:nil];
    [_wordButton setButtonType:NSButtonTypeSwitch];
    [self addSubview:_caseButton];
    [self addSubview:_wordButton];

    for (NSArray<id> *entry in @[
             @[ @"Previous", @(RSTPD_CMD_FIND_PREVIOUS) ],
             @[ @"Next", @(RSTPD_CMD_FIND_NEXT) ],
             @[ @"Close", @(RSTPD_CMD_SEARCH_CLOSE) ],
             @[ @"Replace", @(RSTPD_CMD_REPLACE) ],
             @[ @"Replace all", @(RSTPD_CMD_REPLACE_ALL) ],
             @[ @"Find all: current document", @(RSTPD_CMD_FIND_ALL_CURRENT) ],
             @[ @"Find all: all open documents", @(RSTPD_CMD_FIND_ALL_OPEN) ],
         ]) {
        NSButton *button = [NSButton buttonWithTitle:entry[0]
                                              target:self
                                              action:@selector(buttonClicked:)];
        button.tag = [entry[1] integerValue];
        button.bezelStyle = NSBezelStyleRounded;
        button.controlSize = NSControlSizeSmall;
        button.font = [NSFont systemFontOfSize:11];
        button.toolTip = entry[0];
        [self addSubview:button];
        _buttons[entry[1]] = button;
    }

    NSTextField *folderLabel = [NSTextField labelWithString:@"Folder:"];
    folderLabel.font = [NSFont systemFontOfSize:11];
    NSTextField *filtersLabel = [NSTextField labelWithString:@"File filters:"];
    filtersLabel.font = [NSFont systemFontOfSize:11];
    _directory = [[NSTextField alloc] initWithFrame:NSZeroRect];
    _directory.placeholderString = @"Folder to search";
    _directory.toolTip = @"Search files on disk, not unsaved tab contents";
    _directory.font = [NSFont systemFontOfSize:12];
    _filters = [[NSTextField alloc] initWithFrame:NSZeroRect];
    _filters.stringValue = @"*";
    _filters.toolTip = @"File glob filters, for example *.rs;*.txt;!generated*";
    _filters.font = [NSFont systemFontOfSize:12];
    _recursive = [NSButton buttonWithTitle:@"Include subfolders" target:nil action:nil];
    [_recursive setButtonType:NSButtonTypeSwitch];
    _recursive.state = NSControlStateValueOn;
    _hiddenFiles = [NSButton buttonWithTitle:@"Include hidden files" target:nil action:nil];
    [_hiddenFiles setButtonType:NSButtonTypeSwitch];
    NSButton *choose = [NSButton buttonWithTitle:@"Choose folder..."
                                          target:self
                                          action:@selector(buttonClicked:)];
    choose.tag = RSTPD_CMD_FIND_FOLDER;
    choose.bezelStyle = NSBezelStyleRounded;
    choose.controlSize = NSControlSizeSmall;
    choose.font = [NSFont systemFontOfSize:11];
    NSButton *run = [NSButton buttonWithTitle:@"Find in files"
                                       target:self
                                       action:@selector(buttonClicked:)];
    run.tag = RSTPD_CMD_FIND_FILES_RUN;
    run.bezelStyle = NSBezelStyleRounded;
    run.controlSize = NSControlSizeSmall;
    run.font = [NSFont systemFontOfSize:11];
    _buttons[@(RSTPD_CMD_FIND_FOLDER)] = choose;
    _buttons[@(RSTPD_CMD_FIND_FILES_RUN)] = run;
    for (NSView *view in @[
             folderLabel, filtersLabel, _directory, _filters, _recursive, _hiddenFiles, choose, run
         ]) {
        view.hidden = YES;
        [_folderViews addObject:view];
        [self addSubview:view];
    }
    [self setNeedsLayout:YES];
    return self;
}

- (void)emit:(uint32_t)command {
    if (self.callback != nullptr) {
        self.callback(self.userData, command);
    }
}

- (void)buttonClicked:(NSButton *)sender {
    [self emit:(uint32_t)sender.tag];
}

- (void)queryEntered:(id)sender {
    [self emit:self.enterFind];
}

- (void)replaceEntered:(id)sender {
    [self emit:self.enterReplace];
}

- (int32_t)preferredHeight {
    CGFloat y = 8;
    y += 4 * 32;
    if (self.folderVisible) {
        y += 3 * 32;
    }
    return (int32_t)(y + 8);
}

- (void)layout {
    [super layout];
    CGFloat width = self.bounds.size.width;
    CGFloat padding = 8;
    CGFloat rowHeight = 26;
    CGFloat y = 8;
    CGFloat labelWidth = 56;
    CGFloat fieldX = padding + labelWidth + 6;
    CGFloat buttonWidth = 70;
    CGFloat right = width - padding;

    NSArray<NSView *> *topViews = self.subviews;
    (void)topViews;
    NSTextField *findLabel = nil;
    NSTextField *replaceLabel = nil;
    for (NSView *view in self.subviews) {
        if ([view isKindOfClass:[NSTextField class]] && view != self.query &&
            view != self.replace && view != self.directory && view != self.filters) {
            NSTextField *field = (NSTextField *)view;
            if ([field.stringValue isEqualToString:@"Find:"]) findLabel = field;
            if ([field.stringValue isEqualToString:@"Replace:"]) replaceLabel = field;
            if ([field.stringValue isEqualToString:@"Folder:"]) {
                field.frame = NSMakeRect(padding, y + 4 * 32 + 4, labelWidth, 16);
            }
            if ([field.stringValue isEqualToString:@"File filters:"]) {
                field.frame = NSMakeRect(padding, y + 5 * 32 + 4, labelWidth, 16);
            }
        }
    }
    findLabel.frame = NSMakeRect(padding, y + 4, labelWidth, 16);
    NSButton *previous = self.buttons[@(RSTPD_CMD_FIND_PREVIOUS)];
    NSButton *next = self.buttons[@(RSTPD_CMD_FIND_NEXT)];
    NSButton *close = self.buttons[@(RSTPD_CMD_SEARCH_CLOSE)];
    CGFloat closeWidth = 58;
    CGFloat nextWidth = 54;
    CGFloat previousWidth = 74;
    previous.frame = NSMakeRect(right - closeWidth - nextWidth - previousWidth - 12, y,
                                previousWidth, rowHeight);
    next.frame = NSMakeRect(right - closeWidth - nextWidth - 6, y, nextWidth, rowHeight);
    close.frame = NSMakeRect(right - closeWidth, y, closeWidth, rowHeight);
    self.query.frame =
        NSMakeRect(fieldX, y, MAX(80, previous.frame.origin.x - fieldX - 8), rowHeight);
    y += 32;

    replaceLabel.frame = NSMakeRect(padding, y + 4, labelWidth, 16);
    NSButton *replace = self.buttons[@(RSTPD_CMD_REPLACE)];
    NSButton *replaceAll = self.buttons[@(RSTPD_CMD_REPLACE_ALL)];
    replaceAll.frame = NSMakeRect(right - 86, y, 86, rowHeight);
    replace.frame = NSMakeRect(right - 86 - 76 - 6, y, 76, rowHeight);
    self.replace.frame =
        NSMakeRect(fieldX, y, MAX(80, replace.frame.origin.x - fieldX - 8), rowHeight);
    y += 32;

    self.mode.frame = NSMakeRect(fieldX, y, 180, rowHeight);
    self.caseButton.frame = NSMakeRect(fieldX + 190, y + 3, 96, 20);
    self.wordButton.frame = NSMakeRect(fieldX + 294, y + 3, 100, 20);
    y += 32;

    NSButton *findCurrent = self.buttons[@(RSTPD_CMD_FIND_ALL_CURRENT)];
    NSButton *findOpen = self.buttons[@(RSTPD_CMD_FIND_ALL_OPEN)];
    findCurrent.frame = NSMakeRect(padding, y, 190, rowHeight);
    findOpen.frame = NSMakeRect(padding + 196, y, 200, rowHeight);
    y += 32;

    if (self.folderVisible) {
        CGFloat actionWidth = 116;
        self.directory.frame = NSMakeRect(fieldX, y, MAX(80, right - actionWidth - fieldX - 8),
                                          rowHeight);
        NSButton *choose = self.buttons[@(RSTPD_CMD_FIND_FOLDER)];
        choose.frame = NSMakeRect(right - actionWidth, y, actionWidth, rowHeight);
        y += 32;
        self.filters.frame = NSMakeRect(fieldX, y, MAX(80, right - actionWidth - fieldX - 8),
                                        rowHeight);
        NSButton *run = self.buttons[@(RSTPD_CMD_FIND_FILES_RUN)];
        run.frame = NSMakeRect(right - actionWidth, y, actionWidth, rowHeight);
        y += 32;
        self.recursive.frame = NSMakeRect(fieldX, y + 3, 150, 20);
        self.hiddenFiles.frame = NSMakeRect(fieldX + 156, y + 3, 150, 20);
    }
}

- (void)setFolderVisible:(BOOL)visible {
    // Assign the ivar directly: `self.folderVisible = ...` would call this very
    // method (it is the synthesized setter) and recurse until the stack overflows.
    _folderVisible = visible;
    for (NSView *view in self.folderViews) {
        view.hidden = !visible;
    }
    [self setNeedsLayout:YES];
    [self layoutSubtreeIfNeeded];
}

- (void)setFrameSize:(NSSize)newSize {
    [super setFrameSize:newSize];
    [self setNeedsLayout:YES];
}

- (BOOL)controlsDoNotOverlap {
    NSMutableArray<NSValue *> *frames = [NSMutableArray array];
    for (NSView *view in self.subviews) {
        if (view.hidden || view.frame.size.width <= 0 || view.frame.size.height <= 0) {
            continue;
        }
        [frames addObject:[NSValue valueWithRect:view.frame]];
    }
    for (NSUInteger i = 0; i < frames.count; i++) {
        for (NSUInteger j = i + 1; j < frames.count; j++) {
            NSRect overlap = NSIntersectionRect(frames[i].rectValue, frames[j].rectValue);
            if (overlap.size.width > 0.5 && overlap.size.height > 0.5) {
                return NO;
            }
        }
    }
    return YES;
}

- (void)controlTextDidChange:(NSNotification *)notification {
    [self setNeedsLayout:YES];
}

@end

static RstpdSearchBarView *rstpd_search_bar(void *bar) {
    return bar != nullptr ? (__bridge RstpdSearchBarView *)bar : nil;
}

void *rstpd_search_bar_new(RstpdCmdFn callback, void *user_data, uint32_t enter_find,
                           uint32_t enter_replace) {
    RstpdSearchBarView *bar =
        [[RstpdSearchBarView alloc] initWithFrame:NSMakeRect(0, 0, 600, 150)];
    bar.callback = callback;
    bar.userData = user_data;
    bar.enterFind = enter_find;
    bar.enterReplace = enter_replace;
    [bar setFolderVisible:NO];
    bar.hidden = YES;
    return (__bridge_retained void *)bar;
}

void rstpd_search_bar_set_visible(void *bar, bool visible) {
    RstpdSearchBarView *value = rstpd_search_bar(bar);
    if (value != nil) {
        value.hidden = !visible;
    }
}

bool rstpd_search_bar_is_visible(void *bar) {
    RstpdSearchBarView *value = rstpd_search_bar(bar);
    return value != nil && !value.hidden;
}

void rstpd_search_bar_set_folder_visible(void *bar, bool visible) {
    RstpdSearchBarView *value = rstpd_search_bar(bar);
    if (value != nil) {
        [value setFolderVisible:visible];
    }
}

bool rstpd_search_bar_folder_visible(void *bar) {
    RstpdSearchBarView *value = rstpd_search_bar(bar);
    return value != nil && value.folderVisible;
}

int32_t rstpd_search_bar_height(void *bar) {
    RstpdSearchBarView *value = rstpd_search_bar(bar);
    return value != nil ? [value preferredHeight] : 0;
}

const char *rstpd_search_bar_query(void *bar) {
    return rstpd_search_bar(bar).query.stringValue.UTF8String;
}

void rstpd_search_bar_set_query(void *bar, const char *text) {
    rstpd_search_bar(bar).query.stringValue = rstpd_string(text);
}

const char *rstpd_search_bar_replace(void *bar) {
    return rstpd_search_bar(bar).replace.stringValue.UTF8String;
}

void rstpd_search_bar_set_replace(void *bar, const char *text) {
    rstpd_search_bar(bar).replace.stringValue = rstpd_string(text);
}

uint32_t rstpd_search_bar_mode(void *bar) {
    RstpdSearchBarView *value = rstpd_search_bar(bar);
    return value != nil ? (uint32_t)MAX(0, value.mode.indexOfSelectedItem) : 0;
}

void rstpd_search_bar_set_mode(void *bar, uint32_t mode) {
    RstpdSearchBarView *value = rstpd_search_bar(bar);
    if (value != nil) {
        [value.mode selectItemAtIndex:(NSInteger)mode];
    }
}

bool rstpd_search_bar_case(void *bar) {
    RstpdSearchBarView *value = rstpd_search_bar(bar);
    return value != nil && value.caseButton.state == NSControlStateValueOn;
}

void rstpd_search_bar_set_case(void *bar, bool active) {
    rstpd_search_bar(bar).caseButton.state = active ? NSControlStateValueOn : NSControlStateValueOff;
}

bool rstpd_search_bar_word(void *bar) {
    RstpdSearchBarView *value = rstpd_search_bar(bar);
    return value != nil && value.wordButton.state == NSControlStateValueOn;
}

void rstpd_search_bar_set_word(void *bar, bool active) {
    rstpd_search_bar(bar).wordButton.state = active ? NSControlStateValueOn : NSControlStateValueOff;
}

const char *rstpd_search_bar_directory(void *bar) {
    return rstpd_search_bar(bar).directory.stringValue.UTF8String;
}

void rstpd_search_bar_set_directory(void *bar, const char *text) {
    rstpd_search_bar(bar).directory.stringValue = rstpd_string(text);
}

const char *rstpd_search_bar_filters(void *bar) {
    return rstpd_search_bar(bar).filters.stringValue.UTF8String;
}

void rstpd_search_bar_set_filters(void *bar, const char *text) {
    rstpd_search_bar(bar).filters.stringValue = rstpd_string(text);
}

bool rstpd_search_bar_recursive(void *bar) {
    RstpdSearchBarView *value = rstpd_search_bar(bar);
    return value != nil && value.recursive.state == NSControlStateValueOn;
}

void rstpd_search_bar_set_recursive(void *bar, bool active) {
    rstpd_search_bar(bar).recursive.state =
        active ? NSControlStateValueOn : NSControlStateValueOff;
}

bool rstpd_search_bar_hidden(void *bar) {
    RstpdSearchBarView *value = rstpd_search_bar(bar);
    return value != nil && value.hiddenFiles.state == NSControlStateValueOn;
}

void rstpd_search_bar_set_hidden(void *bar, bool active) {
    rstpd_search_bar(bar).hiddenFiles.state =
        active ? NSControlStateValueOn : NSControlStateValueOff;
}

void rstpd_search_bar_set_button_enabled(void *bar, uint32_t command, bool enabled) {
    RstpdSearchBarView *value = rstpd_search_bar(bar);
    NSButton *button = value.buttons[@(command)];
    if (button != nil) {
        button.enabled = enabled;
    }
}

void rstpd_search_bar_focus_query(void *bar) {
    RstpdSearchBarView *value = rstpd_search_bar(bar);
    if (value != nil && value.window != nil) {
        [value.window makeFirstResponder:value.query];
    }
}

void rstpd_search_bar_select_all_query(void *bar) {
    RstpdSearchBarView *value = rstpd_search_bar(bar);
    if (value != nil && value.window != nil) {
        [value.window makeFirstResponder:value.query];
        [value.query selectText:nil];
    }
}

void rstpd_search_bar_trigger_button(void *bar, uint32_t command) {
    RstpdSearchBarView *value = rstpd_search_bar(bar);
    NSButton *button = value.buttons[@(command)];
    if (button != nil) {
        [button performClick:nil];
    }
}

int32_t rstpd_search_bar_query_width(void *bar) {
    RstpdSearchBarView *value = rstpd_search_bar(bar);
    return value != nil ? (int32_t)value.query.frame.size.width : 0;
}

bool rstpd_search_bar_controls_do_not_overlap(void *bar) {
    RstpdSearchBarView *value = rstpd_search_bar(bar);
    return value != nil && [value controlsDoNotOverlap];
}

void rstpd_search_bar_destroy(void *bar) {
    RstpdSearchBarView *value = rstpd_search_bar(bar);
    if (value == nil) {
        return;
    }
    value.callback = nullptr;
    value.userData = nullptr;
    [value removeFromSuperview];
    CFRelease(bar);
}

static int32_t rstpd_scroll_delta(NSEvent *event) {
    CGFloat delta = event.hasPreciseScrollingDeltas ? event.scrollingDeltaY : event.deltaY;
    int32_t steps = (int32_t)lround(delta * 3.0);
    if (steps == 0 && delta != 0) {
        steps = delta > 0 ? 1 : -1;
    }
    return -steps;
}

@interface RstpdCompareContainerView : NSView
@property(nonatomic, weak) NSView *editorView;
@property(nonatomic, assign) int32_t topInset;
@property(nonatomic, assign) RstpdCompareScrollFn callback;
@property(nonatomic, assign) void *userData;
@end

@implementation RstpdCompareContainerView
- (BOOL)isFlipped {
    return YES;
}

- (void)layout {
    [super layout];
    CGFloat height = self.bounds.size.height;
    CGFloat inset = MAX(0, MIN((CGFloat)self.topInset, MAX(0, height - 1)));
    self.editorView.frame = NSMakeRect(0, inset, self.bounds.size.width, MAX(1, height - inset));
}

- (void)drawRect:(NSRect)dirtyRect {
    [NSColor.textBackgroundColor setFill];
    NSRectFill(self.bounds);
}

- (void)scrollWheel:(NSEvent *)event {
    NSPoint point = [self convertPoint:event.locationInWindow fromView:nil];
    if (self.topInset > 0 && point.y < self.topInset && self.callback != nullptr) {
        self.callback(self.userData, rstpd_scroll_delta(event));
        return;
    }
    [super scrollWheel:event];
}
@end

@interface RstpdPaneView : NSView
@property(nonatomic, strong) NSView *tabBar;
@property(nonatomic, strong) RstpdCompareContainerView *container;
@property(nonatomic, assign) RstpdCompareScrollFn scrollCallback;
@property(nonatomic, assign) void *userData;
- (instancetype)initWithTabBar:(NSView *)tabBar
                        editor:(NSView *)editor
                        scroll:(RstpdCompareScrollFn)scroll
                      userData:(void *)userData;
@end

@implementation RstpdPaneView
- (BOOL)isFlipped {
    return YES;
}

- (instancetype)initWithTabBar:(NSView *)tabBar
                        editor:(NSView *)editor
                        scroll:(RstpdCompareScrollFn)scroll
                      userData:(void *)userData {
    self = [super initWithFrame:NSZeroRect];
    if (self != nil) {
        _tabBar = tabBar;
        _scrollCallback = scroll;
        _userData = userData;
        _container = [[RstpdCompareContainerView alloc] initWithFrame:NSZeroRect];
        _container.editorView = editor;
        _container.callback = scroll;
        _container.userData = userData;
        [self addSubview:_tabBar];
        [self addSubview:_container];
        [_container addSubview:editor];
    }
    return self;
}

- (void)layout {
    [super layout];
    CGFloat tabHeight = 28;
    self.tabBar.frame = NSMakeRect(0, 0, self.bounds.size.width, tabHeight);
    self.container.frame =
        NSMakeRect(0, tabHeight, self.bounds.size.width, MAX(1, self.bounds.size.height - tabHeight));
    [self.container layoutSubtreeIfNeeded];
}
@end

void *rstpd_compare_pane_new(void *tab_bar, void *scintilla_view, RstpdCompareScrollFn on_scroll,
                             void *user_data) {
    if (tab_bar == nullptr || scintilla_view == nullptr) {
        return nullptr;
    }
    RstpdPaneView *pane =
        [[RstpdPaneView alloc] initWithTabBar:(__bridge NSView *)tab_bar
                                       editor:(__bridge NSView *)scintilla_view
                                       scroll:on_scroll
                                     userData:user_data];
    return (__bridge_retained void *)pane;
}

static RstpdPaneView *rstpd_pane(void *pane) {
    return pane != nullptr ? (__bridge RstpdPaneView *)pane : nil;
}

void rstpd_compare_pane_set_top_inset(void *pane, int32_t inset) {
    RstpdPaneView *value = rstpd_pane(pane);
    if (value != nil) {
        value.container.topInset = inset;
        [value.container setNeedsLayout:YES];
    }
}

int32_t rstpd_compare_pane_top_inset(void *pane) {
    RstpdPaneView *value = rstpd_pane(pane);
    return value != nil ? value.container.topInset : 0;
}

int32_t rstpd_compare_pane_height(void *pane) {
    RstpdPaneView *value = rstpd_pane(pane);
    return value != nil ? (int32_t)value.container.bounds.size.height : 0;
}

void rstpd_compare_pane_set_visible(void *pane, bool visible) {
    RstpdPaneView *value = rstpd_pane(pane);
    if (value != nil) {
        value.hidden = !visible;
    }
}

bool rstpd_compare_pane_is_visible(void *pane) {
    RstpdPaneView *value = rstpd_pane(pane);
    return value != nil && !value.hidden && value.window != nil;
}

void rstpd_compare_pane_destroy(void *pane) {
    RstpdPaneView *value = rstpd_pane(pane);
    if (value == nil) {
        return;
    }
    value.container.callback = nullptr;
    value.container.userData = nullptr;
    value.scrollCallback = nullptr;
    [value removeFromSuperview];
    CFRelease(pane);
}

@interface RstpdMapHitView : NSView
@property(nonatomic, assign) RstpdMapFn onClick;
@property(nonatomic, assign) RstpdMapFn onScroll;
@property(nonatomic, assign) void *userData;
@end

@implementation RstpdMapHitView
- (BOOL)isFlipped {
    return YES;
}

- (BOOL)acceptsFirstResponder {
    return NO;
}

- (void)mouseDown:(NSEvent *)event {
    NSPoint point = [self convertPoint:event.locationInWindow fromView:nil];
    if (self.onClick != nullptr) {
        self.onClick(self.userData, (int32_t)point.y);
    }
}

- (void)mouseDragged:(NSEvent *)event {
    NSPoint point = [self convertPoint:event.locationInWindow fromView:nil];
    if (self.onClick != nullptr) {
        self.onClick(self.userData, (int32_t)point.y);
    }
}

- (void)scrollWheel:(NSEvent *)event {
    if (self.onScroll != nullptr) {
        self.onScroll(self.userData, rstpd_scroll_delta(event));
    }
}
@end

@interface RstpdMapOverlayView : NSView
@property(nonatomic, strong) NSView *editorView;
@property(nonatomic, strong) RstpdMapHitView *hitView;
@end

@implementation RstpdMapOverlayView
- (BOOL)isFlipped {
    return YES;
}

- (instancetype)initWithEditor:(NSView *)editor
                       onClick:(RstpdMapFn)onClick
                      onScroll:(RstpdMapFn)onScroll
                      userData:(void *)userData {
    self = [super initWithFrame:NSZeroRect];
    if (self != nil) {
        _editorView = editor;
        _hitView = [[RstpdMapHitView alloc] initWithFrame:NSZeroRect];
        _hitView.onClick = onClick;
        _hitView.onScroll = onScroll;
        _hitView.userData = userData;
        [self addSubview:editor];
        [self addSubview:_hitView];
    }
    return self;
}

- (void)layout {
    [super layout];
    self.editorView.frame = self.bounds;
    self.hitView.frame = self.bounds;
}

- (void)drawRect:(NSRect)dirtyRect {
    [NSColor.separatorColor setFill];
    NSRectFill(NSMakeRect(0, 0, 1, self.bounds.size.height));
}
@end

void *rstpd_map_overlay_new(void *scintilla_view, RstpdMapFn on_click, RstpdMapFn on_scroll,
                            void *user_data) {
    if (scintilla_view == nullptr) {
        return nullptr;
    }
    RstpdMapOverlayView *map =
        [[RstpdMapOverlayView alloc] initWithEditor:(__bridge NSView *)scintilla_view
                                           onClick:on_click
                                          onScroll:on_scroll
                                          userData:user_data];
    return (__bridge_retained void *)map;
}

static RstpdMapOverlayView *rstpd_map(void *map) {
    return map != nullptr ? (__bridge RstpdMapOverlayView *)map : nil;
}

void rstpd_map_overlay_set_visible(void *map, bool visible) {
    RstpdMapOverlayView *value = rstpd_map(map);
    if (value != nil) {
        value.hidden = !visible;
    }
}

bool rstpd_map_overlay_is_visible(void *map) {
    RstpdMapOverlayView *value = rstpd_map(map);
    return value != nil && !value.hidden && value.window != nil;
}

int32_t rstpd_map_overlay_height(void *map) {
    RstpdMapOverlayView *value = rstpd_map(map);
    return value != nil ? (int32_t)value.bounds.size.height : 0;
}

void rstpd_map_overlay_destroy(void *map) {
    RstpdMapOverlayView *value = rstpd_map(map);
    if (value == nil) {
        return;
    }
    value.hitView.onClick = nullptr;
    value.hitView.onScroll = nullptr;
    value.hitView.userData = nullptr;
    [value removeFromSuperview];
    CFRelease(map);
}

@interface RstpdResultPanelView : NSView
@property(nonatomic, assign) RstpdCmdFn callback;
@property(nonatomic, assign) void *userData;
@property(nonatomic, strong) NSTextField *title;
@property(nonatomic, strong) NSView *editorView;
@property(nonatomic, strong) NSMutableDictionary<NSNumber *, NSButton *> *buttons;
@end

@implementation RstpdResultPanelView
- (BOOL)isFlipped {
    return YES;
}

- (instancetype)initWithEditor:(NSView *)editor
                      callback:(RstpdCmdFn)callback
                      userData:(void *)userData {
    self = [super initWithFrame:NSZeroRect];
    if (self != nil) {
        _callback = callback;
        _userData = userData;
        _buttons = [NSMutableDictionary dictionary];
        _title = [NSTextField labelWithString:@"Search results"];
        _title.font = [NSFont systemFontOfSize:11];
        _title.lineBreakMode = NSLineBreakByTruncatingTail;
        [self addSubview:_title];
        for (NSArray<id> *entry in @[
                 @[ @"Previous", @1174 ], @[ @"Next", @1173 ], @[ @"Cancel", @1177 ],
                 @[ @"Clear", @1175 ], @[ @"Close", @1176 ]
             ]) {
            NSButton *button = [NSButton buttonWithTitle:entry[0]
                                                  target:self
                                                  action:@selector(buttonClicked:)];
            button.tag = [entry[1] integerValue];
            button.bezelStyle = NSBezelStyleRounded;
            button.controlSize = NSControlSizeSmall;
            button.font = [NSFont systemFontOfSize:11];
            [self addSubview:button];
            _buttons[entry[1]] = button;
            if ([entry[1] integerValue] == 1174 || [entry[1] integerValue] == 1173 ||
                [entry[1] integerValue] == 1177) {
                button.enabled = NO;
            }
        }
        _editorView = editor;
        [self addSubview:editor];
    }
    return self;
}

- (void)layout {
    [super layout];
    CGFloat width = self.bounds.size.width;
    CGFloat header = 28;
    self.title.frame = NSMakeRect(8, 7, MAX(80, width - 380), 16);
    CGFloat x = width - 8;
    for (NSNumber *command in @[ @1176, @1175, @1177, @1173, @1174 ]) {
        NSButton *button = self.buttons[command];
        CGFloat buttonWidth = 62;
        x -= buttonWidth;
        button.frame = NSMakeRect(x, 3, buttonWidth, 22);
        x -= 4;
    }
    self.editorView.frame =
        NSMakeRect(0, header, width, MAX(1, self.bounds.size.height - header));
}

- (void)buttonClicked:(NSButton *)sender {
    if (self.callback != nullptr) {
        self.callback(self.userData, (uint32_t)sender.tag);
    }
}

- (void)setFrameSize:(NSSize)newSize {
    [super setFrameSize:newSize];
    [self setNeedsLayout:YES];
}
@end

void *rstpd_result_panel_new(void *scintilla_view, RstpdCmdFn callback, void *user_data) {
    if (scintilla_view == nullptr) {
        return nullptr;
    }
    RstpdResultPanelView *panel =
        [[RstpdResultPanelView alloc] initWithEditor:(__bridge NSView *)scintilla_view
                                            callback:callback
                                            userData:user_data];
    return (__bridge_retained void *)panel;
}

static RstpdResultPanelView *rstpd_result_panel(void *panel) {
    return panel != nullptr ? (__bridge RstpdResultPanelView *)panel : nil;
}

void rstpd_result_panel_set_visible(void *panel, bool visible) {
    RstpdResultPanelView *value = rstpd_result_panel(panel);
    if (value != nil) {
        value.hidden = !visible;
    }
}

bool rstpd_result_panel_is_visible(void *panel) {
    RstpdResultPanelView *value = rstpd_result_panel(panel);
    return value != nil && !value.hidden && value.window != nil;
}

void rstpd_result_panel_set_title(void *panel, const char *title) {
    RstpdResultPanelView *value = rstpd_result_panel(panel);
    if (value != nil) {
        value.title.stringValue = rstpd_string(title);
        value.title.toolTip = rstpd_string(title);
    }
}

void rstpd_result_panel_set_button_enabled(void *panel, uint32_t command, bool enabled) {
    RstpdResultPanelView *value = rstpd_result_panel(panel);
    NSButton *button = value.buttons[@(command)];
    if (button != nil) {
        button.enabled = enabled;
    }
}

bool rstpd_result_panel_has_focus(void *panel) {
    RstpdResultPanelView *value = rstpd_result_panel(panel);
    return value != nil && rstpd_view_is_first_responder((__bridge void *)value.editorView);
}

int32_t rstpd_result_panel_height(void *panel) {
    RstpdResultPanelView *value = rstpd_result_panel(panel);
    return value != nil ? (int32_t)value.bounds.size.height : 0;
}

void rstpd_result_panel_destroy(void *panel) {
    RstpdResultPanelView *value = rstpd_result_panel(panel);
    if (value == nil) {
        return;
    }
    value.callback = nullptr;
    value.userData = nullptr;
    [value removeFromSuperview];
    CFRelease(panel);
}

@interface RstpdJsonNode : NSObject
@property(nonatomic, copy) NSString *label;
@property(nonatomic, assign) int64_t index;
@property(nonatomic, strong) NSMutableArray<RstpdJsonNode *> *children;
@end

@implementation RstpdJsonNode
- (instancetype)init {
    self = [super init];
    if (self != nil) {
        _children = [NSMutableArray array];
    }
    return self;
}
@end

@interface RstpdJsonTreeView : NSView <NSOutlineViewDataSource, NSOutlineViewDelegate>
@property(nonatomic, strong) NSOutlineView *outline;
@property(nonatomic, strong) NSScrollView *scroll;
@property(nonatomic, strong) NSMutableArray<RstpdJsonNode *> *nodes;
@property(nonatomic, assign) RstpdTreeFn callback;
@property(nonatomic, assign) void *userData;
@property(nonatomic, assign) BOOL suppressSelection;
- (void)setRows:(const RstpdJsonRow *)rows
          count:(size_t)count
       expanded:(const uint32_t *)expanded
 expandedCount:(size_t)expandedCount
       selected:(int64_t)selected;
@end

@implementation RstpdJsonTreeView
- (BOOL)isFlipped {
    return YES;
}

- (instancetype)initWithFrame:(NSRect)frame {
    self = [super initWithFrame:frame];
    if (self == nil) {
        return nil;
    }
    _nodes = [NSMutableArray array];
    _outline = [[NSOutlineView alloc] initWithFrame:NSZeroRect];
    NSTableColumn *column =
        [[NSTableColumn alloc] initWithIdentifier:NSUserInterfaceItemIdentifier(@"label")];
    column.resizingMask = NSTableColumnAutoresizingMask;
    [_outline addTableColumn:column];
    _outline.outlineTableColumn = column;
    _outline.headerView = nil;
    _outline.rowSizeStyle = NSTableViewRowSizeStyleSmall;
    _outline.usesAlternatingRowBackgroundColors = NO;
    _outline.dataSource = self;
    _outline.delegate = self;
    _scroll = [[NSScrollView alloc] initWithFrame:NSZeroRect];
    _scroll.hasVerticalScroller = YES;
    _scroll.hasHorizontalScroller = YES;
    _scroll.documentView = _outline;
    [self addSubview:_scroll];
    return self;
}

- (void)layout {
    [super layout];
    self.scroll.frame = self.bounds;
}

- (void)setRows:(const RstpdJsonRow *)rows
          count:(size_t)count
       expanded:(const uint32_t *)expanded
 expandedCount:(size_t)expandedCount
       selected:(int64_t)selected {
    NSMutableArray<RstpdJsonNode *> *nodes = [NSMutableArray arrayWithCapacity:count];
    for (size_t i = 0; i < count; i++) {
        RstpdJsonNode *node = [RstpdJsonNode new];
        node.label = rstpd_string(rows[i].label);
        node.index = (int64_t)i;
        [nodes addObject:node];
    }
    for (size_t i = 0; i < count; i++) {
        int64_t parent = rows[i].parent;
        if (parent >= 0 && (size_t)parent < nodes.count) {
            [nodes[(NSUInteger)parent].children addObject:nodes[i]];
        }
    }
    self.suppressSelection = YES;
    self.nodes = nodes;
    [self.outline reloadData];
    for (size_t i = 0; i < expandedCount; i++) {
        uint32_t index = expanded[i];
        if (index < nodes.count) {
            [self.outline expandItem:nodes[index]];
        }
    }
    [self.outline deselectAll:nil];
    if (selected >= 0 && (size_t)selected < nodes.count) {
        RstpdJsonNode *node = nodes[(NSUInteger)selected];
        NSInteger row = [self.outline rowForItem:node];
        if (row >= 0) {
            [self.outline selectRowIndexes:[NSIndexSet indexSetWithIndex:(NSUInteger)row]
                     byExtendingSelection:NO];
        }
    }
    self.suppressSelection = NO;
}

- (NSInteger)outlineView:(NSOutlineView *)outlineView
    numberOfChildrenOfItem:(id)item {
    if (item == nil) {
        return (NSInteger)self.nodes.count;
    }
    return (NSInteger)((RstpdJsonNode *)item).children.count;
}

- (id)outlineView:(NSOutlineView *)outlineView
    child:(NSInteger)index
    ofItem:(id)item {
    if (item == nil) {
        return self.nodes[(NSUInteger)index];
    }
    return ((RstpdJsonNode *)item).children[(NSUInteger)index];
}

- (BOOL)outlineView:(NSOutlineView *)outlineView isItemExpandable:(id)item {
    return ((RstpdJsonNode *)item).children.count > 0;
}

- (NSView *)outlineView:(NSOutlineView *)outlineView
     viewForTableColumn:(NSTableColumn *)tableColumn
                   item:(id)item {
    NSTableCellView *cell = [outlineView makeViewWithIdentifier:@"rstpd.json"
                                                          owner:self];
    if (cell == nil) {
        cell = [[NSTableCellView alloc] initWithFrame:NSMakeRect(0, 0, 240, 18)];
        cell.identifier = @"rstpd.json";
        NSTextField *label = [NSTextField labelWithString:@""];
        label.font = [NSFont systemFontOfSize:11];
        label.lineBreakMode = NSLineBreakByTruncatingTail;
        label.autoresizingMask = NSViewWidthSizable;
        [cell addSubview:label];
        cell.textField = label;
    }
    cell.textField.stringValue = ((RstpdJsonNode *)item).label;
    cell.textField.frame = NSMakeRect(2, 1, MAX(40, cell.bounds.size.width - 4), 16);
    return cell;
}

- (void)outlineViewSelectionDidChange:(NSNotification *)notification {
    if (self.suppressSelection) {
        return;
    }
    NSInteger row = self.outline.selectedRow;
    if (row >= 0 && (NSUInteger)row < self.nodes.count && self.callback != nullptr) {
        RstpdJsonNode *node = [self.outline itemAtRow:row];
        if (node != nil) {
            self.callback(self.userData, (uint64_t)node.index);
        }
    }
}
@end

void *rstpd_json_tree_new(RstpdTreeFn on_select, void *user_data) {
    RstpdJsonTreeView *tree = [[RstpdJsonTreeView alloc] initWithFrame:NSZeroRect];
    tree.callback = on_select;
    tree.userData = user_data;
    return (__bridge_retained void *)tree;
}

static RstpdJsonTreeView *rstpd_json_tree(void *tree) {
    return tree != nullptr ? (__bridge RstpdJsonTreeView *)tree : nil;
}

void rstpd_json_tree_set_rows(void *tree, const RstpdJsonRow *rows, size_t count,
                              const uint32_t *expanded, size_t expanded_count,
                              int64_t selected) {
    RstpdJsonTreeView *value = rstpd_json_tree(tree);
    if (value != nil) {
        [value setRows:rows
                 count:count
              expanded:expanded
         expandedCount:expanded_count
              selected:selected];
    }
}

void rstpd_json_tree_set_visible(void *tree, bool visible) {
    RstpdJsonTreeView *value = rstpd_json_tree(tree);
    if (value != nil) {
        value.hidden = !visible;
    }
}

bool rstpd_json_tree_is_visible(void *tree) {
    RstpdJsonTreeView *value = rstpd_json_tree(tree);
    return value != nil && !value.hidden && value.window != nil;
}

void rstpd_json_tree_set_sensitive(void *tree, bool sensitive) {
    RstpdJsonTreeView *value = rstpd_json_tree(tree);
    if (value != nil) {
        value.outline.enabled = sensitive;
    }
}

bool rstpd_json_tree_is_sensitive(void *tree) {
    RstpdJsonTreeView *value = rstpd_json_tree(tree);
    return value != nil && value.outline.enabled;
}

int64_t rstpd_json_tree_selected(void *tree) {
    RstpdJsonTreeView *value = rstpd_json_tree(tree);
    if (value == nil || value.outline.selectedRow < 0) {
        return -1;
    }
    RstpdJsonNode *node = [value.outline itemAtRow:value.outline.selectedRow];
    return node != nil ? node.index : -1;
}

size_t rstpd_json_tree_expanded(void *tree, uint32_t *out, size_t max) {
    RstpdJsonTreeView *value = rstpd_json_tree(tree);
    if (value == nil) {
        return 0;
    }
    size_t count = 0;
    for (RstpdJsonNode *node in value.nodes) {
        if (count >= max) {
            break;
        }
        if ([value.outline isItemExpanded:node]) {
            if (out != nullptr) {
                out[count] = (uint32_t)node.index;
            }
            count++;
        }
    }
    return count;
}

void rstpd_json_tree_expand_index(void *tree, uint64_t index) {
    RstpdJsonTreeView *value = rstpd_json_tree(tree);
    if (value != nil && index < value.nodes.count) {
        [value.outline expandItem:value.nodes[(NSUInteger)index]];
    }
}

void rstpd_json_tree_destroy(void *tree) {
    RstpdJsonTreeView *value = rstpd_json_tree(tree);
    if (value == nil) {
        return;
    }
    value.callback = nullptr;
    value.userData = nullptr;
    value.outline.dataSource = nil;
    value.outline.delegate = nil;
    [value removeFromSuperview];
    CFRelease(tree);
}

void *rstpd_status_bar_new(void) {
    NSTextField *status = [NSTextField labelWithString:@""];
    status.font = [NSFont systemFontOfSize:11];
    status.lineBreakMode = NSLineBreakByTruncatingTail;
    return (__bridge_retained void *)status;
}

static NSTextField *rstpd_status(void *status) {
    return status != nullptr ? (__bridge NSTextField *)status : nil;
}

void rstpd_status_bar_set_text(void *status, const char *text) {
    NSTextField *value = rstpd_status(status);
    if (value != nil) {
        value.stringValue = rstpd_string(text);
    }
}

const char *rstpd_status_bar_text(void *status) {
    NSTextField *value = rstpd_status(status);
    return value != nil ? value.stringValue.UTF8String : "";
}

void rstpd_status_bar_set_tooltip(void *status, const char *text) {
    NSTextField *value = rstpd_status(status);
    if (value != nil) {
        value.toolTip = rstpd_string(text);
    }
}

void rstpd_status_bar_destroy(void *status) {
    if (status != nullptr) {
        [(__bridge NSTextField *)status removeFromSuperview];
        CFRelease(status);
    }
}

@interface RstpdSplitView : NSSplitView
@end

@implementation RstpdSplitView
- (BOOL)isFlipped {
    return YES;
}
@end

@interface RstpdBodyView : NSView
@property(nonatomic, strong) NSView *tree;
@property(nonatomic, strong) NSSplitView *split;
@property(nonatomic, strong) NSView *map;
@end

@implementation RstpdBodyView
- (BOOL)isFlipped {
    return YES;
}

- (void)layout {
    [super layout];
    CGFloat width = self.bounds.size.width;
    CGFloat treeWidth = self.tree.hidden ? 0 : 260;
    CGFloat mapWidth = self.map.hidden ? 0 : 115;
    self.tree.frame = NSMakeRect(0, 0, treeWidth, self.bounds.size.height);
    self.map.frame = NSMakeRect(width - mapWidth, 0, mapWidth, self.bounds.size.height);
    self.split.frame =
        NSMakeRect(treeWidth, 0, MAX(1, width - treeWidth - mapWidth), self.bounds.size.height);
    [self.split adjustSubviews];
}
@end

@interface RstpdWorkspaceView : RstpdRootView
@property(nonatomic, strong) NSView *search;
@property(nonatomic, strong) RstpdBodyView *body;
@property(nonatomic, strong) NSSplitView *contentSplit;
@property(nonatomic, strong) NSView *results;
@property(nonatomic, strong) NSTextField *status;
@end

@implementation RstpdWorkspaceView
- (BOOL)isFlipped {
    return YES;
}

- (void)layout {
    [super layout];
    CGFloat width = self.bounds.size.width;
    CGFloat height = self.bounds.size.height;
    CGFloat statusHeight = 24;
    CGFloat searchHeight = self.search.hidden ? 0 : 136;
    if ([self.search isKindOfClass:[RstpdSearchBarView class]]) {
        searchHeight = self.search.hidden ? 0 : [(RstpdSearchBarView *)self.search preferredHeight];
    }
    self.search.frame = NSMakeRect(0, 0, width, searchHeight);
    self.status.frame = NSMakeRect(8, height - statusHeight + 4, MAX(1, width - 16), 16);
    self.contentSplit.frame =
        NSMakeRect(0, searchHeight, width, MAX(1, height - searchHeight - statusHeight));
    [self.contentSplit adjustSubviews];
    [self.body layoutSubtreeIfNeeded];
}

- (void)layoutSubtreeIfNeeded {
    [super layoutSubtreeIfNeeded];
    [self layout];
}
@end

void *rstpd_workspace_new(void *window, void *search_bar, void *json_tree, void *pane0,
                          void *pane1, void *map_overlay, void *result_panel,
                          void *status_bar) {
    if (window == nullptr) {
        return nullptr;
    }
    NSWindow *value = (__bridge NSWindow *)window;
    RstpdWorkspaceView *workspace =
        [[RstpdWorkspaceView alloc] initWithFrame:value.contentView.bounds];
    workspace.search = (__bridge NSView *)search_bar;
    workspace.results = (__bridge NSView *)result_panel;
    workspace.status = (__bridge NSTextField *)status_bar;
    [workspace addSubview:workspace.search];

    RstpdSplitView *split = [[RstpdSplitView alloc] initWithFrame:NSZeroRect];
    split.vertical = YES;
    split.dividerStyle = NSSplitViewDividerStyleThin;
    if (pane0 != nullptr) {
        [split addSubview:(__bridge NSView *)pane0];
    }
    if (pane1 != nullptr) {
        [split addSubview:(__bridge NSView *)pane1];
    }

    RstpdBodyView *body = [[RstpdBodyView alloc] initWithFrame:NSZeroRect];
    body.tree = (__bridge NSView *)json_tree;
    body.map = (__bridge NSView *)map_overlay;
    body.split = split;
    [body addSubview:body.tree];
    [body addSubview:body.split];
    [body addSubview:body.map];
    workspace.body = body;

    RstpdSplitView *contentSplit = [[RstpdSplitView alloc] initWithFrame:NSZeroRect];
    contentSplit.vertical = NO;
    contentSplit.dividerStyle = NSSplitViewDividerStyleThin;
    [contentSplit addSubview:body];
    [contentSplit addSubview:workspace.results];
    workspace.contentSplit = contentSplit;
    [workspace addSubview:contentSplit];
    [workspace addSubview:workspace.status];
    workspace.search.hidden = YES;
    workspace.results.hidden = YES;
    body.tree.hidden = YES;
    body.map.hidden = YES;
    value.contentView = workspace;
    [workspace registerForDraggedTypes:@[ NSPasteboardTypeFileURL ]];
    [workspace layoutSubtreeIfNeeded];
    return (__bridge_retained void *)workspace;
}

static RstpdWorkspaceView *rstpd_workspace(void *workspace) {
    return workspace != nullptr ? (__bridge RstpdWorkspaceView *)workspace : nil;
}

void rstpd_workspace_set_search_visible(void *workspace, bool visible) {
    RstpdWorkspaceView *value = rstpd_workspace(workspace);
    if (value != nil) {
        value.search.hidden = !visible;
        [value setNeedsLayout:YES];
    }
}

void rstpd_workspace_set_tree_visible(void *workspace, bool visible) {
    RstpdWorkspaceView *value = rstpd_workspace(workspace);
    if (value != nil) {
        value.body.tree.hidden = !visible;
        [value.body setNeedsLayout:YES];
    }
}

void rstpd_workspace_set_map_visible(void *workspace, bool visible) {
    RstpdWorkspaceView *value = rstpd_workspace(workspace);
    if (value != nil) {
        value.body.map.hidden = !visible;
        [value.body setNeedsLayout:YES];
    }
}

void rstpd_workspace_set_pane_visible(void *workspace, uint32_t pane, bool visible) {
    RstpdWorkspaceView *value = rstpd_workspace(workspace);
    if (value != nil && pane < value.body.split.subviews.count) {
        value.body.split.subviews[pane].hidden = !visible;
        [value.body.split adjustSubviews];
    }
}

void rstpd_workspace_set_results_visible(void *workspace, bool visible) {
    RstpdWorkspaceView *value = rstpd_workspace(workspace);
    if (value != nil) {
        BOOL wasHidden = value.results.hidden;
        value.results.hidden = !visible;
        [value.contentSplit adjustSubviews];
        [value setNeedsLayout:YES];
        [value layoutSubtreeIfNeeded];
        if (visible && wasHidden && value.contentSplit.bounds.size.height > 360) {
            [value.contentSplit
                setPosition:value.contentSplit.bounds.size.height - 240
             ofDividerAtIndex:0];
        }
    }
}

int32_t rstpd_workspace_results_position(void *workspace) {
    RstpdWorkspaceView *value = rstpd_workspace(workspace);
    if (value == nil || value.contentSplit.subviews.count == 0) {
        return 0;
    }
    return (int32_t)value.contentSplit.subviews[0].frame.size.height;
}

void rstpd_workspace_set_results_position(void *workspace, int32_t position) {
    RstpdWorkspaceView *value = rstpd_workspace(workspace);
    if (value == nil) {
        return;
    }
    CGFloat height = value.contentSplit.bounds.size.height;
    CGFloat top = MAX(120, MIN((CGFloat)position, MAX(120, height - 120)));
    [value.contentSplit setPosition:top ofDividerAtIndex:0];
}

int32_t rstpd_workspace_height(void *workspace) {
    RstpdWorkspaceView *value = rstpd_workspace(workspace);
    return value != nil ? (int32_t)value.bounds.size.height : 0;
}

void rstpd_workspace_destroy(void *workspace) {
    RstpdWorkspaceView *value = rstpd_workspace(workspace);
    if (value == nil) {
        return;
    }
    [value removeFromSuperview];
    CFRelease(workspace);
}

int32_t rstpd_alert(void *parent, const char *text, int32_t kind, const char *const *buttons,
                    size_t count) {
    if (g_alertResponses.count > 0) {
        int32_t response = g_alertResponses.firstObject.intValue;
        [g_alertResponses removeObjectAtIndex:0];
        return response;
    }
    NSAlert *alert = [[NSAlert alloc] init];
    switch (kind) {
        case 1:
            alert.alertStyle = NSAlertStyleWarning;
            break;
        case 2:
            alert.alertStyle = NSAlertStyleCritical;
            break;
        default:
            alert.alertStyle = NSAlertStyleInformational;
            break;
    }
    alert.messageText = rstpd_string(text);
    for (size_t i = 0; i < count; i++) {
        [alert addButtonWithTitle:rstpd_string(buttons[i])];
    }
    if (count == 0) {
        [alert addButtonWithTitle:@"OK"];
    }
    (void)parent;
    NSModalResponse response = [alert runModal];
    return (int32_t)(response - NSAlertFirstButtonReturn);
}

char *rstpd_file_dialog(void *parent, int32_t mode, const char *title, const char *initial_dir,
                        const char *initial_name) {
    NSWindow *window = parent != nullptr ? (__bridge NSWindow *)parent : nil;
    NSURL *directory = nil;
    if (initial_dir != nullptr && initial_dir[0] != '\0') {
        directory = [NSURL fileURLWithPath:rstpd_string(initial_dir)];
    }
    if (mode == 1) {
        NSSavePanel *panel = [NSSavePanel savePanel];
        panel.title = rstpd_string(title);
        if (directory != nil) {
            panel.directoryURL = directory;
        }
        if (initial_name != nullptr && initial_name[0] != '\0') {
            panel.nameFieldStringValue = rstpd_string(initial_name);
        }
        if ([panel runModal] != NSModalResponseOK) {
            return nullptr;
        }
        return strdup(panel.URL.path.fileSystemRepresentation);
    }
    NSOpenPanel *panel = [NSOpenPanel openPanel];
    panel.title = rstpd_string(title);
    panel.canChooseFiles = mode != 2;
    panel.canChooseDirectories = mode == 2;
    panel.allowsMultipleSelection = NO;
    if (directory != nil) {
        panel.directoryURL = directory;
    }
    if ([panel runModal] != NSModalResponseOK) {
        return nullptr;
    }
    (void)window;
    return strdup(panel.URL.path.fileSystemRepresentation);
}

void rstpd_string_free(char *string) {
    free(string);
}

char *rstpd_clipboard_get_text(void) {
    NSString *text = [[NSPasteboard generalPasteboard] stringForType:NSPasteboardTypeString];
    return text != nil ? strdup(text.UTF8String) : nullptr;
}

bool rstpd_clipboard_set_text(const char *text) {
    NSPasteboard *pasteboard = [NSPasteboard generalPasteboard];
    [pasteboard clearContents];
    return [pasteboard setString:rstpd_string(text) forType:NSPasteboardTypeString];
}

void rstpd_test_push_alert_response(int32_t response) {
    if (g_alertResponses == nil) {
        g_alertResponses = [NSMutableArray array];
    }
    [g_alertResponses addObject:@(response)];
}

void rstpd_test_clear_alert_responses(void) {
    [g_alertResponses removeAllObjects];
}

@interface RstpdFontDialogController : NSObject <NSTableViewDataSource, NSTableViewDelegate, NSSearchFieldDelegate>
@property(nonatomic, strong) NSWindow *window;
@property(nonatomic, strong) NSTableView *table;
@property(nonatomic, strong) NSTextField *sizeField;
@property(nonatomic, strong) NSStepper *stepper;
@property(nonatomic, strong) NSTextField *sample;
@property(nonatomic, strong) NSArray<NSString *> *families;
@property(nonatomic, strong) NSArray<NSString *> *filteredFamilies;
@property(nonatomic, strong) NSSearchField *searchField;
@property(nonatomic, copy) NSString *selectedFamily;
@property(nonatomic, assign) BOOL accepted;
@property(nonatomic, assign) double selectedSize;
- (BOOL)run:(NSString *)family size:(double)size;
@end

@implementation RstpdFontDialogController
- (BOOL)run:(NSString *)family size:(double)size {
    self.families = [[[NSFontManager sharedFontManager] availableFontFamilies]
        sortedArrayUsingSelector:@selector(localizedCaseInsensitiveCompare:)];
    self.filteredFamilies = self.families;
    self.selectedFamily = family;
    self.selectedSize = size;
    self.accepted = NO;
    self.window = [[NSWindow alloc]
        initWithContentRect:NSMakeRect(0, 0, 560, 430)
                  styleMask:NSWindowStyleMaskTitled | NSWindowStyleMaskClosable
                    backing:NSBackingStoreBuffered
                      defer:NO];
    self.window.title = @"Editor font";
    self.window.releasedWhenClosed = NO;

    self.searchField = [[NSSearchField alloc] initWithFrame:NSMakeRect(16, 392, 300, 26)];
    self.searchField.placeholderString = @"Search font families";
    self.searchField.delegate = self;
    [self.window.contentView addSubview:self.searchField];
    self.table = [[NSTableView alloc] initWithFrame:NSZeroRect];
    NSTableColumn *column =
        [[NSTableColumn alloc] initWithIdentifier:NSUserInterfaceItemIdentifier(@"family")];
    column.width = 280;
    [self.table addTableColumn:column];
    self.table.headerView = nil;
    self.table.rowSizeStyle = NSTableViewRowSizeStyleSmall;
    self.table.dataSource = self;
    self.table.delegate = self;
    NSScrollView *scroll = [[NSScrollView alloc] initWithFrame:NSMakeRect(16, 92, 300, 292)];
    scroll.hasVerticalScroller = YES;
    scroll.documentView = self.table;
    [self.window.contentView addSubview:scroll];

    NSTextField *sizeLabel = [NSTextField labelWithString:@"Size (pt):"];
    sizeLabel.frame = NSMakeRect(336, 392, 100, 18);
    [self.window.contentView addSubview:sizeLabel];
    self.sizeField = [[NSTextField alloc] initWithFrame:NSMakeRect(336, 360, 70, 24)];
    self.sizeField.stringValue = [NSString stringWithFormat:@"%g", size];
    NSNumberFormatter *formatter = [NSNumberFormatter new];
    formatter.minimum = @4;
    formatter.maximum = @72;
    formatter.minimumFractionDigits = 0;
    formatter.maximumFractionDigits = 2;
    self.sizeField.formatter = formatter;
    self.sizeField.target = self;
    self.sizeField.action = @selector(sizeChanged:);
    [self.window.contentView addSubview:self.sizeField];
    self.stepper = [[NSStepper alloc] initWithFrame:NSMakeRect(412, 360, 19, 24)];
    self.stepper.minValue = 4;
    self.stepper.maxValue = 72;
    self.stepper.increment = 1;
    self.stepper.doubleValue = size;
    self.stepper.target = self;
    self.stepper.action = @selector(stepperChanged:);
    [self.window.contentView addSubview:self.stepper];
    self.sample = [NSTextField labelWithString:@"The quick brown fox"];
    self.sample.frame = NSMakeRect(336, 282, 200, 60);
    self.sample.lineBreakMode = NSLineBreakByWordWrapping;
    self.sample.maximumNumberOfLines = 3;
    [self.window.contentView addSubview:self.sample];
    NSTextField *hint = [NSTextField labelWithString:@"Choose a family and a size between 4 and 72 points."];
    hint.frame = NSMakeRect(336, 240, 200, 32);
    hint.lineBreakMode = NSLineBreakByWordWrapping;
    hint.maximumNumberOfLines = 2;
    hint.font = [NSFont systemFontOfSize:11];
    hint.textColor = NSColor.secondaryLabelColor;
    [self.window.contentView addSubview:hint];

    NSButton *cancel = [NSButton buttonWithTitle:@"Cancel" target:self action:@selector(cancel:)];
    cancel.frame = NSMakeRect(336, 12, 90, 28);
    cancel.keyEquivalent = @"\e";
    [self.window.contentView addSubview:cancel];
    NSButton *ok = [NSButton buttonWithTitle:@"OK" target:self action:@selector(confirm:)];
    ok.frame = NSMakeRect(438, 12, 90, 28);
    ok.keyEquivalent = @"\r";
    [self.window.contentView addSubview:ok];

    [self.window center];
    [self.table reloadData];
    NSInteger row = [self.filteredFamilies indexOfObject:family];
    if (row != NSNotFound) {
        [self.table selectRowIndexes:[NSIndexSet indexSetWithIndex:(NSUInteger)row]
                byExtendingSelection:NO];
        [self.table scrollRowToVisible:row];
    }
    [self updateSample];
    [NSApp runModalForWindow:self.window];
    [self.window orderOut:nil];
    return self.accepted;
}

- (NSInteger)numberOfRowsInTableView:(NSTableView *)tableView {
    return (NSInteger)self.filteredFamilies.count;
}

- (void)controlTextDidChange:(NSNotification *)notification {
    NSString *needle = self.searchField.stringValue;
    if (needle.length == 0) {
        self.filteredFamilies = self.families;
    } else {
        NSPredicate *predicate =
            [NSPredicate predicateWithFormat:@"CONTAINS[cd] %@", needle];
        self.filteredFamilies = [self.families filteredArrayUsingPredicate:predicate];
    }
    [self.table reloadData];
    NSInteger row = [self.filteredFamilies indexOfObject:self.selectedFamily];
    if (row != NSNotFound) {
        [self.table selectRowIndexes:[NSIndexSet indexSetWithIndex:(NSUInteger)row]
                byExtendingSelection:NO];
        [self.table scrollRowToVisible:row];
    }
}

- (NSView *)tableView:(NSTableView *)tableView
    viewForTableColumn:(NSTableColumn *)tableColumn
                   row:(NSInteger)row {
    NSTableCellView *cell = [tableView makeViewWithIdentifier:@"rstpd.font" owner:self];
    if (cell == nil) {
        cell = [[NSTableCellView alloc] initWithFrame:NSMakeRect(0, 0, 280, 18)];
        cell.identifier = @"rstpd.font";
        NSTextField *label = [NSTextField labelWithString:@""];
        label.font = [NSFont systemFontOfSize:11];
        label.frame = NSMakeRect(2, 1, 270, 16);
        label.autoresizingMask = NSViewWidthSizable;
        [cell addSubview:label];
        cell.textField = label;
    }
    cell.textField.stringValue = self.filteredFamilies[(NSUInteger)row];
    return cell;
}

- (void)tableViewSelectionDidChange:(NSNotification *)notification {
    NSInteger row = self.table.selectedRow;
    if (row >= 0 && (NSUInteger)row < self.filteredFamilies.count) {
        self.selectedFamily = self.filteredFamilies[(NSUInteger)row];
        [self updateSample];
    }
}

- (void)updateSample {
    double size = MAX(4, MIN(72, self.sizeField.doubleValue));
    self.sample.font = [NSFont fontWithName:self.selectedFamily ?: @"Menlo" size:size]
                           ?: [NSFont systemFontOfSize:size];
}

- (void)stepperChanged:(id)sender {
    self.sizeField.doubleValue = self.stepper.doubleValue;
    [self updateSample];
}

- (void)sizeChanged:(id)sender {
    self.stepper.doubleValue = self.sizeField.doubleValue;
    [self updateSample];
}

- (void)cancel:(id)sender {
    self.accepted = NO;
    [NSApp stopModalWithCode:0];
}

- (void)confirm:(id)sender {
    NSInteger row = self.table.selectedRow;
    if (row < 0 || (NSUInteger)row >= self.filteredFamilies.count || self.sizeField.doubleValue < 4 ||
        self.sizeField.doubleValue > 72) {
        NSBeep();
        return;
    }
    self.selectedFamily = self.filteredFamilies[(NSUInteger)row];
    self.selectedSize = self.sizeField.doubleValue;
    self.accepted = YES;
    [NSApp stopModalWithCode:1];
}
@end

static void rstpd_copy_family(RstpdFontC *destination, NSString *family) {
    const char *utf8 = family.UTF8String ?: "";
    strncpy(destination->family, utf8, sizeof(destination->family) - 1);
    destination->family[sizeof(destination->family) - 1] = '\0';
}

void rstpd_test_set_font_dialog_response(bool accepted, const RstpdFontC *response) {
    g_fontInitialRecorded = false;
    g_fontResponseSet = true;
    g_fontResponseAccepted = accepted;
    if (response != nullptr) {
        g_fontResponse = *response;
    }
}

bool rstpd_test_font_dialog_initial(RstpdFontC *out) {
    if (out != nullptr) {
        *out = g_fontInitial;
    }
    // Independent of g_fontOpened, which rstpd_test_take_font_dialog_opened() clears.
    return g_fontInitialRecorded;
}

bool rstpd_test_take_font_dialog_opened(void) {
    bool opened = g_fontOpened;
    g_fontOpened = false;
    return opened;
}

bool rstpd_font_dialog(void *parent, const RstpdFontC *initial, RstpdFontC *out) {
    if (initial == nullptr || out == nullptr) {
        return false;
    }
    g_fontInitial = *initial;
    g_fontInitialRecorded = true;
    g_fontOpened = true;
    if (g_fontResponseSet) {
        g_fontResponseSet = false;
        if (g_fontResponseAccepted) {
            *out = g_fontResponse;
        }
        return g_fontResponseAccepted;
    }
    NSString *family = rstpd_string(initial->family);
    double size = initial->size_hundredths > 0 ? initial->size_hundredths / 100.0 : 11.0;
    RstpdFontDialogController *controller = [RstpdFontDialogController new];
    BOOL accepted = [controller run:family size:size];
    if (!accepted) {
        return false;
    }
    rstpd_copy_family(out, controller.selectedFamily);
    out->size_hundredths = (int32_t)lround(controller.selectedSize * 100.0);
    (void)parent;
    return true;
}

@interface RstpdCompareDialogController : NSObject
@property(nonatomic, strong) NSWindow *window;
@property(nonatomic, strong) NSArray<NSButton *> *checks;
@property(nonatomic, strong) NSTextField *regex;
@property(nonatomic, assign) BOOL accepted;
- (BOOL)run:(const RstpdCompareOptionsC *)initial out:(RstpdCompareOptionsC *)out;
@end

@implementation RstpdCompareDialogController
- (BOOL)run:(const RstpdCompareOptionsC *)initial out:(RstpdCompareOptionsC *)out {
    self.accepted = NO;
    self.window = [[NSWindow alloc]
        initWithContentRect:NSMakeRect(0, 0, 540, 310)
                  styleMask:NSWindowStyleMaskTitled | NSWindowStyleMaskClosable
                    backing:NSBackingStoreBuffered
                      defer:NO];
    self.window.title = @"Compare options";
    self.window.releasedWhenClosed = NO;
    NSArray<NSString *> *titles = @[
        @"Ignore whitespace", @"Ignore case", @"Ignore empty lines", @"Detect moved lines",
        @"Align corresponding lines (temporarily disable wrapping)"
    ];
    BOOL values[5] = { initial->ignore_whitespace, initial->ignore_case,
                       initial->ignore_empty_lines, initial->detect_moves, initial->align };
    NSMutableArray<NSButton *> *checks = [NSMutableArray array];
    CGFloat y = 270;
    for (NSUInteger i = 0; i < titles.count; i++) {
        NSButton *check = [NSButton buttonWithTitle:titles[i] target:nil action:nil];
        [check setButtonType:NSButtonTypeSwitch];
        check.state = values[i] ? NSControlStateValueOn : NSControlStateValueOff;
        check.frame = NSMakeRect(16, y, 500, 22);
        [self.window.contentView addSubview:check];
        [checks addObject:check];
        y -= 30;
    }
    self.checks = checks;
    NSTextField *label = [NSTextField labelWithString:@"Ignore regex matches (empty disables):"];
    label.frame = NSMakeRect(16, 80, 400, 18);
    [self.window.contentView addSubview:label];
    self.regex = [[NSTextField alloc] initWithFrame:NSMakeRect(16, 48, 508, 24)];
    RstpdLengthFormatter *formatter = [RstpdLengthFormatter new];
    formatter.maximum = 32768;
    self.regex.formatter = formatter;
    self.regex.stringValue = rstpd_string(initial->ignore_regex);
    [self.window.contentView addSubview:self.regex];
    NSButton *cancel = [NSButton buttonWithTitle:@"Cancel" target:self action:@selector(cancel:)];
    cancel.frame = NSMakeRect(336, 10, 88, 28);
    cancel.keyEquivalent = @"\e";
    [self.window.contentView addSubview:cancel];
    NSButton *apply = [NSButton buttonWithTitle:@"Apply" target:self action:@selector(confirm:)];
    apply.frame = NSMakeRect(432, 10, 88, 28);
    apply.keyEquivalent = @"\r";
    [self.window.contentView addSubview:apply];
    [self.window center];
    [NSApp runModalForWindow:self.window];
    [self.window orderOut:nil];
    if (!self.accepted) {
        return false;
    }
    memset(out, 0, sizeof(*out));
    out->ignore_whitespace = self.checks[0].state == NSControlStateValueOn;
    out->ignore_case = self.checks[1].state == NSControlStateValueOn;
    out->ignore_empty_lines = self.checks[2].state == NSControlStateValueOn;
    out->detect_moves = self.checks[3].state == NSControlStateValueOn;
    out->align = self.checks[4].state == NSControlStateValueOn;
    strncpy(out->ignore_regex, self.regex.stringValue.UTF8String ?: "",
            sizeof(out->ignore_regex) - 1);
    return true;
}

- (void)cancel:(id)sender {
    self.accepted = NO;
    [NSApp stopModalWithCode:0];
}

- (void)confirm:(id)sender {
    self.accepted = YES;
    [NSApp stopModalWithCode:1];
}
@end

void rstpd_test_set_compare_dialog_response(bool accepted,
                                            const RstpdCompareOptionsC *response) {
    g_compareInitialRecorded = false;
    g_compareResponseSet = true;
    g_compareResponseAccepted = accepted;
    if (response != nullptr) {
        g_compareResponse = *response;
    }
}

bool rstpd_test_compare_dialog_initial(RstpdCompareOptionsC *out) {
    if (out != nullptr) {
        *out = g_compareInitial;
    }
    // Independent of g_compareOpened, which the take-opened hook clears.
    return g_compareInitialRecorded;
}

bool rstpd_test_take_compare_dialog_opened(void) {
    bool opened = g_compareOpened;
    g_compareOpened = false;
    return opened;
}

bool rstpd_compare_options_dialog(void *parent, const RstpdCompareOptionsC *initial,
                                  RstpdCompareOptionsC *out) {
    if (initial == nullptr || out == nullptr) {
        return false;
    }
    g_compareInitial = *initial;
    g_compareInitialRecorded = true;
    g_compareOpened = true;
    if (g_compareResponseSet) {
        g_compareResponseSet = false;
        if (g_compareResponseAccepted) {
            *out = g_compareResponse;
        }
        return g_compareResponseAccepted;
    }
    RstpdCompareDialogController *controller = [RstpdCompareDialogController new];
    (void)parent;
    return [controller run:initial out:out];
}




