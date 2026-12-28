/* Part of the macOS interface that MXE provides. Written from the public
 * documentation. */
#pragma once
#import <AppKit/NSEvents.h>
#import <QuartzCore/QuartzCore.h>
NS_ASSUME_NONNULL_BEGIN
@interface NSView (NSDisplayLink)
- (CADisplayLink *)displayLinkWithTarget:(id)t selector:(SEL)s;
@end
@interface NSWindow (NSDisplayLink)
- (CADisplayLink *)displayLinkWithTarget:(id)t selector:(SEL)s;
@end
@interface NSScreen (NSDisplayLink)
- (CADisplayLink *)displayLinkWithTarget:(id)t selector:(SEL)s;
@end
NS_ASSUME_NONNULL_END
