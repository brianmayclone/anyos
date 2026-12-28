/* Part of the macOS interface that MXE provides. Written from its public
 * documentation; not copied from an SDK. */
#pragma once
#include <objc/objc.h>
#ifdef __cplusplus
#define OBJC_EXTERN extern "C"
#else
#define OBJC_EXTERN extern
#endif
#define OBJC_IMPORT OBJC_EXTERN
#define OBJC_VISIBLE __attribute__((visibility("default")))
#define OBJC_ROOT_CLASS __attribute__((objc_root_class))
#define OBJC_OLD_DISPATCH_PROTOTYPES_DEFAULT 0
