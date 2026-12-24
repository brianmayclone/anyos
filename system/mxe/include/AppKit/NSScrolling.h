/* Part of the macOS interface that MXE provides. Written from the public
   documentation. */
#pragma once
#import <AppKit/NSLayouts.h>
@interface NSView (NSScrolling)
- (BOOL)scrollRectToVisible:(NSRect)r;
- (void)scrollPoint:(NSPoint)p;
@end
@interface NSClipView (NSScrolling)
- (NSRect)constrainBoundsRect:(NSRect)r;
@end
@interface NSScrollView (NSScrollerLook)
@property NSInteger scrollerKnobStyle;
- (void)reflectScrolledClipView:(nonnull NSClipView *)c;
@end
