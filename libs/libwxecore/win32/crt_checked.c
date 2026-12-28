// SPDX-License-Identifier: MIT
// CRT functions with checked arguments: conversions of texts and their parts.
#ifdef _M_IX86
#include "runtime.h"
extern int *_errno(void);
#else
#include "calls64.h"
#undef CRT
#define CRT EXPORT
DISPATCH_IMPORT int *_errno(void);
#endif
size_t mbstowcs(u16 *, const char *, size_t);
size_t wcstombs(char *, const u16 *, size_t);

CRT int mbstowcs_s(size_t *done, u16 *out, size_t size, const char *s, size_t count) {
    if (done) *done = 0;
    if (out && size) *out = 0;
    if (!s || (!out && size) || (out && !size)) return *_errno() = 22;
    size_t n = mbstowcs(NULL, s, 0);
    if (n == SIZE_MAX) return *_errno();
    int cut = 0;
    if (out) {
        if (n > count) n = count;
        if (n >= size) {
            if (count != SIZE_MAX) return *_errno() = 34;
            n = size - 1;
            cut = 1;
        }
        n = mbstowcs(out, s, n);
        if (n == SIZE_MAX) {
            *out = 0;
            return *_errno();
        }
        out[n] = 0;
    }
    if (done) *done = n + 1;
    return cut ? 80 : 0; // STRUNCATE
}
// The number written includes the final zero. EINVAL 22, ERANGE 34.
CRT int wcstombs_s(size_t *written, char *out, size_t room, const u16 *text, size_t limit) {
    if (written) *written = 0;
    if (!text || (out && !room) || (!out && room)) return 22;
    if (out) *out = 0;
    size_t need = wcstombs(NULL, text, 0);
    if (need == ~(size_t)0) return 42;
    if (!out) {
        if (written) *written = need + 1;
        return 0;
    }
    // With _TRUNCATE as much as fits is a success with its own code.
    int cut = limit == ~(size_t)0;
    size_t want = need < limit ? need : limit;
    if (want >= room && !cut) return 34;
    size_t n = wcstombs(out, text, want < room ? want : room - 1);
    if (n > room - 1) n = room - 1;
    out[n] = 0;
    if (written) *written = n + 1;
    return cut && want >= room ? 80 : 0;
}
CRT char *strtok_s(char *text, const char *separators, char **cursor) {
    if (!separators || !cursor || (!text && !*cursor)) {
        *_errno() = 22;
        return 0;
    }
    u32 set[8] = {0};
    for (const u8 *s = (const u8 *)separators; *s; ++s) set[*s / 32] |= 1u << *s % 32;
    u8 *at = (u8 *)(text ? text : *cursor);
    while (*at && set[*at / 32] >> *at % 32 & 1) ++at;
    char *first = (char *)at;
    while (*at && !(set[*at / 32] >> *at % 32 & 1)) ++at;
    if (*at) *at++ = 0;
    *cursor = (char *)at;
    return *first ? first : 0;
}
