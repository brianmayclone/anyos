/* Part of the macOS interface that MXE provides. Written from the
 * documentation, not copied from an Apple file. */
#pragma once
#include <CoreFoundation/CoreFoundation.h>
typedef struct __CFFileDescriptor *CFFileDescriptorRef;
typedef void (*CFFileDescriptorCallBack)(CFFileDescriptorRef f, CFOptionFlags ready, void *info);
typedef struct { CFIndex version; void *info; void *(*retain)(void *); void (*release)(void *); CFStringRef (*copyDescription)(void *); } CFFileDescriptorContext;
enum { kCFFileDescriptorReadCallBack = 1, kCFFileDescriptorWriteCallBack = 2 };
CFTypeID CFFileDescriptorGetTypeID(void); CFFileDescriptorRef CFFileDescriptorCreate(CFAllocatorRef a, int fd, Boolean closes, CFFileDescriptorCallBack call, const CFFileDescriptorContext *c); int CFFileDescriptorGetNativeDescriptor(CFFileDescriptorRef f);
void CFFileDescriptorGetContext(CFFileDescriptorRef f, CFFileDescriptorContext *c); void CFFileDescriptorEnableCallBacks(CFFileDescriptorRef f, CFOptionFlags kinds); void CFFileDescriptorDisableCallBacks(CFFileDescriptorRef f, CFOptionFlags kinds);
void CFFileDescriptorInvalidate(CFFileDescriptorRef f); Boolean CFFileDescriptorIsValid(CFFileDescriptorRef f); CFRunLoopSourceRef CFFileDescriptorCreateRunLoopSource(CFAllocatorRef a, CFFileDescriptorRef f, CFIndex order);
