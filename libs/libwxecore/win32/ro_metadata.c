// SPDX-License-Identifier: MIT
// RoResolveNamespace: which metadata files describe a namespace, and which
// namespaces lie below it. The files in a directory carry the name of the
// namespace whose types they hold.
#include "winrt.h"
#ifdef _WIN64
#define DISPATCH_IMPORT __declspec(dllimport)
#define CoTaskMemFree free
#else
#define DISPATCH_IMPORT
void __stdcall CoTaskMemFree(void *);
#endif

enum { POINTER = 0x80004003u, INVALID = 0x80070057u, NO_MEMORY = 0x8007000eu, NAME_NOT_FOUND = 0x8000000fu,
       ROOM = 1024, NAME = 256, LIMIT = 256 };
typedef struct {
    u32 attributes, times[6], size[2], reserved[2];
    u16 name[260], other[14];
} Found;
DISPATCH_IMPORT uintptr_t __stdcall FindFirstFileW(const u16 *, void *);
DISPATCH_IMPORT int __stdcall FindNextFileW(uintptr_t, void *);
DISPATCH_IMPORT int __stdcall FindClose(uintptr_t);
DISPATCH_IMPORT u32 __stdcall GetSystemDirectoryW(u16 *, u32);
u32 __stdcall WindowsCreateString(const u16 *, u32, void **);
u32 __stdcall WindowsDeleteString(void *);
const u16 *__stdcall WindowsGetStringRawBuffer(void *, u32 *);

typedef struct { void **item; u32 count; } List;
static u16 low(u16 c) { return c >= 'A' && c <= 'Z' ? c + 32 : c; }
static int same(const u16 *a, const u16 *b, u32 n) {
    for (u32 i = 0; i < n; ++i)
        if (low(a[i]) != low(b[i])) return 0;
    return 1;
}
static u32 length(const u16 *s) {
    u32 n = 0;
    while (s[n]) ++n;
    return n;
}
static u32 push(List *list, const u16 *text, u32 n) {
    for (u32 i = 0; i < list->count; ++i) {
        u32 size;
        const u16 *old = WindowsGetStringRawBuffer(list->item[i], &size);
        if (size == n && same(old, text, n)) return 0;
    }
    if (list->count == LIMIT) return NO_MEMORY;
    if (!list->item && !(list->item = CoTaskMemAlloc(LIMIT * sizeof(void *)))) return NO_MEMORY;
    u32 err = WindowsCreateString(text, n, &list->item[list->count]);
    if (!err) ++list->count;
    return err;
}
static void drop(List *list) {
    for (u32 i = 0; i < list->count; ++i) WindowsDeleteString(list->item[i]);
    if (list->item) CoTaskMemFree(list->item);
}
// The file with the longest name that covers the namespace, if files is set.
static u32 scan(const u16 *dir, u32 n, const u16 *name, u32 size, List *files, List *below) {
    u16 path[ROOM];
    if (n + 1 + 260 >= ROOM) return INVALID;
    __builtin_memcpy(path, dir, n * 2);
    if (n && path[n - 1] != '\\' && path[n - 1] != '/') path[n++] = '\\';
    static const u16 all[] = L"*.winmd";
    __builtin_memcpy(path + n, all, sizeof all);
    Found found;
    uintptr_t h = FindFirstFileW(path, &found);
    if (h == (uintptr_t)-1) return 0;
    u32 err = 0, best = 0;
    do {
        u32 stem = length(found.name);
        if ((found.attributes & 0x10) || stem < 7) continue;
        stem -= 6;
        if (files && stem > best && stem <= size && same(found.name, name, stem) && (stem == size || name[stem] == '.')) {
            best = stem;
            __builtin_memcpy(path + n, found.name, (stem + 7) * 2);
        }
        if (below && stem > size && (!size || (found.name[size] == '.' && same(found.name, name, size)))) {
            u32 start = size ? size + 1 : 0, end = start;
            while (end < stem && found.name[end] != '.') ++end;
            if (end > start) err = push(below, found.name + start, end - start);
        }
    } while (!err && FindNextFileW(h, &found));
    FindClose(h);
    return !err && best ? push(files, path, n + best + 6) : err;
}
u32 WIN(RoResolveNamespace, 32)
RoResolveNamespace(void *name, void *directory, u32 count, void *const *directories, u32 *file_count, void ***files,
                   u32 *name_count, void ***names) {
    if (file_count) *file_count = 0;
    if (files) *files = NULL;
    if (name_count) *name_count = 0;
    if (names) *names = NULL;
    if (!file_count != !files || !name_count != !names || (!files && !names) || (count && !directories)) return INVALID;
    u32 size, n, err = 0;
    const u16 *text = WindowsGetStringRawBuffer(name, &size);
    if (size >= NAME || (!size && !names)) return INVALID;
    List found = {0}, below = {0};
    for (u32 i = 0; !err && i < count; ++i) {
        const u16 *dir = WindowsGetStringRawBuffer(directories[i], &n);
        if (n) err = scan(dir, n, text, size, files && size ? &found : NULL, names ? &below : NULL);
    }
    const u16 *dir = WindowsGetStringRawBuffer(directory, &n);
    u16 system[300];
    static const u16 sub[] = L"\\WinMetadata";
    if (!n) {
        n = GetSystemDirectoryW(system, 260);
        if (!n || n >= 260) n = 0;
        __builtin_memcpy(system + n, sub, sizeof sub);
        n += sizeof sub / 2 - 1;
        dir = system;
    }
    if (!err) err = scan(dir, n, text, size, files && size ? &found : NULL, names ? &below : NULL);
    if (!err && !found.count && !below.count) err = NAME_NOT_FOUND;
    if (err) {
        drop(&found);
        drop(&below);
        return err;
    }
    if (files) *files = found.item, *file_count = found.count;
    if (names) *names = below.item, *name_count = below.count;
    return 0;
}
