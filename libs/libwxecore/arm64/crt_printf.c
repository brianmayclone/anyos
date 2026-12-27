// SPDX-License-Identifier: MIT
// On Windows ARM64 va_list walks consecutive 8-byte argument slots.
// Clang uses its standard builtins here, not the x64 ABI selectors.
#define __builtin_ms_va_list __builtin_va_list
#define __builtin_ms_va_start __builtin_va_start
#define __builtin_ms_va_end __builtin_va_end
#include "../win32/crt_printf.c"

int __stdio_common_vsnprintf_s(uint64_t, char *, size_t, size_t, const char *, void *, List);
int __stdio_common_vsprintf_s(uint64_t, char *, size_t, const char *, void *, List);
int __stdio_common_vfscanf(uint64_t, void *, const char *, void *, List);
int _vscprintf(const char *, List);

int vsnprintf(char *out, size_t size, const char *format, List args) {
    return __stdio_common_vsprintf(2, out, size, format, NULL, args);
}
int snprintf(char *out, size_t size, const char *format, ...) {
    VARIADIC(vsnprintf(out, size, format, args))
}
int sprintf_s(char *out, size_t size, const char *format, ...) {
    VARIADIC(__stdio_common_vsprintf_s(0, out, size, format, NULL, args))
}
int _snprintf_s(char *out, size_t size, size_t limit, const char *format, ...) {
    VARIADIC(__stdio_common_vsnprintf_s(0, out, size, limit, format, NULL, args))
}
int _snwprintf(u16 *out, size_t size, const u16 *format, ...) {
    VARIADIC(_vsnwprintf(out, size, format, args))
}
int _scprintf(const char *format, ...) {
    VARIADIC(_vscprintf(format, args))
}
int fscanf(void *f, const char *format, ...) {
    VARIADIC(__stdio_common_vfscanf(0, f, format, NULL, args))
}
int scanf(const char *format, ...) {
    VARIADIC(__stdio_common_vfscanf(0, __acrt_iob_func(0), format, NULL, args))
}
