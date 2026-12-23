/* Part of the macOS interface that MXE provides. Written from its public
 * documentation; not copied from an SDK. */
#pragma once
#include <sys/cdefs.h>

#define __MXE_PTHREAD(name, size) struct _opaque_pthread_##name##_t { long __sig; char __opaque[size]; }; \
  typedef struct _opaque_pthread_##name##_t pthread_##name##_t
__MXE_PTHREAD(attr, 56); __MXE_PTHREAD(cond, 40); __MXE_PTHREAD(condattr, 8); __MXE_PTHREAD(mutex, 56);
__MXE_PTHREAD(mutexattr, 8); __MXE_PTHREAD(once, 8); __MXE_PTHREAD(rwlock, 192); __MXE_PTHREAD(rwlockattr, 16);
#undef __MXE_PTHREAD
struct _opaque_pthread_t { long __sig; void *__cleanup_stack; char __opaque[8176]; };
typedef struct _opaque_pthread_t *pthread_t;
typedef unsigned long pthread_key_t;
