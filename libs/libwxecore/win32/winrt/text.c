// SPDX-License-Identifier: MIT
#include "text.h"
__declspec(dllimport) int MultiByteToWideChar(u32, u32, const char *, int, u16 *, int);
__declspec(dllimport) int WideCharToMultiByte(u32, u32, const u16 *, int, char *, int, const char *, int *);
u32 WindowsCreateString(const u16 *, u32, void **);
const u16 *WindowsGetStringRawBuffer(void *, u32 *);
void *malloc(size_t);
void free(void *);

const u16 *text_units(void *text, u32 *length) { return WindowsGetStringRawBuffer(text, length); }
u32 text_new(const u16 *units, u32 length, void **out) { return WindowsCreateString(units, length, out); }
u32 text_from_utf8(const char *bytes, u32 length, void **out) {
    *out = NULL;
    if (!length) return 0;
    if (length > 0x7fffffff) return RT_INVALID;
    int n = MultiByteToWideChar(65001, 0, bytes, (int)length, NULL, 0);
    u16 *units = n > 0 ? malloc((size_t)n * 2) : NULL;
    if (!units) return n > 0 ? RT_MEMORY : RT_INVALID;
    MultiByteToWideChar(65001, 0, bytes, (int)length, units, n);
    u32 e = text_new(units, (u32)n, out);
    free(units);
    return e;
}
u32 text_to_utf8(void *text, char **bytes, u32 *length) {
    u32 n;
    const u16 *units = text_units(text, &n);
    *bytes = NULL;
    *length = 0;
    int size = n ? WideCharToMultiByte(65001, 0, units, (int)n, NULL, 0, NULL, NULL) : 0;
    if (n && size <= 0) return RT_INVALID;
    char *out = malloc((size_t)size + 1);
    if (!out) return RT_MEMORY;
    if (n) WideCharToMultiByte(65001, 0, units, (int)n, out, size, NULL, NULL);
    out[size] = 0;
    *bytes = out;
    *length = (u32)size;
    return 0;
}
int text_is(const u16 *name, u32 length, const u16 *want) {
    for (u32 i = 0; i < length; ++i)
        if (!want[i] || name[i] != want[i]) return 0;
    return !want[length];
}
