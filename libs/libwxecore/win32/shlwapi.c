// SPDX-License-Identifier: MIT
// These helpers operate on DOS strings before translation to a VFS path.
#include "runtime.h"

int WIN(PathGetDriveNumberW, 4) PathGetDriveNumberW(const u16 *path) {
    if (!path || !*path || path[1] != ':')
        return -1;
    unsigned drive = (*path | 32u) - 'a';
    return drive < 26 ? (int)drive : -1;
}

int WIN(PathIsRelativeW, 4) PathIsRelativeW(const u16 *path) {
    return !path || !*path || (*path != '\\' && path[1] != ':');
}

int WIN(PathIsUNCW, 4) PathIsUNCW(const u16 *path) {
    return path && path[0] == '\\' && path[1] == '\\';
}

const u16 *WIN(PathGetArgsW, 4) PathGetArgsW(const u16 *path) {
    if (!path)
        return NULL;
    int quotes = 0;
    for (; *path; ++path) {
        if (*path == '"')
            quotes ^= 1;
        if (!quotes && *path == ' ')
            return path + 1;
    }
    return path;
}

u32 WIN(PathGetCharTypeW, 4) PathGetCharTypeW(u16 c) {
    enum { LONG = 1, SHORT = 2, WILD = 4, SEPARATOR = 8 };
    if (c < 32 || c == '"' || c == '<' || c == '>' || c == '|')
        return 0;
    if (c == ':' || c == '\\' || c == '/')
        return SEPARATOR;
    if (c == '*' || c == '?')
        return WILD;
    if (c >= 128 || (c >= '0' && c <= '9') || ((c | 32) >= 'a' && (c | 32) <= 'z'))
        return LONG | SHORT;
    for (const char *allowed = "!#$%&'()-@^_`{}~"; *allowed; ++allowed)
        if (c == *allowed)
            return LONG | SHORT;
    return LONG;
}

typedef struct {
    const u32 *iid;
    int offset;
} Interface;
typedef u32(__stdcall *AddRef)(void *);
static int same_id(const u32 *a, const u32 *b) {
    return a[0] == b[0] && a[1] == b[1] && a[2] == b[2] && a[3] == b[3];
}

// The linker assigns the historical ordinal 219 as well as the name.
u32 __stdcall QISearch(void *object, const Interface *table, const u32 *iid, void **out) {
    static const u32 unknown[] = {0, 0, 0xc0, 0x46000000};
    if (!out)
        return 0x80004003;
    *out = NULL;
    if (!object || !table || !iid)
        return 0x80070057;
    int first = same_id(iid, unknown);
    for (; table->iid; ++table) {
        if (first || same_id(iid, table->iid)) {
            void *iface = (u8 *)object + table->offset;
            void **vt = *(void ***)iface;
            *out = iface;
            ((AddRef)vt[1])(iface);
            return 0;
        }
    }
    return 0x80004002;
}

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
