#include <atomic>
#include <cstdint>
#include <cstring>

#include <Cocoa/Cocoa.h>
#include <objc/runtime.h>

#include "ILoader.h"
#include "Scintilla.h"
#include "ScintillaView.h"

struct RstpdNotification {
    uint32_t code;
    intptr_t position;
    int32_t ch;
    int32_t modification;
    int32_t updated;
    int32_t x;
    int32_t y;
    const char *text;
    size_t text_length;
};

typedef void (*RstpdNotifyFn)(void *user_data, const RstpdNotification *notification);
typedef void (*RstpdDropFn)(void *user_data);

static char rstpdObserverKey;
static std::atomic<int> rstpdLiveViews{0};

@interface RstpdScintillaObserver : NSObject <ScintillaNotificationProtocol>
@property(nonatomic, assign) RstpdNotifyFn callback;
@property(nonatomic, assign) void *userData;
@property(nonatomic, assign) RstpdDropFn dropData;
@property(nonatomic, assign) size_t textLimit;
@property(nonatomic, assign) BOOL destroyed;
- (void)clearCallback;
@end

@implementation RstpdScintillaObserver
- (void)notification:(SCNotification *)source {
    if (self.destroyed || self.callback == nullptr || source == nullptr) {
        return;
    }
    RstpdNotification destination = {
        source->nmhdr.code,
        source->position,
        source->ch,
        source->modificationType,
        source->updated,
        source->x,
        source->y,
        nullptr,
        0,
    };
    if (source->nmhdr.code == SCN_URIDROPPED && source->text != nullptr) {
        // ReceivedDrop appends a NUL; SCN_URIDROPPED does not populate a length.
        destination.text = source->text;
        destination.text_length = strnlen(source->text, self.textLimit);
    }
    self.callback(self.userData, &destination);
}

- (void)clearCallback {
    if (self.dropData != nullptr && self.userData != nullptr) {
        self.dropData(self.userData);
    }
    self.callback = nullptr;
    self.userData = nullptr;
    self.dropData = nullptr;
}

- (void)dealloc {
    [self clearCallback];
}
@end

extern "C" bool rstpd_is_main_thread(void) {
    return [NSThread isMainThread];
}

extern "C" void *rstpd_scintilla_new(void) {
    ScintillaView *view = [[ScintillaView alloc] initWithFrame:NSMakeRect(0, 0, 100, 100)];
    if (view == nil) {
        return nullptr;
    }
    RstpdScintillaObserver *observer = [RstpdScintillaObserver new];
    objc_setAssociatedObject(view, &rstpdObserverKey, observer, OBJC_ASSOCIATION_RETAIN_NONATOMIC);
    view.delegate = observer;
    rstpdLiveViews.fetch_add(1, std::memory_order_relaxed);
    return (__bridge_retained void *)view;
}

extern "C" void *rstpd_scintilla_retain(void *view) {
    if (view == nullptr) {
        return nullptr;
    }
    rstpdLiveViews.fetch_add(1, std::memory_order_relaxed);
    return (__bridge_retained void *)(__bridge ScintillaView *)view;
}

extern "C" void rstpd_scintilla_release(void *view) {
    if (view != nullptr) {
        rstpdLiveViews.fetch_sub(1, std::memory_order_relaxed);
        CFRelease(view);
    }
}

extern "C" int32_t rstpd_live_scintilla_count(void) {
    return rstpdLiveViews.load(std::memory_order_relaxed);
}

static RstpdScintillaObserver *rstpd_observer(void *view) {
    if (view == nullptr) {
        return nil;
    }
    return objc_getAssociatedObject((__bridge id)view, &rstpdObserverKey);
}

extern "C" void rstpd_scintilla_destroy(void *view) {
    if (view == nullptr) {
        return;
    }
    ScintillaView *scintilla = (__bridge ScintillaView *)view;
    RstpdScintillaObserver *observer = rstpd_observer(view);
    [observer clearCallback];
    observer.destroyed = YES;
    scintilla.delegate = nil;
    [scintilla removeFromSuperview];
    [[scintilla content] unregisterDraggedTypes];
    [scintilla unregisterDraggedTypes];
}

extern "C" intptr_t rstpd_scintilla_send_message(
    void *view, uint32_t message, uintptr_t w_param, intptr_t l_param) {
    if (view == nullptr) {
        return 0;
    }
    return [(__bridge ScintillaView *)view message:message wParam:w_param lParam:l_param];
}

extern "C" void rstpd_scintilla_set_notify(
    void *view, RstpdNotifyFn callback, void *user_data, RstpdDropFn drop_data,
    size_t text_limit) {
    RstpdScintillaObserver *observer = rstpd_observer(view);
    if (observer == nil) {
        return;
    }
    [observer clearCallback];
    observer.callback = callback;
    observer.userData = user_data;
    observer.dropData = drop_data;
    observer.textLimit = text_limit;
}

extern "C" void rstpd_scintilla_focus(void *view) {
    if (view == nullptr) {
        return;
    }
    ScintillaView *scintilla = (__bridge ScintillaView *)view;
    if (scintilla.window != nil) {
        [scintilla.window makeFirstResponder:[scintilla content]];
    }
}

extern "C" bool rstpd_scintilla_has_focus(void *view) {
    if (view == nullptr) {
        return false;
    }
    ScintillaView *scintilla = (__bridge ScintillaView *)view;
    NSResponder *responder = scintilla.window.firstResponder;
    return responder == scintilla || responder == [scintilla content];
}

extern "C" void rstpd_scintilla_set_drag_enabled(void *view, bool enabled) {
    if (view == nullptr) {
        return;
    }
    ScintillaView *scintilla = (__bridge ScintillaView *)view;
    if (enabled) {
        NSArray *types = @[ NSPasteboardTypeFileURL ];
        [scintilla registerForDraggedTypes:types];
        [[scintilla content] registerForDraggedTypes:types];
    } else {
        [[scintilla content] unregisterDraggedTypes];
        [scintilla unregisterDraggedTypes];
    }
}

extern "C" void rstpd_scintilla_set_can_focus(void *view, bool enabled) {
    if (view == nullptr) {
        return;
    }
    if (!enabled) {
        // The document map is read-only; a transparent hit view absorbs clicks and
        // forwards them as navigation instead of first-responder focus.
        ScintillaView *scintilla = (__bridge ScintillaView *)view;
        [scintilla message:SCI_SETREADONLY wParam:1 lParam:0];
    }
}

extern "C" void rstpd_document_release(void *document) {
    if (document != nullptr) {
        static_cast<Scintilla::IDocumentEditable *>(document)->Release();
    }
}

extern "C" void rstpd_test_emit_uri_notification(void *view, const char *text) {
    RstpdScintillaObserver *observer = rstpd_observer(view);
    if (observer == nil) {
        return;
    }
    SCNotification notification {};
    notification.nmhdr.code = SCN_URIDROPPED;
    notification.text = text;
    [observer notification:&notification];
}
