// Questions of programs without windows of their own (CFUserNotification), shown as an alert of AppKit.
#import <Foundation/Foundation.h>
#include <dlfcn.h>
#include <pthread.h>
@interface NSObject (MXEAlert) - (void)setMessageText:(NSString *)s; - (void)setInformativeText:(NSString *)s; - (void)setAlertStyle:(NSUInteger)s; - (id)addButtonWithTitle:(NSString *)s; - (NSInteger)runModal; + (id)sharedApplication; @end

SInt32 CFUserNotificationDisplayAlert(CFTimeInterval timeout, CFOptionFlags flags, CFURLRef icon, CFURLRef sound, CFURLRef names, CFStringRef header, CFStringRef message, CFStringRef first, CFStringRef second, CFStringRef third, CFOptionFlags *answer) {
    if (answer) *answer = 3; // cancelled
    if (!header || !pthread_main_np()) return -1;
    if (!NSClassFromString(@"NSAlert")) dlopen("/System/Library/Frameworks/AppKit.framework/AppKit", RTLD_LAZY);
    Class kind = NSClassFromString(@"NSAlert");
    if (!kind) return -1;
    @autoreleasepool {
        [NSClassFromString(@"NSApplication") sharedApplication];
        id alert = [[[kind alloc] init] autorelease];
        const NSUInteger level = flags & 3;
        [alert setAlertStyle:level == 0 ? 2 : level == 2 ? 0 : 1];
        [alert setMessageText:(NSString *)header];
        if (message) [alert setInformativeText:(NSString *)message];
        [alert addButtonWithTitle:first ? (NSString *)first : @"OK"];
        if (second) [alert addButtonWithTitle:(NSString *)second];
        if (third) [alert addButtonWithTitle:(NSString *)third];
        const NSInteger chosen = [alert runModal] - 1000;
        if (answer && chosen >= 0 && chosen < 3) *answer = chosen == 1 && !second ? 2 : (CFOptionFlags)chosen;
    }
    return 0;
}
