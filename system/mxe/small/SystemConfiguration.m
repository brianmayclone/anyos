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
// Keys of the proxies. anyOS has none, so the dictionary above stays empty.
const CFStringRef kSCPropNetProxiesExceptionsList = CFSTR("ExceptionsList");
const CFStringRef kSCPropNetProxiesExcludeSimpleHostnames = CFSTR("ExcludeSimpleHostnames");
const CFStringRef kSCPropNetProxiesFTPEnable = CFSTR("FTPEnable");
const CFStringRef kSCPropNetProxiesFTPPort = CFSTR("FTPPort");
const CFStringRef kSCPropNetProxiesFTPProxy = CFSTR("FTPProxy");
const CFStringRef kSCPropNetProxiesHTTPEnable = CFSTR("HTTPEnable");
const CFStringRef kSCPropNetProxiesHTTPPort = CFSTR("HTTPPort");
const CFStringRef kSCPropNetProxiesHTTPProxy = CFSTR("HTTPProxy");
const CFStringRef kSCPropNetProxiesHTTPSEnable = CFSTR("HTTPSEnable");
const CFStringRef kSCPropNetProxiesHTTPSPort = CFSTR("HTTPSPort");
const CFStringRef kSCPropNetProxiesHTTPSProxy = CFSTR("HTTPSProxy");
const CFStringRef kSCPropNetProxiesProxyAutoConfigEnable = CFSTR("ProxyAutoConfigEnable");
const CFStringRef kSCPropNetProxiesProxyAutoConfigURLString = CFSTR("ProxyAutoConfigURLString");
const CFStringRef kSCPropNetProxiesSOCKSEnable = CFSTR("SOCKSEnable");
const CFStringRef kSCPropNetProxiesSOCKSPort = CFSTR("SOCKSPort");
const CFStringRef kSCPropNetProxiesSOCKSProxy = CFSTR("SOCKSProxy");
CFTypeRef SCNetworkReachabilityCreateWithAddressPair(CFAllocatorRef a, const void *s, const void *t) { return SCNetworkReachabilityCreateWithAddress(a, t); }
Boolean SCNetworkReachabilitySetDispatchQueue(CFTypeRef t, void *q) { return true; }
// The store with the state of the system has no entries here.
CFTypeRef SCDynamicStoreCreate(CFAllocatorRef a, CFStringRef n, void *call, void *x) { return CFDictionaryCreateMutable(a, 0, NULL, NULL); } CFTypeRef SCDynamicStoreCopyValue(CFTypeRef s, CFStringRef k) { return NULL; }
CFStringRef SCDynamicStoreCopyComputerName(CFTypeRef s, CFStringEncoding *e) { if (e) *e = kCFStringEncodingUTF8; return (CFStringRef)[[[NSProcessInfo processInfo] hostName] copy]; } CFStringRef SCDynamicStoreCopyLocalHostName(CFTypeRef s) { return SCDynamicStoreCopyComputerName(s, NULL); }
const CFStringRef kSCPropNetProxiesGopherEnable = CFSTR("GopherEnable"), kSCPropNetProxiesGopherPort = CFSTR("GopherPort"), kSCPropNetProxiesGopherProxy = CFSTR("GopherProxy");
const CFStringRef kSCPropNetProxiesFTPPassive = CFSTR("FTPPassive");
const CFStringRef kSCDynamicStorePropNetPrimaryInterface = CFSTR("PrimaryInterface"), kSCEntNetInterface = CFSTR("Interface"), kSCPropNetProxiesProxyAutoDiscoveryEnable = CFSTR("ProxyAutoDiscoveryEnable");
const char *SCErrorString(int e) { return e ? "Failed!" : "Success!"; }
