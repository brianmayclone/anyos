// Errors on their way to the user: each responder may change one, the
// application shows it, and its object may try to repair the cause.
#import "view.h"
#include <objc/message.h>

@interface NSObject (NSErrorRecovery)
- (NSError *)application:(NSApplication *)a willPresentError:(NSError *)e;
- (BOOL)attemptRecoveryFromError:(NSError *)e optionIndex:(NSUInteger)i;
- (void)attemptRecoveryFromError:(NSError *)e optionIndex:(NSUInteger)i delegate:(id)d didRecoverSelector:(SEL)s contextInfo:(void *)x;
@end
typedef void (*Recovered)(id, SEL, BOOL, void *);

enum { USER_CANCELLED = 3072 }; // NSUserCancelledError
static BOOL cancelled(NSError *e) { return !e || ([[e domain] isEqual:NSCocoaErrorDomain] && [e code] == USER_CANCELLED); }
static NSAlert *alert_for(NSError *e) {
    NSAlert *a = [NSAlert alertWithError:e];
    for (NSString *title in [e localizedRecoveryOptions]) [a addButtonWithTitle:title];
    return a;
}
static NSUInteger option(NSModalResponse r) { return r >= NSAlertFirstButtonReturn ? (NSUInteger)(r - NSAlertFirstButtonReturn) : 0; }

@implementation NSResponder (NSErrors)
- (NSError *)willPresentError:(NSError *)e { return e; }
- (BOOL)presentError:(NSError *)e {
    NSResponder *next = [self nextResponder];
    return [next ? next : NSApp presentError:[self willPresentError:e]];
}
- (void)presentError:(NSError *)e modalForWindow:(NSWindow *)w delegate:(id)d didPresentSelector:(SEL)s contextInfo:(void *)x {
    NSResponder *next = [self nextResponder];
    [next ? next : NSApp presentError:[self willPresentError:e] modalForWindow:w delegate:d didPresentSelector:s contextInfo:x];
}
@end

@implementation NSApplication (NSErrors)
- (NSError *)willPresentError:(NSError *)e {
    id d = [self delegate];
    return [d respondsToSelector:@selector(application:willPresentError:)] ? [d application:self willPresentError:e] : e;
}
- (BOOL)presentError:(NSError *)e {
    e = [self willPresentError:e];
    if (cancelled(e)) return NO;
    const NSModalResponse r = [alert_for(e) runModal];
    id helper = [e recoveryAttempter];
    return [helper respondsToSelector:@selector(attemptRecoveryFromError:optionIndex:)] && [helper attemptRecoveryFromError:e optionIndex:option(r)];
}
- (void)presentError:(NSError *)e modalForWindow:(NSWindow *)w delegate:(id)d didPresentSelector:(SEL)s contextInfo:(void *)x {
    e = [self willPresentError:e];
    if (cancelled(e)) { if (s) ((Recovered)objc_msgSend)(d, s, NO, x); return; }
    [alert_for(e) beginSheetModalForWindow:w completionHandler:^(NSModalResponse r) {
        id helper = [e recoveryAttempter];
        if ([helper respondsToSelector:@selector(attemptRecoveryFromError:optionIndex:delegate:didRecoverSelector:contextInfo:)])
            [helper attemptRecoveryFromError:e optionIndex:option(r) delegate:d didRecoverSelector:s contextInfo:x];
        else if (s) ((Recovered)objc_msgSend)(d, s, NO, x);
    }];
}
@end
