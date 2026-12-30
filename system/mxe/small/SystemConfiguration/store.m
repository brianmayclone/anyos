// Names of entries in the store of the network's state. The store itself is
// empty and does not change.
#import <Foundation/Foundation.h>
#import <SystemConfiguration/SystemConfiguration.h>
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
const CFStringRef kSCDynamicStoreUseSessionKeys = CFSTR("UseSessionKeys");

// A session owns its callback context even when there are no changes to report.
// The session-keys option concerns writes. This store has no writable keys.
@interface MXEStoreSession : NSObject {
@public
  SCDynamicStoreContext context;
  SCDynamicStoreCallBack callback;
}
@end
@implementation MXEStoreSession
- (void)dealloc {
  if (context.release) context.release(context.info);
  [super dealloc];
}
@end

SCDynamicStoreRef SCDynamicStoreCreateWithOptions(CFAllocatorRef a, CFStringRef name, CFDictionaryRef options,
                                                  SCDynamicStoreCallBack call, SCDynamicStoreContext *x) {
  if (!name || (x && x->version != 0)) return NULL;
  MXEStoreSession *s = [MXEStoreSession new];
  if (!s) return NULL;
  s->callback = call;
  if (x) {
    s->context = *x;
    if (x->retain) s->context.info = (void *)x->retain(x->info);
  }
  return (SCDynamicStoreRef)s;
}
SCDynamicStoreRef SCDynamicStoreCreate(CFAllocatorRef a, CFStringRef name, SCDynamicStoreCallBack call, SCDynamicStoreContext *x) {
  return SCDynamicStoreCreateWithOptions(a, name, NULL, call, x);
}
CFPropertyListRef SCDynamicStoreCopyValue(SCDynamicStoreRef s, CFStringRef key) { return NULL; }
Boolean SCDynamicStoreSetNotificationKeys(SCDynamicStoreRef s, CFArrayRef keys, CFArrayRef patterns) { return s != NULL; }
static void nothing(void *info) {}
CFRunLoopSourceRef SCDynamicStoreCreateRunLoopSource(CFAllocatorRef a, SCDynamicStoreRef s, CFIndex order) {
  if (!s) return NULL;
  CFRunLoopSourceContext c = {.info = (void *)s, .retain = CFRetain, .release = CFRelease, .perform = nothing};
  return CFRunLoopSourceCreate(a, order, &c);
}
int SCError(void) { return 0; }
