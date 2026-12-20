// SPDX-License-Identifier: MIT
// These helpers operate on DOS strings before translation to a VFS path.
#include "runtime.h"

#include "../dos_path.h"

u16 *WIN(StrPBrkW, 8) StrPBrkW(const u16 *text, const u16 *set) {
    if (!text || !set || !*set)
        return NULL;
    for (; *text; ++text)
        for (const u16 *p = set; *p; ++p)
            if (*p == *text)
                return (u16 *)text;
    return NULL;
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

extern u32 __stdcall GetFileAttributesW(const u16 *);
int WIN(PathFileExistsW, 4) PathFileExistsW(const u16 *path) {
    return path && *path && GetFileAttributesW(path) != UINT32_MAX;
}
int WIN(PathIsDirectoryW, 4) PathIsDirectoryW(const u16 *path) {
    u32 attrs = path && *path ? GetFileAttributesW(path) : UINT32_MAX;
    return attrs != UINT32_MAX && (attrs & 0x10);
}

// SHFILEINFOW is packed on a 4-byte boundary in the i386 shell ABI.
typedef struct {
    u32 icon, index, attributes;
    u16 name[260], type[80];
} ShellFileInfo;
_Static_assert(sizeof(ShellFileInfo) == 692, "i386 SHFILEINFOW size");

static void shell_label(u16 *out, const u16 *s, unsigned cap) {
    unsigned i = 0;
    while (*s && i + 1 < cap)
        out[i++] = *s++;
    out[i] = 0;
}

u32 WIN(SHGetFileInfoW, 20)
SHGetFileInfoW(const u16 *path, u32 attrs, ShellFileInfo *info, u32 size, u32 flags) {
    enum { USE_ATTRIBUTES = 16, DISPLAY = 0x200, TYPE = 0x400, ATTRIBUTES = 0x800 };
    if (!info || size < sizeof *info || !path || !*path) {
        SetLastError(87);
        return 0;
    }
    // PIDLs, icon extraction and process-wide system image lists require
    // shell objects; ordinary file metadata can be returned independently.
    if (flags & ~(USE_ATTRIBUTES | DISPLAY | TYPE | ATTRIBUTES)) {
        SetLastError(50);
        return 0;
    }
    if (!(flags & USE_ATTRIBUTES)) {
        attrs = GetFileAttributesW(path);
        if (attrs == UINT32_MAX)
            return 0;
    }
    if (flags & DISPLAY) {
        const u16 *name = path;
        for (const u16 *p = path; *p; ++p)
            if ((*p == '\\' || *p == '/') && p[1])
                name = p + 1;
        shell_label(info->name, name, 260);
    }
    if (flags & TYPE)
        shell_label(info->type, attrs & 16 ? L"File folder" : L"File", 80);
    if (flags & ATTRIBUTES) {
        // SFGAO_FILESYSTEM, FOLDER, READONLY and HIDDEN.
        info->attributes = 0x40000000 | ((attrs & 16) ? 0x20000000 : 0)
            | ((attrs & 1) ? 0x40000 : 0) | ((attrs & 2) ? 0x80000 : 0);
    }
    return 1;
}
