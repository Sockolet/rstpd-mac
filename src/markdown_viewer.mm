// The Markdown viewer: a separate window hosting a locked-down WKWebView.
//
// Documents are untrusted. Their scripts never run, the page's content security policy
// blocks every load except local images served by the scheme handler below, and the only
// navigations allowed are the initial page and in-page anchors. Links act on a click only.
#include "cocoa_bridge.h"

#import <Cocoa/Cocoa.h>
#import <UniformTypeIdentifiers/UniformTypeIdentifiers.h>
#import <WebKit/WebKit.h>

static NSString *const kScheme = @"rstpd-md";
static NSString *const kFileHost = @"file";
static const unsigned long long kMaxImageBytes = 64ull * 1024 * 1024;
static NSString *g_viewerFrame = nil;

// Replaces the document in place so that edits keep the scroll position. Images already
// on the page are reused, which avoids flicker while typing.
static NSString *const kUpdateScript =
    @"const root = document.getElementById('rstpd-document');"
     "const x = document.body.scrollLeft, y = document.body.scrollTop;"
     "const template = document.createElement('template');"
     "template.innerHTML = html;"
     "const page = template.content;"
     "page.querySelectorAll('script,style,link,meta,base,title,iframe,frame,object,embed,"
     "source,audio,video').forEach(e => e.remove());"
     "const old = new Map();"
     "root.querySelectorAll('img').forEach(e => old.set(e.outerHTML, e));"
     "page.querySelectorAll('img').forEach(e => {"
     "  e.removeAttribute('srcset');"
     "  let url = null;"
     "  try { url = new URL(e.getAttribute('src') || '', document.baseURI); } catch (_) {}"
     "  if (url && (url.protocol === 'data:' ||"
     "      (url.protocol === 'rstpd-md:' && url.host === 'file'))) {"
     "    const same = old.get(e.outerHTML);"
     "    if (same) { old.delete(e.outerHTML); e.replaceWith(same); }"
     "    return;"
     "  }"
     "  const label = document.createElement('span');"
     "  label.className = 'rstpd-blocked-image';"
     "  label.textContent = e.getAttribute('alt') || 'image';"
     "  label.title = 'Image not loaded: ' + (e.getAttribute('src') || '');"
     "  e.replaceWith(label);"
     "});"
     "root.replaceChildren(page);"
     "document.body.scrollTo(x, y);"
     // Keyboard scrolling starts from the focused element.
     "if (document.activeElement === document.body) root.focus({preventScroll: true});";

@interface RstpdMarkdownImages : NSObject <WKURLSchemeHandler>
@property(nonatomic, strong) NSHashTable<id<WKURLSchemeTask>> *active;
@end

@implementation RstpdMarkdownImages
- (instancetype)init {
    if ((self = [super init])) {
        _active = [NSHashTable hashTableWithOptions:NSPointerFunctionsObjectPointerPersonality];
    }
    return self;
}

static NSData *rstpd_markdown_image(NSURL *url, NSString **mime) {
    if (![url.host isEqualToString:kFileHost] || url.path.length == 0) {
        return nil;
    }
    UTType *type = [UTType typeWithFilenameExtension:url.path.pathExtension];
    if (type == nil || ![type conformsToType:UTTypeImage] || type.preferredMIMEType == nil) {
        return nil;
    }
    NSURL *file = [NSURL fileURLWithPath:url.path].URLByResolvingSymlinksInPath;
    NSDictionary<NSFileAttributeKey, id> *attributes =
        [NSFileManager.defaultManager attributesOfItemAtPath:file.path error:nil];
    if (![attributes.fileType isEqualToString:NSFileTypeRegular] ||
        attributes.fileSize > kMaxImageBytes) {
        return nil;
    }
    *mime = type.preferredMIMEType;
    return [NSData dataWithContentsOfURL:file];
}

- (void)webView:(WKWebView *)webView startURLSchemeTask:(id<WKURLSchemeTask>)task {
    [self.active addObject:task];
    NSURL *url = task.request.URL;
    dispatch_async(dispatch_get_global_queue(QOS_CLASS_USER_INITIATED, 0), ^{
        NSString *mime = nil;
        NSData *data = rstpd_markdown_image(url, &mime);
        dispatch_async(dispatch_get_main_queue(), ^{
            // WebKit raises if a stopped task receives anything.
            if (![self.active containsObject:task]) {
                return;
            }
            [self.active removeObject:task];
            if (data == nil) {
                [task didFailWithError:[NSError errorWithDomain:NSURLErrorDomain
                                                           code:NSURLErrorResourceUnavailable
                                                       userInfo:nil]];
                return;
            }
            [task didReceiveResponse:[[NSURLResponse alloc] initWithURL:url
                                                               MIMEType:mime
                                                  expectedContentLength:(NSInteger)data.length
                                                       textEncodingName:nil]];
            [task didReceiveData:data];
            [task didFinish];
        });
    });
}

- (void)webView:(WKWebView *)webView stopURLSchemeTask:(id<WKURLSchemeTask>)task {
    [self.active removeObject:task];
}
@end

@interface RstpdMarkdownWindow : NSWindow
@property(nonatomic, weak) WKWebView *webView;
@end

@implementation RstpdMarkdownWindow
- (BOOL)performKeyEquivalent:(NSEvent *)event {
    NSEventModifierFlags flags =
        event.modifierFlags & (NSEventModifierFlagCommand | NSEventModifierFlagControl |
                               NSEventModifierFlagOption);
    if (flags == NSEventModifierFlagCommand) {
        NSString *key = event.charactersIgnoringModifiers;
        if ([key isEqualToString:@"+"] || [key isEqualToString:@"="]) {
            self.webView.pageZoom = MIN(self.webView.pageZoom * 1.1, 4.0);
            return YES;
        }
        if ([key isEqualToString:@"-"]) {
            self.webView.pageZoom = MAX(self.webView.pageZoom / 1.1, 0.4);
            return YES;
        }
    }
    return [super performKeyEquivalent:event];
}
@end

@interface RstpdMarkdownViewer
    : NSObject <NSWindowDelegate, WKNavigationDelegate, WKUIDelegate>
@property(nonatomic, strong) RstpdMarkdownWindow *window;
@property(nonatomic, strong) WKWebView *webView;
@property(nonatomic, copy) NSString *shell;
@property(nonatomic, copy) NSString *body;
@property(nonatomic, strong) NSURL *base;
@property(nonatomic, assign) BOOL ready;
@property(nonatomic, assign) BOOL closed;
@property(nonatomic, assign) RstpdStrFn onOpen;
@property(nonatomic, assign) void *userData;
@end

@implementation RstpdMarkdownViewer
- (void)loadShell {
    self.ready = NO;
    [self.webView loadHTMLString:self.shell baseURL:self.base];
}

- (void)applyBody {
    if (!self.ready || self.body == nil) {
        return;
    }
    [self.webView callAsyncJavaScript:kUpdateScript
                            arguments:@{@"html" : self.body}
                              inFrame:nil
                       inContentWorld:WKContentWorld.defaultClientWorld
                    completionHandler:^(id result, NSError *error) {
                        if (error != nil) {
                            NSLog(@"rstpd: Markdown viewer update failed: %@", error);
                        }
                    }];
}

- (void)webView:(WKWebView *)webView didFinishNavigation:(WKNavigation *)navigation {
    self.ready = YES;
    [self applyBody];
}

- (void)webViewWebContentProcessDidTerminate:(WKWebView *)webView {
    [self loadShell];
}

- (void)webView:(WKWebView *)webView
    decidePolicyForNavigationAction:(WKNavigationAction *)action
                    decisionHandler:(void (^)(WKNavigationActionPolicy))decisionHandler {
    NSURL *url = action.request.URL;
    if (action.navigationType != WKNavigationTypeLinkActivated) {
        // Loading the page itself; reloads would replace it with nothing.
        BOOL allow = action.navigationType == WKNavigationTypeOther &&
                     action.targetFrame.mainFrame && [url isEqual:self.base];
        decisionHandler(allow ? WKNavigationActionPolicyAllow : WKNavigationActionPolicyCancel);
        return;
    }
    NSString *target = [url.absoluteString componentsSeparatedByString:@"#"].firstObject;
    if (url.fragment != nil && [target isEqualToString:self.base.absoluteString]) {
        decisionHandler(WKNavigationActionPolicyAllow);
        return;
    }
    decisionHandler(WKNavigationActionPolicyCancel);
    NSString *scheme = url.scheme.lowercaseString;
    if ([@[ @"http", @"https", @"mailto" ] containsObject:scheme]) {
        [NSWorkspace.sharedWorkspace openURL:url];
    } else if (url.isFileURL ||
               ([scheme isEqualToString:kScheme] && [url.host isEqualToString:kFileHost])) {
        if (self.onOpen != nullptr && url.path.length > 0) {
            self.onOpen(self.userData, url.path.fileSystemRepresentation);
        }
    }
}

- (BOOL)windowShouldClose:(NSWindow *)sender {
    g_viewerFrame = sender.stringWithSavedFrame;
    self.closed = YES;
    [sender orderOut:nil];
    return NO;
}
@end

static RstpdMarkdownViewer *rstpd_markdown_viewer(void *viewer) {
    return (__bridge RstpdMarkdownViewer *)viewer;
}

void *rstpd_markdown_viewer_new(const char *shell, RstpdStrFn on_open, void *user_data) {
    if (!rstpd_app_is_initialized() || ![NSThread isMainThread]) {
        return nullptr;
    }
    RstpdMarkdownViewer *viewer = [RstpdMarkdownViewer new];
    viewer.shell = @(shell);
    viewer.onOpen = on_open;
    viewer.userData = user_data;

    WKWebViewConfiguration *configuration = [WKWebViewConfiguration new];
    configuration.websiteDataStore = WKWebsiteDataStore.nonPersistentDataStore;
    configuration.defaultWebpagePreferences.allowsContentJavaScript = NO;
    configuration.preferences.javaScriptCanOpenWindowsAutomatically = NO;
    [configuration setURLSchemeHandler:[RstpdMarkdownImages new] forURLScheme:kScheme];
    NSRect frame = NSMakeRect(0, 0, 900, 800);
    WKWebView *webView = [[WKWebView alloc] initWithFrame:frame configuration:configuration];
    webView.navigationDelegate = viewer;
    webView.UIDelegate = viewer;
    webView.allowsMagnification = YES;
    webView.allowsLinkPreview = NO;
    webView.underPageBackgroundColor = NSColor.textBackgroundColor;
    viewer.webView = webView;

    RstpdMarkdownWindow *window = [[RstpdMarkdownWindow alloc]
        initWithContentRect:frame
                  styleMask:NSWindowStyleMaskTitled | NSWindowStyleMaskClosable |
                            NSWindowStyleMaskMiniaturizable | NSWindowStyleMaskResizable
                    backing:NSBackingStoreBuffered
                      defer:NO];
    window.minSize = NSMakeSize(360, 240);
    window.releasedWhenClosed = NO;
    window.tabbingMode = NSWindowTabbingModeDisallowed;
    window.backgroundColor = NSColor.textBackgroundColor;
    window.webView = webView;
    window.contentView = webView;
    [window makeFirstResponder:webView]; // So that keys scroll without a click first.
    window.delegate = viewer;
    if (g_viewerFrame != nil) {
        [window setFrameFromString:g_viewerFrame];
    } else {
        [window center];
    }
    viewer.window = window;
    return (__bridge_retained void *)viewer;
}

void rstpd_markdown_viewer_load(void *viewer, const char *path) {
    RstpdMarkdownViewer *value = rstpd_markdown_viewer(viewer);
    NSURLComponents *base = [NSURLComponents new];
    base.scheme = kScheme;
    // Unsaved documents have no folder, so their relative links resolve to nothing.
    base.host = path != nullptr ? kFileHost : @"untitled";
    base.path = path != nullptr ? (@(path) ?: @"/") : @"/";
    value.base = base.URL;
    value.body = nil;
    [value loadShell];
}

void rstpd_markdown_viewer_set_body(void *viewer, const char *html, size_t length) {
    RstpdMarkdownViewer *value = rstpd_markdown_viewer(viewer);
    value.body = [[NSString alloc] initWithBytes:html length:length encoding:NSUTF8StringEncoding];
    [value applyBody];
}

void rstpd_markdown_viewer_set_title(void *viewer, const char *title) {
    rstpd_markdown_viewer(viewer).window.title = @(title) ?: @"";
}

void *rstpd_markdown_viewer_window(void *viewer) {
    return (__bridge void *)rstpd_markdown_viewer(viewer).window;
}

bool rstpd_markdown_viewer_is_closed(void *viewer) {
    return rstpd_markdown_viewer(viewer).closed;
}

bool rstpd_markdown_viewer_is_key(void *viewer) {
    return rstpd_markdown_viewer(viewer).window.keyWindow;
}

void rstpd_markdown_viewer_perform(void *viewer, uint32_t action) {
    RstpdMarkdownViewer *value = rstpd_markdown_viewer(viewer);
    switch (action) {
        case RSTPD_VIEWER_COPY:
            [NSApp sendAction:@selector(copy:) to:value.webView from:nil];
            break;
        case RSTPD_VIEWER_SELECT_ALL:
            [NSApp sendAction:@selector(selectAll:) to:value.webView from:nil];
            break;
        case RSTPD_VIEWER_ZOOM_RESET:
            value.webView.pageZoom = 1.0;
            value.webView.magnification = 1.0;
            break;
        case RSTPD_VIEWER_CLOSE:
            [value.window performClose:nil];
            break;
    }
}

void rstpd_markdown_viewer_destroy(void *viewer) {
    if (viewer == nullptr) {
        return;
    }
    RstpdMarkdownViewer *value = (__bridge_transfer RstpdMarkdownViewer *)viewer;
    if (!value.closed) {
        g_viewerFrame = value.window.stringWithSavedFrame;
    }
    value.onOpen = nullptr;
    value.userData = nullptr;
    value.webView.navigationDelegate = nil;
    value.webView.UIDelegate = nil;
    [value.webView stopLoading];
    value.window.delegate = nil;
    [value.window orderOut:nil];
}

void rstpd_test_markdown_viewer_page_down(void *viewer) {
    RstpdMarkdownViewer *value = rstpd_markdown_viewer(viewer);
    NSString *key = [NSString stringWithFormat:@"%C", (unichar)NSPageDownFunctionKey];
    for (NSNumber *type in @[ @(NSEventTypeKeyDown), @(NSEventTypeKeyUp) ]) {
        [value.window sendEvent:[NSEvent keyEventWithType:(NSEventType)type.unsignedIntegerValue
                                                 location:NSZeroPoint
                                            modifierFlags:NSEventModifierFlagFunction
                                                timestamp:NSProcessInfo.processInfo.systemUptime
                                             windowNumber:value.window.windowNumber
                                                  context:nil
                                               characters:key
                              charactersIgnoringModifiers:key
                                                isARepeat:NO
                                                  keyCode:121]];
    }
}

char *rstpd_test_markdown_viewer_eval(void *viewer, const char *script) {
    RstpdMarkdownViewer *value = rstpd_markdown_viewer(viewer);
    __block BOOL done = NO;
    __block NSString *text = nil;
    [value.webView evaluateJavaScript:@(script)
                              inFrame:nil
                       inContentWorld:WKContentWorld.defaultClientWorld
                    completionHandler:^(id result, NSError *error) {
                        text = error != nil ? error.description : [result description];
                        done = YES;
                    }];
    NSDate *deadline = [NSDate dateWithTimeIntervalSinceNow:10];
    while (!done && deadline.timeIntervalSinceNow > 0) {
        [NSRunLoop.mainRunLoop runMode:NSDefaultRunLoopMode
                            beforeDate:[NSDate dateWithTimeIntervalSinceNow:0.01]];
    }
    return strdup((text ?: @"").UTF8String);
}
