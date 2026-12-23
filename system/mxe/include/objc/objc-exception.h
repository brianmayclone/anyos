/* Part of the macOS interface that MXE provides. Written from its public
 * documentation; not copied from an SDK. */
#pragma once
#include <objc/objc.h>
typedef id (*objc_exception_preprocessor)(id); typedef void (*objc_uncaught_exception_handler)(id);
OBJC_EXPORT void objc_exception_throw(id) __attribute__((noreturn)); OBJC_EXPORT void objc_exception_rethrow(void) __attribute__((noreturn));
OBJC_EXPORT id objc_begin_catch(void *); OBJC_EXPORT void objc_end_catch(void); OBJC_EXPORT void objc_terminate(void) __attribute__((noreturn));
OBJC_EXPORT objc_exception_preprocessor objc_setExceptionPreprocessor(objc_exception_preprocessor);
OBJC_EXPORT objc_uncaught_exception_handler objc_setUncaughtExceptionHandler(objc_uncaught_exception_handler);
