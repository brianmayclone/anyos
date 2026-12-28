// What anyOS does not have: printers of CUPS, keys in a chip, windows of other
// programs, Carbon events. A program that asks learns so and goes on.
#import <Foundation/Foundation.h>
#include <CoreGraphics/CoreGraphics.h>
#include <dispatch/dispatch.h>
#include <dlfcn.h>
#include <unistd.h>
#include <CoreFoundation/CoreFoundation.h>
#include <stdio.h>
#include <string.h>
static int checks, failures;
#define CHECK(x) do { checks++; if (!(x)) { failures++; printf("FAIL %d: %s\n", __LINE__, #x); } } while (0)

extern void *httpConnect2(const char *, int, void *, int, int, int, int, int *), *cupsGetResponse(void *, const char *), *ippNew(void), *ippFirstAttribute(void *);
extern void ippDelete(void *); extern const char *cupsUser(void); extern int cupsSendRequest(void *, void *, const char *, size_t);
extern CFTypeRef AXValueCreate(UInt32, const void *), AXUIElementCreateApplication(pid_t); extern UInt32 AXValueGetType(CFTypeRef); extern Boolean AXValueGetValue(CFTypeRef, UInt32, void *);
extern SInt32 AXUIElementCopyAttributeValue(CFTypeRef, CFStringRef, CFTypeRef *);
extern void *GetMainEventQueue(void); extern OSStatus ReceiveNextEvent(unsigned long, const void *, double, Boolean, void **);
extern OSErr AEInstallEventHandler(UInt32, UInt32, void *, void *, Boolean); extern OSStatus AEProcessEvent(void *);
extern CFTypeRef SecKeyCreateRandomKey(CFDictionaryRef, CFErrorRef *); extern OSStatus SecCodeCopySelf(UInt32, CFTypeRef *), SecCodeCopyStaticCode(CFTypeRef, UInt32, CFTypeRef *), SecCodeCopyDesignatedRequirement(CFTypeRef, UInt32, CFTypeRef *);

@interface NSObject (Refusals)
+ (id)activationRequestForExtension:(NSString *)n queue:(dispatch_queue_t)q; + (id)sharedManager; - (void)submitRequest:(id)r; - (void)setDelegate:(id)d;
+ (NSInteger)authorizationStatusForMediaType:(NSString *)t; + (void)requestAccessForMediaType:(NSString *)t completionHandler:(void (^)(BOOL))b;
@end
@interface Refused : NSObject { @public volatile NSInteger code; } @end
@implementation Refused - (void)request:(id)r didFailWithError:(NSError *)e { code = [e code]; } @end

int main(void) {
  CHECK(!httpConnect2("localhost", 631, NULL, 0, 0, 1, 100, NULL) && cupsUser() && *cupsUser());
  void *request = ippNew(); CHECK(request && !ippFirstAttribute(request) && cupsSendRequest(NULL, request, "/", 0) < 0 && !cupsGetResponse(NULL, "/")); ippDelete(request);

  CGPoint in = {3, 4}, out = {0, 0}; CGSize other = {7, 7}; CFTypeRef v = AXValueCreate(1, &in);
  CHECK(v && AXValueGetType(v) == 1 && AXValueGetValue(v, 1, &out) && out.x == 3 && out.y == 4 && !AXValueGetValue(v, 2, &other) && other.width == 7); CFRelease(v);
  CHECK(!AXValueCreate(0, &in) && !AXValueCreate(99, &in));
  CFTypeRef e = AXUIElementCreateApplication(1), got = e; CHECK(e && AXUIElementCopyAttributeValue(e, CFSTR("AXWindows"), &got) == -25211 && !got); CFRelease(e);

  void *event = &event; CHECK(GetMainEventQueue() && ReceiveNextEvent(0, NULL, 0, true, &event) == -9875 && !event);
  CHECK(!AEInstallEventHandler('aevt', 'odoc', main, NULL, false) && AEProcessEvent(NULL) == -1708);

  CFErrorRef why = NULL; CHECK(!SecKeyCreateRandomKey(NULL, &why) && why); if (why) CFRelease(why);
  CFTypeRef code = NULL, fixed = NULL, rule = &code; CHECK(!SecCodeCopySelf(0, &code) && !SecCodeCopyStaticCode(code, 0, &fixed) && fixed && SecCodeCopyDesignatedRequirement(fixed, 0, &rule) && !rule);
  // Cameras and extensions of macOS
  void *cameras = dlopen("/System/Library/Frameworks/CoreMediaIO.framework/CoreMediaIO", 2), *extensions = dlopen("/System/Library/Frameworks/SystemExtensions.framework/SystemExtensions", 2); CHECK(cameras && extensions);
  struct { UInt32 what, scope, element; } all = {'dev#', 'glob', 0}; UInt32 size = 9; OSStatus (*ask)(UInt32, const void *, UInt32, const void *, UInt32 *) = dlsym(cameras, "CMIOObjectGetPropertyDataSize"), (*set)(UInt32, const void *, UInt32, const void *, UInt32, const void *) = dlsym(cameras, "CMIOObjectSetPropertyData"), (*start)(UInt32, UInt32) = dlsym(cameras, "CMIODeviceStartStream");
  CHECK(ask && set && start && !ask(1, &all, 0, NULL, &size) && !size && ask(7, &all, 0, NULL, &size) == '!obj' && set(1, &all, 0, NULL, 4, &size) == 'who?' && start(7, 8));
  Class manager = NSClassFromString(@"OSSystemExtensionManager"), request_class = NSClassFromString(@"OSSystemExtensionRequest"); Refused *r = [Refused new]; id wish = [request_class activationRequestForExtension:@"org.anyos.none" queue:dispatch_get_global_queue(0, 0)]; [wish setDelegate:(id)r];
  [[manager sharedManager] submitRequest:wish]; for (int i = 0; i < 200 && !r->code; i++) usleep(10000); CHECK(r->code == 1);
  dlopen("/System/Library/Frameworks/AVFoundation.framework/AVFoundation", 2); Class device = NSClassFromString(@"AVCaptureDevice"); CHECK(device && [device authorizationStatusForMediaType:@"vide"] == 2 && [device authorizationStatusForMediaType:@"soun"] == 3);
  __block int answer = 0; [device requestAccessForMediaType:@"vide" completionHandler:^(BOOL yes) { answer = yes ? 1 : 2; }]; for (int i = 0; i < 200 && !answer; i++) usleep(10000); CHECK(answer == 2);
  printf("refusals: %d checks, %d failures\n", checks, failures); return failures != 0;
}
