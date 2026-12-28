// Gestures of a touch pad, touches and the pressure of a finger. No such events
// come in, but programs replace these methods or call the one of `super`.
#import "kit.h"

@implementation NSResponder (MXETouches)
#define ON(name) - (void)name:(NSEvent *)e { [[self nextResponder] name:e]; }
ON(swipeWithEvent) ON(smartMagnifyWithEvent) ON(quickLookWithEvent) ON(pressureChangeWithEvent) ON(beginGestureWithEvent) ON(endGestureWithEvent)
ON(touchesBeganWithEvent) ON(touchesMovedWithEvent) ON(touchesEndedWithEvent) ON(touchesCancelledWithEvent) ON(tabletPoint) ON(tabletProximity) ON(changeModeWithEvent)
- (BOOL)wantsForwardedScrollEventsForAxis:(NSInteger)axis { return NO; }
- (BOOL)wantsScrollEventsForSwipeTrackingOnAxis:(NSInteger)axis { return NO; }
@end
