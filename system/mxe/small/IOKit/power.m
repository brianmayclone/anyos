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
