/* Part of the macOS interface that MXE provides. Written from its public
 * documentation; not copied from an SDK. */
#pragma once
#include <sys/cdefs.h>
#if __OBJC__
#import <objc/NSObject.h>
#define OS_OBJECT_CLASS(name) OS_##name
#define OS_OBJECT_DECL_PROTOCOL(name, ...) @protocol OS_OBJECT_CLASS(name) __VA_ARGS__ @end
#define OS_OBJECT_DECL_CLASS(name) OS_OBJECT_DECL_PROTOCOL(name, <NSObject>) typedef NSObject<OS_OBJECT_CLASS(name)> *name##_t
#else
#define OS_OBJECT_DECL_CLASS(name) typedef struct name##_s *name##_t
#endif
__BEGIN_DECLS
void *os_retain(void *object);
void os_release(void *object);
__END_DECLS
