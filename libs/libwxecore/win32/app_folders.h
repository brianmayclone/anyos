// SPDX-License-Identifier: MIT
// Package-owned storage directories exposed through IStorageItem.
#pragma once
#include "../folder_paths.h"
#ifdef _M_IX86
#define STORAGE_IMPORT
#else
#define STORAGE_IMPORT __declspec(dllimport)
#endif
STORAGE_IMPORT int __stdcall CreateDirectoryW(const u16 *, const u32 *);
STORAGE_IMPORT u32 __stdcall GetFileAttributesW(const u16 *);
STORAGE_IMPORT int __stdcall GetFileAttributesExW(const u16 *, u32, void *);
STORAGE_IMPORT u32 __stdcall GetLastError(void);
#undef STORAGE_IMPORT

typedef struct {
    Object base;
    u16 path[260];
    u32 name, length;
} AppFolder;

static u32 ensure_folder(u16 *path) {
    u32 attributes = GetFileAttributesW(path);
    if (attributes == UINT32_MAX) {
        if (CreateDirectoryW(path, NULL)) return 0;
        u32 error = GetLastError();
        if (error != 183) return local_status(error ? error : 5);
        attributes = GetFileAttributesW(path);
    }
    return attributes != UINT32_MAX && (attributes & 16) ? 0 : 0x8007010b;
}
static u32 app_folder(const u16 *leaf, void **out) {
    if (!out) return POINTER;
    *out = NULL;
    u16 family[65];
    u32 n = 65;
    int err = GetCurrentPackageFamilyName(&n, family);
    if (err) return local_status(err);
    if (!package_family_split(family)) return BAD_ARG;
    u16 own[260];
    const u16 *parts[] = {folder_path(28, own), L"Packages", family, leaf};
    AppFolder *folder = malloc(sizeof *folder);
    if (!folder) return NOMEM;
    folder->base = (Object){methods(STORAGE_FOLDER), 1, STORAGE_FOLDER, NULL, NULL};
    u16 *path = folder->path;
    u32 pos = 0;
    for (unsigned i = 0; i < 4; ++i) {
        if (i) path[pos++] = '\\';
        folder->name = pos;
        for (const u16 *s = parts[i]; *s; ++s) {
            if (pos >= 258) {
                free(folder);
                return BAD_ARG;
            }
            path[pos++] = *s;
        }
        path[pos] = 0;
        u32 status = ensure_folder(path);
        if (status) {
            free(folder);
            return status;
        }
    }
    folder->length = pos;
    *out = folder;
    return 0;
}
static u32 __stdcall cache_folder(Object *o, void **out) {
    (void)o;
    return app_folder(L"LocalCache", out);
}
static u32 __stdcall local_folder(Object *o, void **out) {
    (void)o;
    return app_folder(L"LocalState", out);
}
static u32 __stdcall temp_folder(Object *o, void **out) {
    (void)o;
    return app_folder(L"TempState", out);
}
static u32 __stdcall item_path(Object *o, void **out) {
    AppFolder *f = (AppFolder *)o->snapshot;
    return out ? WindowsCreateString(f->path, f->length, out) : POINTER;
}
static u32 __stdcall item_name(Object *o, void **out) {
    AppFolder *f = (AppFolder *)o->snapshot;
    return out ? WindowsCreateString(f->path + f->name, f->length - f->name, out) : POINTER;
}
static u32 __stdcall item_attributes(Object *o, u32 *out) {
    if (!out) return POINTER;
    u32 attributes = GetFileAttributesW(((AppFolder *)o->snapshot)->path);
    if (attributes == UINT32_MAX) return 0x80070002;
    *out = attributes & 0x4231;
    return 0;
}
static u32 __stdcall item_date(Object *o, int64_t *out) {
    if (!out) return POINTER;
    u32 data[9];
    if (!GetFileAttributesExW(((AppFolder *)o->snapshot)->path, 0, data))
        return 0x80070002;
    __builtin_memcpy(out, data + 1, sizeof *out);
    return 0;
}
static u32 __stdcall item_type(Object *o, u32 type, u8 *out) {
    (void)o;
    if (!out) return POINTER;
    *out = (type & 2) != 0;
    return 0;
}
