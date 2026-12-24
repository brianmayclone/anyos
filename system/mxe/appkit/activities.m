// What a window or view says the user is doing. anyOS does not hand it to
// other devices, so a program only gets back what it has set.
#import "kit.h"
#import <AppKit/NSActivities.h>
#import <objc/runtime.h>

@implementation NSResponder (NSUserActivity)
- (NSUserActivity *)userActivity { return objc_getAssociatedObject(self, @selector(userActivity)); }
- (void)setUserActivity:(NSUserActivity *)a { objc_setAssociatedObject(self, @selector(userActivity), a, OBJC_ASSOCIATION_RETAIN); }
- (void)updateUserActivityState:(NSUserActivity *)a { }
@end
