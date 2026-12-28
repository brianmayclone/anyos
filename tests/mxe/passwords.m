// Tells which password an application with a window finds, and keeps or forgets
// one: `passwords [keep TEXT [ACCOUNT] | look ACCOUNT | forget]`. For tests/compat/mxe_passwords.py.
#import <AppKit/AppKit.h>
#include <stdio.h>
extern const CFStringRef kSecClass, kSecClassGenericPassword, kSecAttrService, kSecAttrAccount, kSecValueData, kSecReturnData, kSecReturnAttributes;
OSStatus SecItemAdd(CFDictionaryRef, CFTypeRef *);
OSStatus SecItemCopyMatching(CFDictionaryRef, CFTypeRef *);
OSStatus SecItemUpdate(CFDictionaryRef, CFDictionaryRef);
OSStatus SecItemDelete(CFDictionaryRef);
#define SEEN "/Users/Shared/passwords.txt"

static NSMutableDictionary *place(void) {
    NSArray<NSString *> *a = NSProcessInfo.processInfo.arguments;
    NSString *who = a.count > 3 ? a[3] : a.count > 2 && [a[1] isEqual:@"look"] ? a[2] : @"me";
    return [@{(__bridge id)kSecClass: (__bridge id)kSecClassGenericPassword, (__bridge id)kSecAttrService: @"mail", (__bridge id)kSecAttrAccount: who} mutableCopy];
}
static void look(void) {
    NSMutableDictionary *q = place(); q[(__bridge id)kSecReturnData] = @YES; q[(__bridge id)kSecReturnAttributes] = @YES;
    CFTypeRef found = NULL; OSStatus status = SecItemCopyMatching((__bridge CFDictionaryRef)q, &found);
    NSDictionary *d = CFBridgingRelease(found);
    NSString *text = d ? [[NSString alloc] initWithData:d[(__bridge id)kSecValueData] encoding:NSUTF8StringEncoding] : @"none";
    // Four attributes: kind, service, account and the password. Nothing of ours.
    NSString *line = [NSString stringWithFormat:@"PASSWORD %@ status %d attributes %d.\n", text, (int)status, (int)d.count];
    fputs(line.UTF8String, stdout); fflush(stdout); [line writeToFile:@SEEN atomically:NO encoding:NSUTF8StringEncoding error:NULL];
}
static OSStatus change(NSArray<NSString *> *a) {
    if (a.count > 2 && [a[1] isEqual:@"keep"]) {
        NSDictionary *new = @{(__bridge id)kSecValueData: [a[2] dataUsingEncoding:NSUTF8StringEncoding]};
        OSStatus s = SecItemUpdate((__bridge CFDictionaryRef)place(), (__bridge CFDictionaryRef)new);
        if (s != -25300) return s;
        NSMutableDictionary *d = place(); [d addEntriesFromDictionary:new]; return SecItemAdd((__bridge CFDictionaryRef)d, NULL);
    }
    return a.count > 1 && [a[1] isEqual:@"forget"] ? SecItemDelete((__bridge CFDictionaryRef)place()) : 0;
}

@interface Asks : NSObject <NSApplicationDelegate> @end
@implementation Asks
- (void)applicationDidFinishLaunching:(NSNotification *)n {
    OSStatus s = change(NSProcessInfo.processInfo.arguments); if (s) printf("CHANGE %d\n", (int)s);
    look(); [NSApp terminate:nil];
}
@end
int main(void) { @autoreleasepool { [NSApplication sharedApplication]; static Asks *a; a = [Asks new]; NSApp.delegate = a; [NSApp run]; } }
