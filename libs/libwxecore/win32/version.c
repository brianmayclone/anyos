// SPDX-License-Identifier: MIT
// Read-only PE version resource queries. All version blocks are stored as
// little-endian UTF-16, including data returned via the ANSI entry points.
#include "dispatcher.h"

#ifndef _M_IX86
typedef uint8_t u8;
#endif
DISPATCH_IMPORT uintptr_t __stdcall GetProcessHeap(void);
DISPATCH_IMPORT void *__stdcall HeapAlloc(uintptr_t, u32, size_t);
DISPATCH_IMPORT int __stdcall HeapFree(uintptr_t, u32, void *);
DISPATCH_IMPORT uintptr_t __stdcall CreateFileW(const u16 *, u32, u32, const void *, u32, u32, uintptr_t);
DISPATCH_IMPORT int __stdcall CloseHandle(uintptr_t);
DISPATCH_IMPORT int __stdcall ReadFile(uintptr_t, void *, u32, u32 *, void *);
DISPATCH_IMPORT int __stdcall GetFileSizeEx(uintptr_t, int64_t *);
DISPATCH_IMPORT int __stdcall MultiByteToWideChar(u32, u32, const char *, int, u16 *, int);
DISPATCH_IMPORT int __stdcall WideCharToMultiByte(u32, u32, const u16 *, int, char *, int, const char *, int *);
DISPATCH_IMPORT u32 __stdcall GetLastError(void);
DISPATCH_IMPORT u32 __stdcall SetFilePointer(uintptr_t, int, int *, u32);
extern u16 wxe_uppercase(u16);

enum {
    BAD_IMAGE = 193, INVALID = 87, CORRUPT = 13, MEMORY = 8, SHORT = 122,
    NOT_FOUND = 1813, NO_VALUE = 1814, MAX_SECTIONS = 96, MAX_ENTRIES = 4096,
    RT_VERSION = 16, FIXED_BYTES = 52
};
typedef struct {
    uintptr_t handle;
    u32 bytes, sections, count, root, size;
} Image;
typedef struct {
    const u8 *ptr;
    u32 length, key_units, value, units, text, children;
} Block;

static u32 align4(u32 n) { return (n + 3) & ~3u; }
static u16 word(const u8 *p) { return p[0] | p[1] << 8; }
static u32 dword(const u8 *p) { return word(p) | (u32)word(p + 2) << 16; }
static int within(u32 size, u32 offset, u32 count) {
    return offset <= size && count <= size - offset;
}
static int fail(u32 error) {
    SetLastError(error);
    return 0;
}

// Read only headers, directory rows and the selected resource. A large
// installation payload appended to the executable never enters the heap.
static int read_at(const Image *img, u32 offset, void *data, u32 count) {
    if (!within(img->bytes, offset, count) ||
        SetFilePointer(img->handle, (int)offset, NULL, 0) != offset)
        return 0;
    u8 *out = data;
    while (count) {
        u32 n = 0;
        if (!ReadFile(img->handle, out, count, &n, NULL) || !n || n > count)
            return 0;
        count -= n;
        out += n;
    }
    return 1;
}

// Map an RVA only through initialized section data, never its virtual tail.
static int file_offset(const Image *img, u32 rva, u32 bytes, u32 *out) {
    u8 section[40];
    for (u32 i = 0; i < img->count; ++i) {
        if (!read_at(img, img->sections + i * 40, section, sizeof(section)))
            return 0;
        u32 va = dword(section + 12), n = dword(section + 16), raw = dword(section + 20);
        if (rva >= va && within(n, rva - va, bytes) && within(img->bytes, raw, n)) {
            *out = raw + (rva - va);
            return 1;
        }
    }
    return 0;
}

static int headers(Image *img) {
    u8 head[160];
    int64_t size;
    if (!GetFileSizeEx(img->handle, &size) || size < 64 || size > INT32_MAX)
        return BAD_IMAGE;
    img->bytes = (u32)size;
    if (!read_at(img, 0, head, 64) || word(head) != 0x5a4d)
        return BAD_IMAGE;
    u32 pe = dword(head + 60);
    if (!read_at(img, pe, head, sizeof(head)) || dword(head) != 0x4550)
        return BAD_IMAGE;
    u32 opt = word(head + 20), magic = word(head + 24);
    u32 dir = magic == 0x10b ? 96 : magic == 0x20b ? 112 : 0;
    img->count = word(head + 6);
    if (!dir || opt < dir + 24 || !img->count || img->count > MAX_SECTIONS)
        return BAD_IMAGE;
    img->sections = pe + 24 + opt;
    if (!within(img->bytes, img->sections, img->count * 40))
        return BAD_IMAGE;
    u32 rva = dword(head + 24 + dir + 16);
    img->size = dword(head + 24 + dir + 20);
    if (dword(head + 24 + dir - 4) <= 2 || !rva || !img->size)
        return NOT_FOUND;
    return file_offset(img, rva, img->size, &img->root) ? 0 : CORRUPT;
}

static int resource_location(const Image *img, u32 *file, u32 *bytes) {
    u32 offset = 0;
    u8 row[16];
    for (u32 level = 0; level < 3; ++level) {
        if (!within(img->size, offset, 16) || !read_at(img, img->root + offset, row, 16))
            return CORRUPT;
        u32 named = word(row + 12), ids = word(row + 14);
        offset += 16;
        if (named + ids > MAX_ENTRIES || !within(img->size, offset, (named + ids) * 8))
            return CORRUPT;
        // RT_VERSION, version resource ID 1, neutral language or first
        // numeric language if the application has no neutral resource.
        u32 target = level == 0 ? RT_VERSION : level == 1 ? 1 : 0;
        u32 entry = 0;
        for (u32 i = named; i < named + ids; ++i) {
            if (!read_at(img, img->root + offset + i * 8, row, 8))
                return CORRUPT;
            u32 id = dword(row);
            if (id == target || (level == 2 && !entry))
                entry = dword(row + 4);
            if (id == target)
                break;
        }
        if (!entry)
            return NOT_FOUND;
        if ((entry >> 31) != (level < 2))
            return CORRUPT;
        offset = entry & 0x7fffffffu;
    }
    if (!within(img->size, offset, 16) || !read_at(img, img->root + offset, row, 16))
        return CORRUPT;
    *bytes = dword(row + 4);
    if (*bytes < 8 || *bytes > 65536 || !file_offset(img, dword(row), *bytes, file))
        return CORRUPT;
    return 0;
}

static int parse(const u8 *data, u32 available, Block *b) {
    if (available < 8)
        return 0;
    b->ptr = data;
    b->length = word(data);
    b->units = word(data + 2);
    b->text = word(data + 4);
    if (b->length > available || b->text > 1)
        return 0;
    u32 end = 6;
    while (end + 2 <= b->length && word(data + end))
        end += 2;
    if (end == 6 || end + 2 > b->length)
        return 0;
    b->key_units = (end - 6) / 2;
    b->value = align4(end + 2);
    u32 n = b->units * (1 + b->text);
    if (n && (!within(b->length, b->value, n) ||
              (b->text && word(data + b->value + n - 2))))
        return 0;
    b->children = align4(b->value + n);
    return 1;
}

static int named(const Block *b, const u16 *name, u32 n) {
    if (n != b->key_units)
        return 0;
    for (u32 i = 0; i < n; ++i)
        if (wxe_uppercase(word(b->ptr + 6 + 2 * i)) != wxe_uppercase(name[i]))
            return 0;
    return 1;
}

static int root_block(const u8 *data, u32 bytes, Block *out) {
    return parse(data, bytes, out) && named(out, L"VS_VERSION_INFO", 15) && !out->text &&
           (!out->units || (out->units == FIXED_BYTES && dword(data + out->value) == 0xfeef04bdu));
}

static int valid_tree(const Block *block, unsigned depth) {
    if (depth > 3)
        return 0;
    for (u32 off = block->children; off < block->length;) {
        Block child;
        if (!parse(block->ptr + off, block->length - off, &child) || !valid_tree(&child, depth + 1))
            return 0;
        off += align4(child.length);
    }
    return 1;
}

// The trailer keeps ANSI strings in the caller's block. Each UTF-16 value
// has a disjoint conversion area sized for UTF-8, the WXE ANSI code page.
static u32 required(u32 length) { return align4(length) + 4 + 2 * length; }
static int load(const u16 *path, u8 *dest, u32 cap, u32 *needed) {
    if (!path || !*path)
        return fail(INVALID);
    Image img;
    img.handle = CreateFileW(path, 0x80000000u, 7, NULL, 3, 0, 0);
#ifndef _M_IX86
    if (img.handle == UINTPTR_MAX && (GetLastError() == 2 || GetLastError() == 3)) {
        // Only a bare filename can fall back to the system directory.
        u16 system[260] = L"C:\\Windows\\System32\\";
        unsigned n = 0;
        while (system[n]) n++;
        while (*path && n < 259) {
            if (*path == '\\' || *path == '/' || *path == ':') return 0;
            system[n++] = *path++;
        }
        if (*path) return 0;
        system[n] = 0;
        img.handle = CreateFileW(system, 0x80000000u, 7, NULL, 3, 0, 0);
    }
#endif
    if (img.handle == UINTPTR_MAX)
        return 0;
    int err = headers(&img);
    u32 file, bytes;
    if (!err)
        err = resource_location(&img, &file, &bytes);
    u8 *data = NULL;
    if (!err) {
        data = HeapAlloc(GetProcessHeap(), 0, bytes);
        if (!data)
            err = MEMORY;
        else if (!read_at(&img, file, data, bytes))
            err = CORRUPT;
    }
    CloseHandle(img.handle);
    Block root;
    if (!err && (!root_block(data, bytes, &root) || !valid_tree(&root, 0)))
        err = CORRUPT;
    if (!err) {
        *needed = required(root.length);
        if (dest && cap < *needed)
            err = SHORT;
        else if (dest) {
            for (u32 i = 0; i < root.length; ++i)
                dest[i] = data[i];
            u8 *scratch = dest + align4(root.length);
            scratch[0] = 'W';
            scratch[1] = 'X';
            scratch[2] = data[0];
            scratch[3] = data[1];
        }
    }
    if (data)
        HeapFree(GetProcessHeap(), 0, data);
    return err ? fail(err) : 1;
}

static u16 *widen(const char *path) {
    if (!path) {
        fail(INVALID);
        return NULL;
    }
    int n = MultiByteToWideChar(0, 0, path, -1, NULL, 0);
    if (n <= 0 || n > 32768) {
        fail(INVALID);
        return NULL;
    }
    u16 *tmp = HeapAlloc(GetProcessHeap(), 0, 2 * n);
    if (!tmp) {
        fail(MEMORY);
        return NULL;
    }
    if (MultiByteToWideChar(0, 0, path, -1, tmp, n) == n)
        return tmp;
    HeapFree(GetProcessHeap(), 0, tmp);
    fail(INVALID);
    return NULL;
}

static u32 finish(u16 *tmp, u32 result) {
    u32 error = GetLastError();
    HeapFree(GetProcessHeap(), 0, tmp);
    SetLastError(error);
    return result;
}

u32 WIN(GetFileVersionInfoSizeW, 8) GetFileVersionInfoSizeW(const u16 *path, u32 *handle) {
    if (handle)
        *handle = 0;
    u32 needed = 0;
    return load(path, NULL, 0, &needed) ? needed : 0;
}

u32 WIN(GetFileVersionInfoSizeA, 8) GetFileVersionInfoSizeA(const char *path, u32 *handle) {
    if (handle)
        *handle = 0;
    u16 *tmp = widen(path);
    return tmp ? finish(tmp, GetFileVersionInfoSizeW(tmp, handle)) : 0;
}

int WIN(GetFileVersionInfoW, 16) GetFileVersionInfoW(const u16 *path, u32 ignored, u32 cap, void *out) {
    (void)ignored;
    u32 needed;
    return out ? load(path, out, cap, &needed) : fail(INVALID);
}

int WIN(GetFileVersionInfoA, 16) GetFileVersionInfoA(const char *path, u32 ignored, u32 cap, void *out) {
    u16 *tmp = widen(path);
    return tmp ? finish(tmp, GetFileVersionInfoW(tmp, ignored, cap, out)) : 0;
}

// WXE reads embedded versions. With no MUI satellite, localized and
// neutral queries both use the image resource. Prefetch is advisory.
u32 WIN(GetFileVersionInfoSizeExW, 12) GetFileVersionInfoSizeExW(u32 flags, const u16 *path, u32 *handle) {
    return flags & ~7u ? fail(INVALID) : GetFileVersionInfoSizeW(path, handle);
}
u32 WIN(GetFileVersionInfoSizeExA, 12) GetFileVersionInfoSizeExA(u32 flags, const char *path, u32 *handle) {
    return flags & ~7u ? fail(INVALID) : GetFileVersionInfoSizeA(path, handle);
}
int WIN(GetFileVersionInfoExW, 20)
    GetFileVersionInfoExW(u32 flags, const u16 *path, u32 handle, u32 cap, void *out) {
    return flags & ~7u ? fail(INVALID) : GetFileVersionInfoW(path, handle, cap, out);
}
int WIN(GetFileVersionInfoExA, 20)
    GetFileVersionInfoExA(u32 flags, const char *path, u32 handle, u32 cap, void *out) {
    return flags & ~7u ? fail(INVALID) : GetFileVersionInfoA(path, handle, cap, out);
}

static int query(const u8 *data, const u16 *path, void **out, u32 *n, int ansi) {
    if (out)
        *out = NULL;
    if (n)
        *n = 0;
    if (!data || !path || !out || !n)
        return fail(INVALID);
    Block b;
    if (!root_block(data, word(data), &b))
        return fail(CORRUPT);
    u32 length = b.length;
    while (*path) {
        while (*path == '\\')
            ++path;
        if (!*path)
            break;
        const u16 *start = path;
        while (*path && *path != '\\')
            ++path;
        int found = 0;
        for (u32 off = b.children; off < b.length;) {
            Block child;
            if (!parse(b.ptr + off, b.length - off, &child))
                return fail(CORRUPT);
            if (named(&child, start, (u32)(path - start))) {
                b = child;
                found = 1;
                break;
            }
            off += align4(child.length);
        }
        if (!found)
            return fail(NO_VALUE);
    }
    if (!b.units)
        return fail(NO_VALUE);
    const u8 *value = b.ptr + b.value;
    if (!ansi || !b.text) {
        *out = (void *)value;
        *n = b.units;
        return 1;
    }
    u8 *scratch = (u8 *)data + align4(length);
    if (scratch[0] != 'W' || scratch[1] != 'X' || word(scratch + 2) != length)
        return fail(CORRUPT);
    char *text = (char *)scratch + 4 + 2 * (value - data);
    int bytes = WideCharToMultiByte(0, 0, (const u16 *)value, b.units, text, 4 * b.units, NULL, NULL);
    if (bytes <= 0)
        return 0;
    *out = text;
    *n = bytes;
    return 1;
}

int WIN(VerQueryValueW, 16) VerQueryValueW(const void *block, const u16 *path, void **out, u32 *n) {
    return query(block, path, out, n, 0);
}

int WIN(VerQueryValueA, 16) VerQueryValueA(const void *block, const char *path, void **out, u32 *n) {
    u16 *tmp = widen(path);
    return tmp ? finish(tmp, query(block, tmp, out, n, 1)) : 0;
}
