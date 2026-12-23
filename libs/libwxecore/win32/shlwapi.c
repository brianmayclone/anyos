// SPDX-License-Identifier: MIT
// These helpers operate on DOS strings before translation to a VFS path.
#include "runtime.h"

#include "../dos_path.h"
#include "../path_names.h"

u16 *WIN(StrPBrkW, 8) StrPBrkW(const u16 *text, const u16 *set) {
    if (!text || !set || !*set)
        return NULL;
    for (; *text; ++text)
        for (const u16 *p = set; *p; ++p)
            if (*p == *text)
                return (u16 *)text;
    return NULL;
}

#include "../qi_search.h"

typedef struct {
    u32 kind;
    union {
        u16 *wide;
        u32 offset;
        char text[260];
    };
} StrRet;
extern void __stdcall CoTaskMemFree(void *);
extern int __stdcall MultiByteToWideChar(u32, u32, const char *, int, u16 *, int);

u32 WIN(StrRetToBufW, 16) StrRetToBufW(StrRet *value, const u16 *item, u16 *out, u32 cap) {
    if (!out || !cap)
        return 0x80070057;
    out[0] = 0;
    if (!value)
        return 0x80070057;
    if (!value->kind) {
        u16 *src = value->wide;
        if (!src)
            return 0x80070057;
        u32 n = 0;
        while (n < cap - 1 && src[n]) {
            out[n] = src[n];
            ++n;
        }
        out[n] = 0;
        u32 hr = src[n] ? 0x8007007a : 0;
        value->wide = NULL;
        CoTaskMemFree(src);
        return hr;
    }
    const char *src;
    u32 limit;
    if (value->kind == 1 && item && value->offset >= 2 && value->offset < *item) {
        src = (const char *)item + value->offset;
        limit = *item - value->offset;
    } else if (value->kind == 2) {
        src = value->text;
        limit = sizeof value->text;
    } else {
        return 0x80070057;
    }
    u32 n = 0;
    while (n < limit && src[n])
        ++n;
    if (n == limit)
        return 0x80070057;
    int need = MultiByteToWideChar(0, 0, src, n + 1, NULL, 0);
    if (!need)
        return 0x80070459;
    if ((u32)need > cap)
        return 0x8007007a;
    return MultiByteToWideChar(0, 0, src, n + 1, out, need) ? 0 : 0x80070459;
}

extern u16 wxe_uppercase(u16);
u16 *WIN(StrChrW, 8) StrChrW(const u16 *s, u16 c) {
    for (; s && *s; ++s)
        if (*s == c) return (u16 *)s;
    return NULL;
}
u16 *WIN(StrStrW, 8) StrStrW(const u16 *s, const u16 *part) {
    if (!part || !*part) return NULL;
    for (; s && *s; ++s) {
        u32 n = 0;
        while (part[n] && s[n] == part[n]) ++n;
        if (!part[n]) return (u16 *)s;
    }
    return NULL;
}
u16 *WIN(StrStrIW, 8) StrStrIW(const u16 *s, const u16 *part) {
    if (!s || !part || !*part) return NULL;
    for (; *s; ++s) {
        u32 n = 0;
        while (part[n] && wxe_uppercase(s[n]) == wxe_uppercase(part[n])) ++n;
        if (!part[n]) return (u16 *)s;
    }
    return NULL;
}
static u8 ascii_lower(char c) { return c >= 'A' && c <= 'Z' ? (u8)(c + 32) : (u8)c; }
char *WIN(StrStrIA, 8) StrStrIA(const char *s, const char *part) {
    if (!s || !part || !*part) return NULL;
    for (; *s; ++s) {
        u32 n = 0;
        while (part[n] && ascii_lower(s[n]) == ascii_lower(part[n])) ++n;
        if (!part[n]) return (char *)s;
    }
    return NULL;
}
