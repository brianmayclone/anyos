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

// Legacy SHLWAPI functions take caller-provided MAX_PATH buffers. Build
// into a temporary buffer before writing so that input and output may alias.
enum { PATH_CAP = 260 };
extern u32 __stdcall GetFileAttributesW(const u16 *);

static int separator(u16 c) { return c == '\\' || c == '/'; }

u16 *WIN(PathFindFileNameW, 4) PathFindFileNameW(const u16 *path) {
    const u16 *leaf = path;
    for (; path && *path; ++path)
        if ((separator(*path) || *path == ':') && path[1] && !separator(path[1]))
            leaf = path + 1;
    return (u16 *)leaf;
}

void WIN(PathStripPathW, 4) PathStripPathW(u16 *path) {
    const u16 *leaf = PathFindFileNameW(path);
    if (leaf && leaf != path)
        while ((*path++ = *leaf++)) {}
}

void WIN(PathRemoveArgsW, 4) PathRemoveArgsW(u16 *path) {
    const u16 *args = PathGetArgsW(path);
    if (args && args > path && args[-1] == ' ')
        path[args - path - 1] = 0;
}

void WIN(PathQuoteSpacesW, 4) PathQuoteSpacesW(u16 *path) {
    if (!path || *path == '"')
        return;
    unsigned n = 0, quote = 0;
    for (; n < PATH_CAP && path[n]; ++n)
        quote |= path[n] == ' ';
    if (!quote || n + 2 >= PATH_CAP)
        return;
    path[n + 2] = 0;
    path[n + 1] = '"';
    while (n) {
        path[n] = path[n - 1];
        --n;
    }
    path[0] = '"';
}

int WIN(PathFileExistsW, 4) PathFileExistsW(const u16 *path) {
    return path && *path && GetFileAttributesW(path) != UINT32_MAX;
}
int WIN(PathIsDirectoryW, 4) PathIsDirectoryW(const u16 *path) {
    u32 attrs = path && *path ? GetFileAttributesW(path) : UINT32_MAX;
    return attrs != UINT32_MAX && (attrs & 0x10);
}

// Return the length of the immutable root, including both server and share
// for UNC paths. A drive-relative prefix ("C:") is not a rooted path.
static unsigned root_length(const u16 *s) {
    if (!s || !*s)
        return 0;
    if (!separator(s[0]))
        return s[1] == ':' && separator(s[2]) && PathGetDriveNumberW(s) >= 0 ? 3 : 0;
    if (!separator(s[1]))
        return 1;
    unsigned i = 2;
    while (s[i] && !separator(s[i]))
        ++i;
    if (s[i])
        ++i;
    while (s[i] && !separator(s[i]))
        ++i;
    return i;
}

int WIN(PathIsRootW, 4) PathIsRootW(const u16 *path) {
    unsigned root = root_length(path);
    return root && !path[root];
}
int WIN(PathStripToRootW, 4) PathStripToRootW(u16 *path) {
    unsigned root = root_length(path);
    if (!root)
        return 0;
    path[root] = 0;
    return 1;
}

int WIN(PathRemoveFileSpecW, 4) PathRemoveFileSpecW(u16 *path) {
    if (!path || !*path)
        return 0;
    unsigned root = root_length(path);
    if (!root && path[1] == ':')
        root = 2;
    unsigned cut = root;
    for (unsigned i = root; path[i]; ++i)
        if (separator(path[i]))
            cut = i;
    if (!path[cut])
        return 0;
    path[cut] = 0;
    return 1;
}

int WIN(PathCanonicalizeW, 8) PathCanonicalizeW(u16 *out, const u16 *src) {
    if (!out || !src)
        return 0;
    u16 result[PATH_CAP];
    unsigned root = root_length(src), n = 0;
    if (root >= PATH_CAP)
        return 0;
    while (n < root) {
        result[n] = separator(src[n]) ? '\\' : src[n];
        ++n;
    }
    const u16 *p = src + root;
    while (*p) {
        if (separator(*p)) {
            ++p;
            continue;
        }
        const u16 *start = p;
        while (*p && !separator(*p))
            ++p;
        if (p - start == 1 && start[0] == '.')
            continue;
        if (p - start == 2 && start[0] == '.' && start[1] == '.') {
            while (n > root && !separator(result[n - 1]))
                --n;
            if (n > root)
                --n;
            continue;
        }
        if (n && !separator(result[n - 1]) && n < PATH_CAP - 1)
            result[n++] = '\\';
        while (start != p) {
            if (n == PATH_CAP - 1)
                return 0;
            result[n++] = *start++;
        }
    }
    if (!n || (p > src && separator(p[-1]) && !separator(result[n - 1])) ||
        (n == 2 && result[1] == ':')) {
        if (n == PATH_CAP - 1)
            return 0;
        result[n++] = '\\';
    }
    for (unsigned i = 0; i < n; ++i)
        out[i] = result[i];
    out[n] = 0;
    return 1;
}

u16 *WIN(PathCombineW, 12) PathCombineW(u16 *out, const u16 *dir, const u16 *file) {
    if (!out || (!dir && !file))
        return NULL;
    if (!file || !*file)
        return dir && PathCanonicalizeW(out, dir) ? out : NULL;
    if (!dir || !*dir || PathIsUNCW(file) || file[1] == ':')
        return PathCanonicalizeW(out, file) ? out : NULL;
    u16 both[PATH_CAP * 2];
    unsigned n = 0;
    unsigned limit = separator(*file) ? root_length(dir) : PATH_CAP;
    while (n < limit && dir[n]) {
        if (n >= PATH_CAP - 1)
            return NULL;
        both[n] = dir[n];
        ++n;
    }
    if (n && !separator(both[n - 1]))
        both[n++] = '\\';
    if (n && separator(*file))
        ++file;
    while (*file) {
        if (n >= PATH_CAP * 2 - 1)
            return NULL;
        both[n++] = *file++;
    }
    both[n] = 0;
    return PathCanonicalizeW(out, both) ? out : NULL;
}

int WIN(PathAppendW, 8) PathAppendW(u16 *path, const u16 *part) {
    if (!path || !part)
        return 0;
    if (!PathIsUNCW(part))
        while (separator(*part))
            ++part;
    return PathCombineW(path, path, part) != NULL;
}
