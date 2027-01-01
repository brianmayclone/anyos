#pragma once
#include <CoreFoundation/CoreFoundation.h>

CF_EXTERN_C_BEGIN
typedef const struct __SCDynamicStore *SCDynamicStoreRef;
typedef void (*SCDynamicStoreCallBack)(SCDynamicStoreRef, CFArrayRef, void *);
typedef struct {
  CFIndex version;
  void *info;
  const void *(*retain)(const void *);
  void (*release)(const void *);
  CFStringRef (*copyDescription)(const void *);
} SCDynamicStoreContext;

extern const CFStringRef kSCDynamicStoreUseSessionKeys;
SCDynamicStoreRef SCDynamicStoreCreate(CFAllocatorRef, CFStringRef, SCDynamicStoreCallBack, SCDynamicStoreContext *);
SCDynamicStoreRef SCDynamicStoreCreateWithOptions(CFAllocatorRef, CFStringRef, CFDictionaryRef, SCDynamicStoreCallBack, SCDynamicStoreContext *);
CFPropertyListRef SCDynamicStoreCopyValue(SCDynamicStoreRef, CFStringRef);
Boolean SCDynamicStoreSetNotificationKeys(SCDynamicStoreRef, CFArrayRef, CFArrayRef);
CFRunLoopSourceRef SCDynamicStoreCreateRunLoopSource(CFAllocatorRef, SCDynamicStoreRef, CFIndex);
CF_EXTERN_C_END
