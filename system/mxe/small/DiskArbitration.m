// Drives are not shown to programs.
#include <CoreFoundation/CoreFoundation.h>
const CFStringRef kDADiskDescriptionVolumePathKey = CFSTR("DAVolumePath"), kDADiskDescriptionVolumeNameKey = CFSTR("DAVolumeName"), kDADiskDescriptionVolumeKindKey = CFSTR("DAVolumeKind"), kDADiskDescriptionMediaBSDNameKey = CFSTR("DAMediaBSDName");
CFTypeRef DASessionCreate(CFAllocatorRef a) { return CFDictionaryCreateMutable(a, 0, NULL, NULL); } void DASessionScheduleWithRunLoop(CFTypeRef s, CFRunLoopRef l, CFStringRef m) { } void DASessionUnscheduleFromRunLoop(CFTypeRef s, CFRunLoopRef l, CFStringRef m) { }
CFTypeRef DADiskCreateFromBSDName(CFAllocatorRef a, CFTypeRef s, const char *n) { return NULL; } CFTypeRef DADiskCreateFromVolumePath(CFAllocatorRef a, CFTypeRef s, CFURLRef u) { return NULL; } CFDictionaryRef DADiskCopyDescription(CFTypeRef d) { return NULL; } const char *DADiskGetBSDName(CFTypeRef d) { return NULL; }
void DARegisterDiskAppearedCallback(CFTypeRef s, CFDictionaryRef m, void *f, void *x) { } void DARegisterDiskDisappearedCallback(CFTypeRef s, CFDictionaryRef m, void *f, void *x) { } void DAUnregisterCallback(CFTypeRef s, void *f, void *x) { }
