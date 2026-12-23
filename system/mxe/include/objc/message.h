/* Part of the macOS interface that MXE provides. Written from its public
 * documentation; not copied from an SDK. */
#pragma once
#include <objc/objc.h>
struct objc_super { __unsafe_unretained id receiver; __unsafe_unretained Class super_class; };
OBJC_EXPORT void objc_msgSend(void); OBJC_EXPORT void objc_msgSendSuper(void); OBJC_EXPORT void objc_msgSendSuper2(void);
OBJC_EXPORT void _objc_msgForward(void);
#if defined(__x86_64__)
OBJC_EXPORT void objc_msgSend_stret(void); OBJC_EXPORT void objc_msgSendSuper_stret(void); OBJC_EXPORT void objc_msgSendSuper2_stret(void);
OBJC_EXPORT void objc_msgSend_fpret(void); OBJC_EXPORT void objc_msgSend_fp2ret(void); OBJC_EXPORT void _objc_msgForward_stret(void);
#endif
