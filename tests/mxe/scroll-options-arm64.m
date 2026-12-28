// Explicit probes for the ARM64 framework runner. No desktop input required.
#import <AppKit/AppKit.h>
#include <stdio.h>
#include <string.h>

// The selectors are exported but missing from the current MXE headers.
@interface NSScrollView (ProbeSizes)
+ (NSSize)contentSizeForFrameSize:(NSSize)s horizontalScrollerClass:(Class)h
    verticalScrollerClass:(Class)v borderType:(NSUInteger)b controlSize:(NSControlSize)c
    scrollerStyle:(NSScrollerStyle)t;
+ (NSSize)frameSizeForContentSize:(NSSize)s horizontalScrollerClass:(Class)h
    verticalScrollerClass:(Class)v borderType:(NSUInteger)b controlSize:(NSControlSize)c
    scrollerStyle:(NSScrollerStyle)t;
@end

@interface ProbeWheel : NSEvent
@property CGFloat dx, dy;
@property BOOL precise;
@end
@implementation ProbeWheel
- (NSEventType)type { return NSEventTypeScrollWheel; }
- (CGFloat)scrollingDeltaX { return _dx; }
- (CGFloat)scrollingDeltaY { return _dy; }
- (CGFloat)deltaX { return _dx; }
- (CGFloat)deltaY { return _dy; }
- (BOOL)hasPreciseScrollingDeltas { return _precise; }
@end

static BOOL wheel(void) {
    NSClipView *clip = [[NSClipView alloc] initWithFrame:NSMakeRect(0, 0, 160, 100)];
    clip.documentView = [[NSView alloc] initWithFrame:NSMakeRect(0, 0, 640, 400)];
    [clip scrollToPoint:NSMakePoint(200, 150)];
    NSPoint start = clip.bounds.origin;
    if (start.x != 200 || start.y != 150) return NO;
    ProbeWheel *event = [ProbeWheel new];
    event.dx = -1;
    [clip scrollWheel:event];
    NSPoint right = clip.bounds.origin;
    event.dx = 1;
    [clip scrollWheel:event];
    NSPoint back = clip.bounds.origin;
    event.dx = 0;
    event.dy = 1;
    [clip scrollWheel:event];
    NSPoint vertical = clip.bounds.origin;
    fprintf(stderr, "wheel start (%.1f,%.1f), right (%.1f,%.1f), back (%.1f,%.1f), vertical (%.1f,%.1f)\n",
            start.x, start.y, right.x, right.y, back.x, back.y, vertical.x, vertical.y);
    event.precise = YES;
    event.dx = -3;
    event.dy = 2;
    [clip scrollWheel:event];
    NSPoint diagonal = clip.bounds.origin;
    if (diagonal.x != vertical.x + 3 || diagonal.y != vertical.y + 2) return NO;
    event.dx = -1000;
    event.dy = 0;
    [clip scrollWheel:event];
    if (clip.bounds.origin.x != 480 || clip.bounds.origin.y != diagonal.y) return NO;
    return right.x > start.x && right.y == start.y && NSEqualPoints(back, start) &&
        vertical.x == back.x && vertical.y != back.y;
}

static BOOL sizes(void) {
    NSSize frame = NSMakeSize(320, 200);
    BOOL passed = YES;
    for (NSScrollerStyle style = NSScrollerStyleLegacy; style <= NSScrollerStyleOverlay; ++style) {
        CGFloat width = [NSScroller scrollerWidthForControlSize:NSControlSizeRegular scrollerStyle:style];
        if (style == NSScrollerStyleLegacy && width <= 0) return NO;
        CGFloat inset = style == NSScrollerStyleLegacy ? width : 0;
        for (int mask = 0; mask < 4; ++mask) {
            Class h = mask & 1 ? NSScroller.class : Nil;
            Class v = mask & 2 ? NSScroller.class : Nil;
            NSSize expected = NSMakeSize(frame.width - (v ? inset : 0), frame.height - (h ? inset : 0));
            NSSize content = [NSScrollView contentSizeForFrameSize:frame horizontalScrollerClass:h
                verticalScrollerClass:v borderType:0 controlSize:NSControlSizeRegular scrollerStyle:style];
            // Use independently computed content to catch matching errors in both directions.
            NSSize outer = [NSScrollView frameSizeForContentSize:expected horizontalScrollerClass:h
                verticalScrollerClass:v borderType:0 controlSize:NSControlSizeRegular scrollerStyle:style];
            if (!NSEqualSizes(content, expected) || !NSEqualSizes(outer, frame)) {
                fprintf(stderr, "style %ld mask %d content %.1fx%.1f expected %.1fx%.1f; frame %.1fx%.1f expected 320x200\n",
                        (long)style, mask, content.width, content.height, expected.width, expected.height,
                        outer.width, outer.height);
                passed = NO;
            }
        }
    }
    return passed;
}

int main(int argc, char **argv) {
    @autoreleasepool {
        if (argc != 2) return 2;
        [NSApplication sharedApplication];
        if (!strcmp(argv[1], "scroll-wheel")) {
            if (!wheel()) return 135;
        } else if (!strcmp(argv[1], "scroll-sizes")) {
            if (!sizes()) return 136;
        } else return 2;
        printf("PASS %s\n", argv[1]);
        return 0;
    }
}
