// SPDX-License-Identifier: MIT
// The functions of api-ms-win-core-path that find the root of a path and
// shorten a path in place, for PE32 and PE32+. A root like C:\ or \\server\share stays whole.
#include "dispatcher.h"
extern u16 wxe_uppercase(u16);
#ifdef _M_IX86
#define API __stdcall
#else
#define API
#endif

enum { S_FALSE = 1, INVALID = (int)0x80070057, ROOM = 0x8000 };

// Return a pointer into the caller's string. Relative paths have no root.
long WIN(PathCchSkipRoot, 8) API PathCchSkipRoot(const u16 *path, const u16 **end) {
    const long invalid = (long)0x80070057u;
    if (!end) return invalid;
    *end = 0;
    if (!path || !*path) return invalid;
    const u16 *p = path;
    int unc = p[0] == '\\' && p[1] == '\\';
    if (unc && p[2] == '?' && p[3] == '\\') {
        p += 4;
        unc = wxe_uppercase(p[0]) == 'U' && wxe_uppercase(p[1]) == 'N' &&
              wxe_uppercase(p[2]) == 'C' && p[3] == '\\';
        if (unc) p += 4;
    } else if (unc) {
        p += 2;
    }
    if (unc) {
        for (int i = 0; i < 2; ++i) {
            if (!*p || *p == '\\') return invalid;
            while (*p && *p != '\\') {
                if (p - path >= 32767) return invalid;
                ++p;
            }
            if (*p) ++p;
        }
    } else if (*p == '\\' && p == path) {
        ++p;
    } else if (wxe_uppercase(*p) >= 'A' && wxe_uppercase(*p) <= 'Z' && p[1] == ':') {
        p += 2;
        if (*p == '\\') ++p;
    } else {
        return invalid;
    }
    *end = p;
    return 0;
}

// The length of a root that the path functions must not shorten.
static uintptr_t root(const u16 *path) {
    const u16 *end;
    return PathCchSkipRoot(path, &end) >= 0 ? (uintptr_t)(end - path) : 0;
}
// `units` when the path does not end within its buffer.
static uintptr_t length(const u16 *path, uintptr_t units) {
    uintptr_t n = 0;
    while (n < units && path[n]) ++n;
    return n;
}

// S_OK when something was removed, S_FALSE otherwise.
long WIN(PathCchRemoveBackslash, 8) API PathCchRemoveBackslash(u16 *path, uintptr_t units) {
    if (!path || !units || units > ROOM) return INVALID;
    uintptr_t n = length(path, units);
    if (n == units) return INVALID;
    if (!n || path[n - 1] != '\\' || n <= root(path)) return S_FALSE;
    path[n - 1] = 0;
    return 0;
}
long WIN(PathCchRemoveFileSpec, 8) API PathCchRemoveFileSpec(u16 *path, uintptr_t units) {
    if (!path || !units || units > ROOM) return INVALID;
    uintptr_t n = length(path, units);
    if (n == units) return INVALID;
    uintptr_t keep = root(path), end = n;
    while (end > keep && path[end - 1] != '\\') --end;
    while (end > keep && path[end - 1] == '\\') --end;
    if (end == n) return S_FALSE;
    path[end] = 0;
    return 0;
}
