// The devices that programs see: the computer itself and, if Metal is on, its graphics device. All others stay hidden.
#import <Foundation/Foundation.h>
#include <dlfcn.h>
#include <mach/mach.h>
#include <pthread.h>
#include <sys/sysctl.h>
enum { NOT_FOUND = (int)0xe00002f0, BAD = (int)0xe00002c2, ROOT = 0x1001, COMPUTER, GRAPHICS, CARD, END, LISTS = 0x2000, MOST = 64 };
static const uint64_t FIRST = 0x100000000; // numbers of entries follow it, that of the graphics device is known to Metal.framework
// Programs for Intel processors look for a card on the PCI bus, with an accelerator below it. In Macs with Apple's processors there is only the accelerator.
#ifdef __aarch64__
enum { ON_PCI = 0 };
#define ACCELERATOR "AGXAccelerator"
#else
enum { ON_PCI = 1 };
#define ACCELERATOR "IOGraphicsAccelerator2"
#endif
static const struct { const char *name, *kinds[4]; } entries[] = {{"Root", {"IORegistryEntry"}}, {"anyOS", {"IOPlatformExpertDevice", "IOService", "IORegistryEntry"}}, {ON_PCI ? "Accelerator" : "sgx", {ACCELERATOR, "IOAccelerator", "IOService", "IORegistryEntry"}}, {"display", {"IOPCIDevice", "IOService", "IORegistryEntry"}}};

@protocol Named - (NSString *)name; - (uint64_t)mxeNumbers; @end
static uint32_t numbers[2]; // of the maker and of the card
static NSString *graphics(void) {
  static NSString *name; static dispatch_once_t once;
  dispatch_once(&once, ^{
    void *m = dlopen("/System/Library/Frameworks/Metal.framework/Metal", RTLD_LAZY); id (*device)(void) = m ? (id (*)(void))dlsym(m, "MTLCreateSystemDefaultDevice") : NULL;
    id<Named> d = device ? device() : nil; name = [[d name] copy]; uint64_t n = [d mxeNumbers]; numbers[0] = (uint32_t)n; numbers[1] = n >> 32; [(id)d release];
  });
  return name;
}
static bool exists(mach_port_t e) { return e == ROOT || e == COMPUTER || (e == GRAPHICS && graphics()) || (ON_PCI && e == CARD && graphics()); }
static NSData *number(uint32_t n) { return [NSData dataWithBytes:&n length:4]; }
static NSDictionary *properties(mach_port_t e) {
  if (!exists(e)) return nil;
  if (e == COMPUTER) {
    char model[64] = ""; size_t n = sizeof model - 1; sysctlbyname("hw.model", model, &n, NULL, 0); uint8_t id[16] = {0}; struct timespec wait = {0}; extern int gethostuuid(uint8_t *, const struct timespec *); gethostuuid(id, &wait);
    return @{@"model": [NSData dataWithBytes:model length:strlen(model) + 1], @"IOPlatformUUID": [[[[NSUUID alloc] initWithUUIDBytes:id] autorelease] UUIDString], @"IOClass": @"IOPlatformExpertDevice"};
  }
  if (e == CARD) { const char *model = [graphics() UTF8String]; return @{@"model": [NSData dataWithBytes:model length:strlen(model) + 1], @"IOName": @"display", @"vendor-id": number(numbers[0]), @"device-id": number(numbers[1]), @"class-code": number(0x30000), @"revision-id": number(0), @"pcidebug": @"1:0:0"}; }
  if (e == GRAPHICS && ON_PCI) return @{@"IOClass": @ACCELERATOR, @"MetalPluginName": @"Metal", @"PerformanceStatistics": @{@"Device Utilization %": @0, @"In use system memory": @0}};
  if (e == GRAPHICS) return @{@"model": graphics(), @"IOClass": @ACCELERATOR, @"gpu-core-count": @([[NSProcessInfo processInfo] processorCount]), @"vendor-id": [NSData dataWithBytes:"\x6b\x10\0" length:4], @"MetalPluginName": @"Metal", @"PerformanceStatistics": @{@"Device Utilization %": @0, @"In use system memory": @0}};
  return @{};
}
static bool is(mach_port_t e, const char *kind) { if (exists(e)) for (int i = 0; i < 4 && entries[e - ROOT].kinds[i]; i++) if (!strcmp(entries[e - ROOT].kinds[i], kind)) return true; return false; }

// What is looked for is a dictionary, as with macOS. It is used up by the search.
CFMutableDictionaryRef IOServiceMatching(const char *n) { NSMutableDictionary *d = [[NSMutableDictionary alloc] init]; if (n) [d setObject:@(n) forKey:@"IOProviderClass"]; return (CFMutableDictionaryRef)d; }
CFMutableDictionaryRef IOServiceNameMatching(const char *n) { NSMutableDictionary *d = [[NSMutableDictionary alloc] init]; if (n) [d setObject:@(n) forKey:@"IONameMatch"]; return (CFMutableDictionaryRef)d; }
CFMutableDictionaryRef IOBSDNameMatching(mach_port_t p, uint32_t o, const char *n) { NSMutableDictionary *d = [[NSMutableDictionary alloc] init]; if (n) [d setObject:@(n) forKey:@"BSD Name"]; return (CFMutableDictionaryRef)d; }
CFMutableDictionaryRef IORegistryEntryIDMatching(uint64_t id) { return (CFMutableDictionaryRef)[[NSMutableDictionary alloc] initWithObjectsAndKeys:@(id), @"IORegistryEntryID", nil]; }
static bool fits(mach_port_t e, NSDictionary *want) {
  if (![want count]) return false; NSDictionary *own = properties(e); if (!own) return false;
  for (NSString *k in want) {
    id v = [want objectForKey:k];
    if ([k isEqual:@"IOProviderClass"]) { if (!is(e, [v UTF8String])) return false; }
    else if ([k isEqual:@"IONameMatch"]) { if (![v isEqual:@(entries[e - ROOT].name)]) return false; }
    else if ([k isEqual:@"IORegistryEntryID"]) { if ([v unsignedLongLongValue] != FIRST + e) return false; }
    else if ([k isEqual:@"IOPropertyMatch"]) { for (NSString *x in v) if (![[own objectForKey:x] isEqual:[v objectForKey:x]]) return false; }
    else return false;
  }
  return true;
}

// A list is a number as well: the entries still to come.
static struct { bool used; int at, count; mach_port_t all[4]; } lists[MOST]; static pthread_mutex_t lock = PTHREAD_MUTEX_INITIALIZER;
static mach_port_t list(const mach_port_t *all, int n) {
  if (!n) return 0; mach_port_t found = 0; pthread_mutex_lock(&lock);
  for (int i = 0; i < MOST && !found; i++) if (!lists[i].used) { lists[i].used = true; lists[i].at = 0; lists[i].count = n; memcpy(lists[i].all, all, n * sizeof *all); found = LISTS + i; }
  pthread_mutex_unlock(&lock); return found;
}
static int search(NSDictionary *want, mach_port_t *all) { int n = 0; for (mach_port_t e = ROOT; e < END; e++) if (fits(e, want)) all[n++] = e; return n; }
static bool telling(void) { static int on = -1; if (on < 0) on = getenv("MXE_DEBUG") != NULL; return on; }
static void tell(const char *what, id a, mach_port_t e, BOOL found) { if (telling()) fprintf(stderr, "mxe: IOKit: %s %s%s%s: %s\n", what, a ? [[[a description] stringByReplacingOccurrencesOfString:@"\n" withString:@" "] UTF8String] : "", e ? " of " : "", e && exists(e) ? entries[e - ROOT].name : "", found ? "yes" : "no"); }
// With MXE_DEBUG all properties at once come in a dictionary that says what is taken from it.
@interface MXEAskedProperties : NSMutableDictionary { NSMutableDictionary *_all; mach_port_t _entry; } @end
@implementation MXEAskedProperties
- (id)initWith:(NSDictionary *)d of:(mach_port_t)e { if ((self = [super init])) { _all = [d mutableCopy]; _entry = e; } return self; }
- (void)dealloc { [_all release]; [super dealloc]; }
- (NSUInteger)count { return [_all count]; }
- (NSEnumerator *)keyEnumerator { return [_all keyEnumerator]; }
- (id)objectForKey:(id)k { id v = [_all objectForKey:k]; tell("property", k, _entry, v != nil); return v; }
- (void)setObject:(id)v forKey:(id)k { [_all setObject:v forKey:k]; }
- (void)removeObjectForKey:(id)k { [_all removeObjectForKey:k]; }
@end
mach_port_t IOServiceGetMatchingService(mach_port_t p, CFDictionaryRef m) { mach_port_t all[4]; int n = search((NSDictionary *)m, all); @autoreleasepool { tell("device", (id)m, 0, n > 0); } if (m) CFRelease(m); return n ? all[0] : 0; }
kern_return_t IOServiceGetMatchingServices(mach_port_t p, CFDictionaryRef m, mach_port_t *out) { mach_port_t all[4]; int n = search((NSDictionary *)m, all); @autoreleasepool { tell("device", (id)m, 0, n > 0); } if (m) CFRelease(m); if (out) *out = list(all, n); return KERN_SUCCESS; }
mach_port_t IOIteratorNext(mach_port_t i) { mach_port_t e = 0; if (i < LISTS || i >= LISTS + MOST) return 0; i -= LISTS; pthread_mutex_lock(&lock); if (lists[i].used && lists[i].at < lists[i].count) e = lists[i].all[lists[i].at++]; pthread_mutex_unlock(&lock); return e; }
void IOIteratorReset(mach_port_t i) { if (i < LISTS || i >= LISTS + MOST) return; pthread_mutex_lock(&lock); lists[i - LISTS].at = 0; pthread_mutex_unlock(&lock); }
Boolean IOIteratorIsValid(mach_port_t i) { return true; }
kern_return_t IOObjectRelease(mach_port_t o) { if (o >= LISTS && o < LISTS + MOST) { pthread_mutex_lock(&lock); lists[o - LISTS].used = false; pthread_mutex_unlock(&lock); } return KERN_SUCCESS; }
kern_return_t IOObjectRetain(mach_port_t o) { return KERN_SUCCESS; }

// ---- One entry
Boolean IOObjectConformsTo(mach_port_t o, const char *n) { tell("kind", n ? (id)@(n) : nil, o, n && is(o, n)); return n && is(o, n); }
Boolean IOObjectIsEqualTo(mach_port_t a, mach_port_t b) { return a == b; }
kern_return_t IOObjectGetClass(mach_port_t o, char *n) { if (!n) return BAD; *n = 0; if (!exists(o)) return NOT_FOUND; strlcpy(n, entries[o - ROOT].kinds[0], 128); return KERN_SUCCESS; }
CFStringRef IOObjectCopyClass(mach_port_t o) { return exists(o) ? CFStringCreateWithCString(NULL, entries[o - ROOT].kinds[0], kCFStringEncodingUTF8) : NULL; }
kern_return_t IORegistryEntryGetName(mach_port_t o, char *n) { tell("name", nil, o, exists(o)); if (!n) return BAD; *n = 0; if (!exists(o)) return NOT_FOUND; strlcpy(n, entries[o - ROOT].name, 128); return KERN_SUCCESS; }
kern_return_t IORegistryEntryGetRegistryEntryID(mach_port_t e, uint64_t *id) { tell("number", nil, e, exists(e)); if (id) *id = exists(e) ? FIRST + e : 0; return exists(e) ? KERN_SUCCESS : NOT_FOUND; }
CFTypeRef IORegistryEntryCreateCFProperty(mach_port_t e, CFStringRef k, CFAllocatorRef a, uint32_t o) { @autoreleasepool { tell("property", (id)k, e, [properties(e) objectForKey:(id)k] != nil); return (CFTypeRef)[[properties(e) objectForKey:(id)k] retain]; } }
kern_return_t IORegistryEntryCreateCFProperties(mach_port_t e, CFMutableDictionaryRef *out, CFAllocatorRef a, uint32_t o) { @autoreleasepool { tell("all properties", nil, e, exists(e)); NSDictionary *d = properties(e); if (out) *out = d && telling() ? (CFMutableDictionaryRef)[[MXEAskedProperties alloc] initWith:d of:e] : (CFMutableDictionaryRef)[d mutableCopy]; return d ? KERN_SUCCESS : NOT_FOUND; } }
static mach_port_t above(mach_port_t e) { return !exists(e) || e == ROOT ? 0 : e == COMPUTER ? ROOT : ON_PCI && e == GRAPHICS ? CARD : COMPUTER; }
static bool below(mach_port_t e, mach_port_t top) { while ((e = above(e))) if (e == top) return true; return false; }
kern_return_t IORegistryEntryGetParentEntry(mach_port_t e, const char *plane, mach_port_t *out) { mach_port_t p = above(e); tell("parent", nil, e, p != 0); if (out) *out = p; return p ? KERN_SUCCESS : NOT_FOUND; }
kern_return_t IORegistryEntryGetParentIterator(mach_port_t e, const char *plane, mach_port_t *out) { mach_port_t p = above(e); if (out) *out = p ? list(&p, 1) : 0; return exists(e) ? KERN_SUCCESS : NOT_FOUND; }
kern_return_t IORegistryEntryGetChildEntry(mach_port_t e, const char *plane, mach_port_t *out) { for (mach_port_t c = COMPUTER; c < END; c++) if (exists(c) && above(c) == e) { if (out) *out = c; return KERN_SUCCESS; } if (out) *out = 0; return NOT_FOUND; }
kern_return_t IORegistryEntryGetChildIterator(mach_port_t e, const char *plane, mach_port_t *out) { tell("children", nil, e, exists(e)); mach_port_t all[4]; int n = 0; for (mach_port_t c = COMPUTER; c < END; c++) if (exists(c) && above(c) == e) all[n++] = c; if (out) *out = list(all, n); return exists(e) ? KERN_SUCCESS : NOT_FOUND; }
kern_return_t IORegistryEntryCreateIterator(mach_port_t e, const char *plane, uint32_t options, mach_port_t *out) {
  mach_port_t all[4]; int n = 0; if (options & 2) for (mach_port_t p = above(e); p; p = above(p)) all[n++] = p; else for (mach_port_t c = COMPUTER; c < END; c++) if (exists(c) && (above(c) == e || (options & 1 && below(c, e)))) all[n++] = c; // 1: all below, 2: upwards
  if (out) *out = list(all, n); return KERN_SUCCESS;
}
CFTypeRef IORegistryEntrySearchCFProperty(mach_port_t e, const char *plane, CFStringRef k, CFAllocatorRef a, uint32_t o) { for (; e; e = o & 1 && o & 2 ? above(e) : 0) { CFTypeRef v = IORegistryEntryCreateCFProperty(e, k, a, 0); if (v) return v; } return NULL; }
mach_port_t IORegistryGetRootEntry(mach_port_t p) { return ROOT; }
mach_port_t IORegistryEntryFromPath(mach_port_t p, const char *n) { if (!n) return 0; tell("path", @(n), 0, NO); const char *at = strchr(n, ':'); return at && !strcmp(at, ":/") ? COMPUTER : 0; }
kern_return_t IOKitWaitQuiet(mach_port_t p, void *wait) { return KERN_SUCCESS; }
kern_return_t IOServiceAuthorize(mach_port_t s, uint32_t options) { return NOT_FOUND; }
