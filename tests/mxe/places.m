// Smaller parts that larger programs link: ports with names, ordered sets,
// clocks, names in certificates, older references to files.
#import <Foundation/Foundation.h>
#include <CoreFoundation/CFMessagePort.h>
#include <mach/mach.h>
#include <pthread.h>
#include <stdio.h>
#include <unistd.h>
static int checks, failures;
#define CHECK(x) do { checks++; if (!(x)) { failures++; printf("FAIL %d: %s\n", __LINE__, #x); } } while (0)
typedef struct { int64_t value; int32_t scale; uint32_t flags; int64_t epoch; } Time;
typedef struct { UInt8 bytes[80]; } FSRef;
extern CFTypeRef CMClockGetHostTimeClock(void); extern Time CMClockGetTime(CFTypeRef), CMTimebaseGetTime(CFTypeRef), CMTimeMake(int64_t, int32_t); extern double CMTimeGetSeconds(Time);
extern OSStatus CMTimebaseCreateWithMasterClock(CFAllocatorRef, CFTypeRef, CFTypeRef *), CMTimebaseSetRate(CFTypeRef, double), CMTimebaseSetTime(CFTypeRef, Time);
extern CFTypeRef SecCertificateCreateWithData(CFAllocatorRef, CFDataRef); extern OSStatus SecCertificateCopyCommonName(CFTypeRef, CFStringRef *); extern CFStringRef SecCertificateCopySubjectSummary(CFTypeRef);
extern Boolean CFURLGetFSRef(CFURLRef, FSRef *); extern CFURLRef CFURLCreateFromFSRef(CFAllocatorRef, const FSRef *); extern OSStatus FSPathMakeRef(const UInt8 *, FSRef *, Boolean *), FSRefMakePath(const FSRef *, UInt8 *, UInt32); extern OSErr FSCompareFSRefs(const FSRef *, const FSRef *), FSFindFolder(SInt16, UInt32, Boolean, FSRef *);

extern OSStatus LSFindApplicationForInfo(UInt32, CFStringRef, CFStringRef, FSRef *, CFURLRef *);
extern const CFStringRef kLSSharedFileListFavoriteItems, kLSSharedFileListItemLast;
extern CFTypeRef LSSharedFileListCreate(CFAllocatorRef, CFStringRef, CFTypeRef);
extern CFArrayRef LSSharedFileListCopySnapshot(CFTypeRef, UInt32 *);
extern CFTypeRef LSSharedFileListInsertItemURL(CFTypeRef, CFTypeRef, CFStringRef, void *, CFURLRef, CFDictionaryRef, CFArrayRef);

static int heard, closed;
static CFDataRef answer(CFMessagePortRef p, SInt32 n, CFDataRef d, void *info) {
  heard += n; CHECK(info == &heard); if (n == 3) usleep(300000); if (n == 4) return NULL;
  NSMutableData *m = [NSMutableData dataWithData:(__bridge NSData *)d]; [m appendBytes:"!" length:1]; return (CFDataRef)CFBridgingRetain(m);
}
static void over(CFMessagePortRef p, void *info) { closed++; }
static void *serve(void *name) { @autoreleasepool {
  CFMessagePortContext c = {.info = &heard}; Boolean gone = true;
  CFMessagePortRef p = CFMessagePortCreateLocal(NULL, (__bridge CFStringRef)(__bridge NSString *)name, answer, &c, &gone); CHECK(p && !gone && !CFMessagePortIsRemote(p));
  CFRunLoopSourceRef s = CFMessagePortCreateRunLoopSource(NULL, p, 0); CFRunLoopAddSource(CFRunLoopGetCurrent(), s, kCFRunLoopDefaultMode); CFRelease(s);
  while (heard < 100) CFRunLoopRunInMode(kCFRunLoopDefaultMode, 0.05, true);
  CFMessagePortInvalidate(p); CHECK(!CFMessagePortIsValid(p)); CFRelease(p); return NULL;
} }
static void ports(void) {
  NSString *name = [NSString stringWithFormat:@"org.example.places.%d", getpid()]; CFStringRef n = (__bridge CFStringRef)name;
  CHECK(!CFMessagePortCreateRemote(NULL, n));
  pthread_t t; pthread_create(&t, NULL, serve, (__bridge void *)name); CFMessagePortRef p = NULL;
  for (int i = 0; i < 200 && !(p = CFMessagePortCreateRemote(NULL, n)); i++) usleep(10000);
  CHECK(p && CFMessagePortIsRemote(p) && CFMessagePortIsValid(p) && CFEqual(CFMessagePortGetName(p), n)); if (!p) return;
  CFMessagePortSetInvalidationCallBack(p, over); CFDataRef out = NULL; NSData *d = [@"abc" dataUsingEncoding:NSUTF8StringEncoding];
  CHECK(CFMessagePortSendRequest(p, 1, (__bridge CFDataRef)d, 2, 5, kCFRunLoopDefaultMode, &out) == kCFMessagePortSuccess); CHECK(out && [(__bridge NSData *)out isEqual:[@"abc!" dataUsingEncoding:NSUTF8StringEncoding]]); if (out) CFRelease(out);
  NSMutableData *big = [NSMutableData dataWithLength:300000]; ((char *)big.mutableBytes)[299999] = 7; out = NULL;
  CHECK(CFMessagePortSendRequest(p, 1, (__bridge CFDataRef)big, 2, 5, kCFRunLoopDefaultMode, &out) == kCFMessagePortSuccess); CHECK(out && CFDataGetLength(out) == 300001 && CFDataGetBytePtr(out)[299999] == 7); if (out) CFRelease(out);
  out = (CFDataRef)1; CHECK(CFMessagePortSendRequest(p, 4, NULL, 2, 5, kCFRunLoopDefaultMode, &out) == kCFMessagePortSuccess && !out);
  CHECK(CFMessagePortSendRequest(p, 3, (__bridge CFDataRef)d, 2, 0.05, kCFRunLoopDefaultMode, &out) == kCFMessagePortReceiveTimeout && !out);
  CHECK(CFMessagePortSendRequest(p, 100, NULL, 2, 0, NULL, NULL) == kCFMessagePortSuccess);
  pthread_join(t, NULL); CHECK(heard == 109); for (int i = 0; i < 100 && CFMessagePortIsValid(p); i++) usleep(10000);
  CHECK(!CFMessagePortIsValid(p) && closed == 1); CHECK(CFMessagePortSendRequest(p, 1, NULL, 1, 1, NULL, NULL) == kCFMessagePortIsInvalid); CFRelease(p);
}

static void sources(void) {
  mach_port_t p = 0; mach_port_allocate(mach_task_self(), MACH_PORT_RIGHT_RECEIVE, &p); mach_port_insert_right(mach_task_self(), p, p, MACH_MSG_TYPE_MAKE_SEND);
  __block int sum = 0; dispatch_semaphore_t bell = dispatch_semaphore_create(0), end = dispatch_semaphore_create(0);
  dispatch_source_t s = dispatch_source_create(DISPATCH_SOURCE_TYPE_MACH_RECV, p, 0, dispatch_get_global_queue(0, 0));
  dispatch_source_set_event_handler(s, ^{ struct { mach_msg_header_t head; char rest[128]; } m; while (!mach_msg(&m.head, MACH_RCV_MSG | MACH_RCV_TIMEOUT, 0, sizeof m, p, 0, 0)) { sum += m.head.msgh_id; dispatch_semaphore_signal(bell); } });
  dispatch_source_set_cancel_handler(s, ^{ dispatch_semaphore_signal(end); });
  for (int i = 1; i <= 20; i++) { mach_msg_header_t h = {.msgh_bits = MACH_MSGH_BITS(MACH_MSG_TYPE_COPY_SEND, 0), .msgh_size = sizeof h, .msgh_remote_port = p, .msgh_id = i}; if (i == 5) dispatch_resume(s); CHECK(!mach_msg(&h, MACH_SEND_MSG, sizeof h, 0, 0, 1000, 0)); if (i > 15) usleep(2000); }
  int n = 0; while (n < 20 && !dispatch_semaphore_wait(bell, dispatch_time(DISPATCH_TIME_NOW, 3000000000))) n++;
  CHECK(n == 20 && sum == 210); dispatch_source_cancel(s); CHECK(!dispatch_semaphore_wait(end, dispatch_time(DISPATCH_TIME_NOW, 3000000000)));
}

static void sets(void) {
  NSOrderedSet *a = [NSOrderedSet orderedSetWithObjects:@"c", @"a", @"c", @"b", nil]; CHECK([[(id)[a array] allObjects] isEqual:[a array]]); CHECK(a.count == 3 && [a[0] isEqual:@"c"] && [a.lastObject isEqual:@"b"]);
  CHECK([a indexOfObject:@"a"] == 1 && [a indexOfObject:@"z"] == NSNotFound && [a containsObject:@"b"]); NSMutableString *all = [NSMutableString string]; for (NSString *x in a) [all appendString:x]; CHECK([all isEqual:@"cab"]);
  NSMutableOrderedSet *m = [a mutableCopy]; [m addObject:@"a"]; [m addObject:@"d"]; CHECK(m.count == 4 && a.count == 3); [m insertObject:@"e" atIndex:0]; [m removeObject:@"a"]; CHECK([m.array isEqual:(@[@"e", @"c", @"b", @"d"])]);
  [m minusSet:[NSSet setWithObject:@"e"]]; [m unionOrderedSet:a]; CHECK([m.array isEqual:(@[@"c", @"b", @"d", @"a"])]); [m moveObjectsAtIndexes:[NSIndexSet indexSetWithIndex:3] toIndex:0]; CHECK([m.firstObject isEqual:@"a"]);
  [m sortUsingComparator:^(id x, id y) { return [y compare:x]; }]; CHECK([m.array isEqual:(@[@"d", @"c", @"b", @"a"])]); m[1] = @"d"; CHECK([m[1] isEqual:@"c"]); [m intersectOrderedSet:a]; CHECK(m.count == 3 && ![m containsObject:@"d"]);
  CHECK([[a copy] isEqual:a] && [a isEqual:[NSOrderedSet orderedSetWithArray:(@[@"c", @"a", @"b"])]] && ![a isEqual:[a reversedOrderedSet]]); NSSet *more = [NSSet setWithObjects:@"a", @"b", @"c", @"d", nil]; CHECK([a isSubsetOfSet:more]);
}

static NSData *element(int kind, NSData *in) { NSMutableData *d = [NSMutableData data]; UInt8 h[4] = {(UInt8)kind}; int n = 2; if (in.length < 128) h[1] = (UInt8)in.length; else { h[1] = 0x82; h[2] = (UInt8)(in.length >> 8); h[3] = (UInt8)in.length; n = 4; } [d appendBytes:h length:(NSUInteger)n]; [d appendData:in]; return d; }
static NSData *join(NSArray<NSData *> *parts) { NSMutableData *d = [NSMutableData data]; for (NSData *p in parts) [d appendData:p]; return d; }
static NSData *entry(UInt8 what, NSString *text) { UInt8 id[] = {0x55, 4, what}; return element(0x31, element(0x30, join(@[element(6, [NSData dataWithBytes:id length:3]), element(12, [text dataUsingEncoding:NSUTF8StringEncoding])]))); }
static void certificates(void) {
  NSData *none = element(0x30, [NSData data]), *number = element(2, [NSData dataWithBytes:"\1" length:1]);
  NSData *(^make)(NSData *) = ^(NSData *subject) { return element(0x30, join(@[element(0x30, join(@[element(0xa0, number), number, none, element(0x30, entry(3, @"Issuer")), none, element(0x30, subject), none, element(0x30, [NSMutableData dataWithLength:200])])), none])); };
  CFTypeRef c = SecCertificateCreateWithData(NULL, (__bridge CFDataRef)make(join(@[entry(10, @"Firma"), entry(3, @"Käse GmbH"), entry(11, @"Abteilung")]))); CFStringRef s = NULL;
  CHECK(!SecCertificateCopyCommonName(c, &s) && s && CFEqual(s, CFSTR("Käse GmbH"))); CHECK([CFBridgingRelease(SecCertificateCopySubjectSummary(c)) isEqual:@"Käse GmbH"]);
  c = SecCertificateCreateWithData(NULL, (__bridge CFDataRef)make(entry(10, @"Firma"))); CHECK(SecCertificateCopyCommonName(c, &s) && !s); CHECK([CFBridgingRelease(SecCertificateCopySubjectSummary(c)) isEqual:@"Firma"]);
}

static void clocks(void) {
  CFTypeRef c = CMClockGetHostTimeClock(), t = NULL; double a = CMTimeGetSeconds(CMClockGetTime(c)); usleep(20000); CHECK(CMTimeGetSeconds(CMClockGetTime(c)) - a >= 0.02);
  CHECK(!CMTimebaseCreateWithMasterClock(NULL, c, &t) && t); CMTimebaseSetTime(t, CMTimeMake(5, 1)); usleep(5000); CHECK(CMTimeGetSeconds(CMTimebaseGetTime(t)) == 5); // it stands
  CMTimebaseSetRate(t, 2); a = CMTimeGetSeconds(CMClockGetTime(c)); usleep(50000); double gone = CMTimeGetSeconds(CMTimebaseGetTime(t)) - 5, real = CMTimeGetSeconds(CMClockGetTime(c)) - a; CHECK(gone >= 0.1 && gone <= 2 * real + 0.02);
  CMTimebaseSetRate(t, 0); CFRelease(t);
}

static void references(void) {
  FSRef a, b; char path[1024]; Boolean folder = false; NSString *f = [NSTemporaryDirectory() stringByAppendingPathComponent:[NSString stringWithFormat:@"places-%d", getpid()]]; [@"x" writeToFile:f atomically:NO encoding:NSUTF8StringEncoding error:NULL];
  CHECK(CFURLGetFSRef((__bridge CFURLRef)[NSURL fileURLWithPath:f], &a)); CHECK(!FSPathMakeRef((const UInt8 *)f.fileSystemRepresentation, &b, &folder) && !folder); CHECK(!FSCompareFSRefs(&a, &b));
  CHECK(!FSRefMakePath(&a, (UInt8 *)path, sizeof path) && [@(path).lastPathComponent isEqual:f.lastPathComponent]); CHECK([[(NSURL *)CFBridgingRelease(CFURLCreateFromFSRef(NULL, &a)) lastPathComponent] isEqual:f.lastPathComponent]);
  CHECK(FSRefMakePath(&a, (UInt8 *)path, 3)); CHECK(!FSFindFolder(-32763, 'temp', false, &b) && FSCompareFSRefs(&a, &b)); CHECK(!FSPathMakeRef((const UInt8 *)"/", &b, &folder) && folder); CHECK(FSPathMakeRef((const UInt8 *)"/no/such/file", &b, NULL) == -43);
  CHECK(!FSFindFolder(-32763, 'dtop', true, &a) && !FSRefMakePath(&a, (UInt8 *)path, sizeof path) &&
        [@(path) isEqual:NSHomeDirectory().stringByStandardizingPath]);
  CHECK(!FSFindFolder(-32763, 'dtop', false, &b) && !FSCompareFSRefs(&a, &b));
  CHECK(!FSFindFolder(-32763, 'cusr', false, &b) && !FSCompareFSRefs(&a, &b));
  CHECK(FSFindFolder(-32764, 'dtop', false, &b) == -43);
  memset(&b, 0, sizeof b); CHECK(!CFURLCreateFromFSRef(NULL, &b)); [NSFileManager.defaultManager removeItemAtPath:f error:NULL];
}

static void applications(void) {
  NSFileManager *files = NSFileManager.defaultManager;
  NSString *root = [NSTemporaryDirectory() stringByAppendingPathComponent:[NSString stringWithFormat:@"places-apps-%d", getpid()]];
  for (NSString *name in @[@"One", @"Two", @"Aux"]) {
    NSString *app = [root stringByAppendingFormat:@"/Places %@.app", name];
    NSDictionary *info = @{@"CFBundleIdentifier": [@"org.example.Places" stringByAppendingString:name],
                           @"CFBundleSignature": [@"P" stringByAppendingString:name], @"CFBundlePackageType": [name isEqual:@"Aux"] ? @"BNDL" : @"APPL"};
    CHECK([files createDirectoryAtPath:[app stringByAppendingString:@"/Contents"] withIntermediateDirectories:YES attributes:nil error:NULL]);
    CHECK([info writeToFile:[app stringByAppendingString:@"/Contents/Info.plist"] atomically:YES]);
    CHECK([NSBundle bundleWithPath:app] != nil);
  }
  NSString *two = [root stringByAppendingString:@"/Places Two.app"].stringByStandardizingPath;
  FSRef found = {0}, expected = {0};
  CHECK(!FSPathMakeRef((const UInt8 *)two.fileSystemRepresentation, &expected, NULL));
  CFURLRef url = NULL;
  @autoreleasepool {
    CHECK(!LSFindApplicationForInfo('POne', CFSTR("ORG.EXAMPLE.PLACESTWO"), CFSTR("Places One.app"), &found, &url));
  }
  CHECK(!FSCompareFSRefs(&found, &expected) && [[(__bridge NSURL *)url path] isEqual:two]);
  if (url) CFRelease(url);
  url = NULL;
  CHECK(!LSFindApplicationForInfo('pone', NULL, CFSTR("Places Two.app"), NULL, &url) && [[(__bridge NSURL *)url lastPathComponent] isEqual:@"Places One.app"]);
  if (url) CFRelease(url);
  memset(&found, 0, sizeof found);
  CHECK(!LSFindApplicationForInfo(0, NULL, CFSTR("places TWO.APP"), &found, NULL) && !FSCompareFSRefs(&found, &expected));
  CHECK(LSFindApplicationForInfo(0, CFSTR("org.example.PlacesMissing"), NULL, &found, NULL) == -10814);
  CHECK(LSFindApplicationForInfo('PAux', CFSTR("org.example.PlacesAux"), CFSTR("Places Aux.app"), NULL, &url) == -10814 && !url);
  CHECK([files removeItemAtPath:root error:NULL]);
}

static void favorites(void) {
  CHECK(!LSSharedFileListCopySnapshot(NULL, NULL));
  CFTypeRef list = LSSharedFileListCreate(NULL, kLSSharedFileListFavoriteItems, NULL);
  CHECK(list != NULL);
  if (!list) return;
  UInt32 first = 0, second = 1;
  CFArrayRef snapshot = LSSharedFileListCopySnapshot(list, &first);
  CHECK(snapshot && CFGetTypeID(snapshot) == CFArrayGetTypeID() && !CFArrayGetCount(snapshot));
  NSURL *url = [NSURL fileURLWithPath:NSTemporaryDirectory()];
  CHECK(!LSSharedFileListInsertItemURL(list, kLSSharedFileListItemLast, NULL, NULL, (__bridge CFURLRef)url, NULL, NULL));
  CFArrayRef again = LSSharedFileListCopySnapshot(list, &second);
  CHECK(again && !CFArrayGetCount(again) && second == first);
  if (again) CFRelease(again);
  CFArrayRef optional = LSSharedFileListCopySnapshot(list, NULL);
  CHECK(optional && !CFArrayGetCount(optional));
  if (optional) CFRelease(optional);
  CFRelease(list);
  CHECK(snapshot && !CFArrayGetCount(snapshot) && [(__bridge NSArray *)snapshot classForCoder] == NSArray.class);
  if (snapshot) CFRelease(snapshot);
}

int main(void) { @autoreleasepool {
  setvbuf(stdout, NULL, _IOLBF, 0); ports(); sources(); sets(); certificates(); clocks(); references(); applications(); favorites();
  printf("places: %d checks, %d failures\n", checks, failures); return failures != 0;
} }
