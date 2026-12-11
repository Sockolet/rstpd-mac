#ifndef RSTPD_COCOA_COMPAT_H
#define RSTPD_COCOA_COMPAT_H

#import <Cocoa/Cocoa.h>

// Scintilla 5.6.6's InfoBar sets NSView.clipsToBounds, which became a public
// AppKit property in macOS 14. rstpd does not use InfoBar, but the vendored
// source is compiled with a macOS 12 deployment target. Declare the selector so
// older SDKs can compile it; the real property is used when the SDK has it.
#if MAC_OS_X_VERSION_MAX_ALLOWED < 140000
@interface NSView (RstpdLegacyClipsToBounds)
@property BOOL clipsToBounds;
@end
#endif

#endif
