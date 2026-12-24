// Names of entries in the store of the network's state. The store itself is
// empty and does not change.
#import <Foundation/Foundation.h>
const CFStringRef kSCDynamicStoreDomainState = CFSTR("State:");
const CFStringRef kSCDynamicStoreDomainSetup = CFSTR("Setup:");
const CFStringRef kSCCompAnyRegex = CFSTR("[^/]+");
const CFStringRef kSCEntNetDNS = CFSTR("DNS");
const CFStringRef kSCEntNetIPv4 = CFSTR("IPv4");
const CFStringRef kSCEntNetIPv6 = CFSTR("IPv6");

CFStringRef SCDynamicStoreKeyCreateNetworkGlobalEntity(CFAllocatorRef a, CFStringRef domain, CFStringRef what) { return CFStringCreateWithFormat(a, NULL, CFSTR("%@/Network/Global/%@"), domain, what); }
CFStringRef SCDynamicStoreKeyCreateNetworkInterfaceEntity(CFAllocatorRef a, CFStringRef domain, CFStringRef name, CFStringRef what) {
  return what ? CFStringCreateWithFormat(a, NULL, CFSTR("%@/Network/Interface/%@/%@"), domain, name, what) : CFStringCreateWithFormat(a, NULL, CFSTR("%@/Network/Interface/%@"), domain, name);
}
CFStringRef SCDynamicStoreKeyCreateNetworkServiceEntity(CFAllocatorRef a, CFStringRef domain, CFStringRef name, CFStringRef what) {
  return what ? CFStringCreateWithFormat(a, NULL, CFSTR("%@/Network/Service/%@/%@"), domain, name, what) : CFStringCreateWithFormat(a, NULL, CFSTR("%@/Network/Service/%@"), domain, name);
}
CFStringRef SCDynamicStoreKeyCreateProxies(CFAllocatorRef a) { return SCDynamicStoreKeyCreateNetworkGlobalEntity(a, kSCDynamicStoreDomainState, CFSTR("Proxies")); }
Boolean SCDynamicStoreSetNotificationKeys(CFTypeRef s, CFArrayRef keys, CFArrayRef patterns) { return s != NULL; }
static void nothing(void *info) {}
CFRunLoopSourceRef SCDynamicStoreCreateRunLoopSource(CFAllocatorRef a, CFTypeRef s, CFIndex order) { CFRunLoopSourceContext c = {.perform = nothing}; return CFRunLoopSourceCreate(a, order, &c); }
int SCError(void) { return 0; }
