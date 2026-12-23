// The state of the network. Whether an address can be reached shows only the
// attempt, so every one counts as reachable.
#import <Foundation/Foundation.h>
typedef void (*Changed)(CFTypeRef target, UInt32 flags, void *info);
CFTypeRef SCNetworkReachabilityCreateWithName(CFAllocatorRef a, const char *n) { return n ? CFStringCreateWithCString(a, n, kCFStringEncodingUTF8) : NULL; }
CFTypeRef SCNetworkReachabilityCreateWithAddress(CFAllocatorRef a, const void *s) { return s ? CFStringCreateWithCString(a, "address", kCFStringEncodingUTF8) : NULL; }
Boolean SCNetworkReachabilityGetFlags(CFTypeRef t, UInt32 *f) { if (f) *f = 2; return true; }
Boolean SCNetworkReachabilitySetCallback(CFTypeRef t, Changed c, void *x) { return true; }
Boolean SCNetworkReachabilityScheduleWithRunLoop(CFTypeRef t, CFRunLoopRef l, CFStringRef m) { return true; }
Boolean SCNetworkReachabilityUnscheduleFromRunLoop(CFTypeRef t, CFRunLoopRef l, CFStringRef m) { return true; }
CFDictionaryRef SCDynamicStoreCopyProxies(CFTypeRef s) { return CFDictionaryCreate(NULL, NULL, NULL, 0, &kCFTypeDictionaryKeyCallBacks, &kCFTypeDictionaryValueCallBacks); }
