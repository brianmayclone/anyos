// The power supply. anyOS does not tell programs about batteries yet, so this
// computer always runs from the mains.
#include <CoreFoundation/CoreFoundation.h>

static void nothing(void *context) {}

CFTypeRef IOPSCopyPowerSourcesInfo(void) {
  return CFDictionaryCreate(NULL, NULL, NULL, 0, &kCFTypeDictionaryKeyCallBacks, &kCFTypeDictionaryValueCallBacks);
}
CFArrayRef IOPSCopyPowerSourcesList(CFTypeRef all) { return CFArrayCreate(NULL, NULL, 0, &kCFTypeArrayCallBacks); }
CFDictionaryRef IOPSGetPowerSourceDescription(CFTypeRef all, CFTypeRef source) { return NULL; }
CFStringRef IOPSGetProvidingPowerSourceType(CFTypeRef all) { return CFSTR("AC Power"); }
CFTimeInterval IOPSGetTimeRemainingEstimate(void) { return -2; } // unlimited

// Both sources are real, but nothing ever happens at them.
CFRunLoopSourceRef IOPSNotificationCreateRunLoopSource(void (*call)(void *), void *context) {
  CFRunLoopSourceContext c = {.perform = nothing};
  return CFRunLoopSourceCreate(NULL, 0, &c);
}
CFRunLoopSourceRef IOPSCreateLimitedPowerNotification(void (*call)(void *), void *context) {
  return IOPSNotificationCreateRunLoopSource(call, context);
}
int IOPMAssertionCreateWithName(CFStringRef t, uint32_t l, CFStringRef n, uint32_t *id);
int IOPMAssertionCreateWithDescription(CFStringRef t, CFStringRef n, CFStringRef more, CFStringRef reason, CFStringRef bundle, CFTimeInterval most, CFStringRef after, uint32_t *id) { return IOPMAssertionCreateWithName(t, 255, n, id); }
// Limits that heat puts on the processor: none are known.
int IOPMCopyCPUPowerStatus(CFDictionaryRef *out) { if (out) *out = NULL; return (int)0xe00002f0; }
