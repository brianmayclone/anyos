// What anyOS does not have: printers of CUPS, keys in a chip, windows of other
// programs, Carbon events. A program that asks learns so and goes on.
#include <CoreGraphics/CoreGraphics.h>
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
  printf("refusals: %d checks, %d failures\n", checks, failures); return failures != 0;
}
