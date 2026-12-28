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
@property BOOL allowsMagnification;
@property CGFloat magnification, minMagnification, maxMagnification;
- (void)setMagnification:(CGFloat)value centeredAtPoint:(NSPoint)point;
- (void)magnifyToFitRect:(NSRect)rect;
- (void)reflectScrolledClipView:(nonnull NSClipView *)c;
@end
