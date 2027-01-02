// SPDX-License-Identifier: MIT
// The variadic functions of msvcrt.dll. Programs for the Universal CRT have
// them in their own headers and call __stdio_common_*. For PE32 stdio.c,
// format.c and legacy_crt.c already hold some of them.
#include <stddef.h>
#include <stdint.h>
#define EXPORT __declspec(dllexport)
typedef uint16_t u16;
#ifdef _M_IX86
typedef __builtin_va_list List;
#define START __builtin_va_start
#define END __builtin_va_end
#else
typedef __builtin_ms_va_list List;
#define START __builtin_ms_va_start
#define END __builtin_ms_va_end
#endif
enum { STDOUT = 1, LEGACY = 1 | 4 }; // terminate always, %s of wide functions is wide

void *__acrt_iob_func(unsigned);
int __stdio_common_vfwprintf(uint64_t, void *, const u16 *, void *, List);
int __stdio_common_vsprintf(uint64_t, char *, size_t, const char *, void *, List);
int __stdio_common_vswprintf(uint64_t, u16 *, size_t, const u16 *, void *, List);
int __stdio_common_vsscanf(uint64_t, const char *, size_t, const char *, void *, List);
int __stdio_common_vswscanf(uint64_t, const u16 *, size_t, const u16 *, void *, List);

int vfprintf(void *, const char *, List);
EXPORT int vfwprintf(void *f, const u16 *format, List args) { return __stdio_common_vfwprintf(LEGACY, f, format, NULL, args); }
EXPORT int vprintf(const char *format, List args) { return vfprintf(__acrt_iob_func(STDOUT), format, args); }
EXPORT int vwprintf(const u16 *format, List args) { return vfwprintf(__acrt_iob_func(STDOUT), format, args); }
EXPORT int vsprintf(char *out, const char *format, List args) {
    return __stdio_common_vsprintf(LEGACY, out, INT32_MAX, format, NULL, args);
}
// A text that fills the buffer exactly has no terminator, a longer one is -1.
EXPORT int _vsnwprintf(u16 *out, size_t size, const u16 *format, List args) {
    return __stdio_common_vswprintf(LEGACY, out, size, format, NULL, args);
}
#define VARIADIC(call)                    \
    List args;                            \
    START(args, format);                  \
    int n = call;                         \
    END(args);                            \
    return n;
// Legacy msvcrt.dll accepts no size argument for these wide functions.
EXPORT int vswprintf(u16 *out, const u16 *format, List args) {
    return _vsnwprintf(out, INT32_MAX, format, args);
}
EXPORT int swprintf(u16 *out, const u16 *format, ...) { VARIADIC(vswprintf(out, format, args)) }
EXPORT int printf(const char *format, ...) { VARIADIC(vprintf(format, args)) }
EXPORT int wprintf(const u16 *format, ...) { VARIADIC(vwprintf(format, args)) }
#ifndef _M_IX86
EXPORT int fprintf(void *f, const char *format, ...) { VARIADIC(vfprintf(f, format, args)) }
#endif
EXPORT int fwprintf(void *f, const u16 *format, ...) { VARIADIC(vfwprintf(f, format, args)) }
#ifndef _M_IX86
EXPORT int sprintf(char *out, const char *format, ...) { VARIADIC(vsprintf(out, format, args)) }
EXPORT int sscanf(const char *in, const char *format, ...) {
    VARIADIC(__stdio_common_vsscanf(LEGACY, in, (size_t)-1, format, NULL, args))
}
#endif
EXPORT int swscanf(const u16 *in, const u16 *format, ...) {
    VARIADIC(__stdio_common_vswscanf(LEGACY, in, (size_t)-1, format, NULL, args))
}
