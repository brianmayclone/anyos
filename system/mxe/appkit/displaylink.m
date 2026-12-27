// Calls for each picture of the screen on which a view, a window or a screen is.
// There is one screen, so all are alike.
#import "kit.h"

@implementation NSView (MXEDisplayLink) - (CADisplayLink *)displayLinkWithTarget:(id)t selector:(SEL)s { return [CADisplayLink displayLinkWithTarget:t selector:s]; } @end
@implementation NSWindow (MXEDisplayLink) - (CADisplayLink *)displayLinkWithTarget:(id)t selector:(SEL)s { return [CADisplayLink displayLinkWithTarget:t selector:s]; } @end
@implementation NSScreen (MXEDisplayLink)
- (CADisplayLink *)displayLinkWithTarget:(id)t selector:(SEL)s { return [CADisplayLink displayLinkWithTarget:t selector:s]; }
@end
