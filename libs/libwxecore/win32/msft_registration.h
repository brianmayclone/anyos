// SPDX-License-Identifier: MIT
// Load a raw type library or the default TYPELIB resource without executing
// the image. Keep the validated metadata separate from local SLTG dispatch.
#pragma once
#include "msft_library.h"
#include "resource.h"
#include "typelib_registry.h"
u32 API LoadLibraryExW(const u16 *, u32, u32);
u32 API CreateFileW(const u16 *, u32, u32, const u32 *, u32, u32, u32);
int API GetFileSizeEx(u32, int64_t *);
int API ReadFile(u32, void *, u32, u32 *, void *);
int API StringFromGUID2(const u8 *, u16 *, int);
long API RegCreateKeyExW(u32, const u16 *, u32, u16 *, u32, u32, void *, u32 *, u32 *);
long API RegSetValueExW(u32, const u16 *, u32, u32, const void *, u32);
long API RegCloseKey(u32);

typedef struct {
    LocalTypeLib base;
    MsftMetadata metadata;
    u8 *bytes;
    u32 length;
} MsftLibrary;
u32 wxe_library_type_info(const void *, u32, const void *, const void *, void **);
static u32 API msft_release(MsftLibrary *lib) {
    u32 refs = __atomic_sub_fetch(&lib->base.refs, 1, __ATOMIC_ACQ_REL);
    if (!refs) {
        free(lib->bytes);
        free(lib);
    }
    return refs;
}
static u32 API msft_info(MsftLibrary *lib, const Guid *iid, void **out) {
    if (!out) return BAD_PTR;
    *out = NULL;
    // GUID and both versions, as they start the metadata.
    struct { Guid id; u16 major, minor; } key = {lib->base.id, lib->base.major, lib->base.minor};
    return wxe_library_type_info(lib->bytes, lib->length, &key, iid, out);
}
static u32 API msft_kind(MsftLibrary *lib, u32 i, u32 *kind) {
    if (!kind) return BAD_PTR;
    if (i >= lib->base.count) return 0x8002802b;
    *kind = lib->metadata.kinds[i];
    return 0;
}
static u32 API msft_attr(MsftLibrary *lib, LibraryAttr **out) {
    if (!out) return BAD_PTR;
    *out = malloc(sizeof **out);
    if (!*out) return 0x8007000e;
    **out = lib->metadata.attr;
    return 0;
}
static void API msft_release_attr(MsftLibrary *lib, LibraryAttr *attr) {
    (void)lib;
    free(attr);
}
static u32 API msft_docs(MsftLibrary *lib, int index, u16 **name, u16 **doc, u32 *context, u16 **file) {
    if (name) *name = NULL;
    if (doc) *doc = NULL;
    if (context) *context = 0;
    if (file) *file = NULL;
    if (index != -1) return NOT_IMPL;
    if (name && !(*name = SysAllocString(lib->metadata.name))) return 0x8007000e;
    if (doc && !(*doc = SysAllocString(lib->metadata.description))) {
        if (name) { SysFreeString(*name); *name = NULL; }
        return 0x8007000e;
    }
    return 0;
}
static void *const msft_methods[13] = {
    tl_query, tl_add, msft_release, tl_count, tl_no3, msft_kind, msft_info, msft_attr, tl_no2,
    msft_docs, tl_no4, tl_no6, msft_release_attr
};

static int absolute_library(const u16 *p) {
    return p && ti_lower(p[0]) == 'c' && p[1] == ':' && (p[2] == '\\' || p[2] == '/') && p[3];
}

// On success the library owns a copy of the file or resource.
static u32 msft_read(const u16 *path, MsftLibrary *lib) {
    MsftMetadata *metadata = &lib->metadata;
    const u32 failed = 0x80029c4a; // TYPE_E_CANTLOADLIBRARY
    u32 file = CreateFileW(path, 0x80000000, 7, NULL, 3, 0, 0);
    if (file == UINT32_MAX) return failed;
    u32 magic, got;
    if (!ReadFile(file, &magic, 4, &got, NULL) || got != 4) {
        CloseHandle(file);
        return failed;
    }
    if ((magic & 0xffff) == 0x5a4d) {
        CloseHandle(file);
        u32 module = LoadLibraryExW(path, 0, 2);
        if (!module) return failed;
        Resource *r = FindResourceW(module, (const u16 *)1, L"TYPELIB");
        u32 hr = r && msft_metadata(PTR(r->address), r->length, metadata) ? 0 : failed;
        if (!hr) {
            lib->bytes = malloc(lib->length = r->length);
            if (lib->bytes) __builtin_memcpy(lib->bytes, PTR(r->address), r->length);
            else hr = 0x8007000e;
        }
        FreeLibrary(module);
        return hr;
    }
    int64_t size;
    u32 hr = failed;
    if (magic == 0x5446534d && GetFileSizeEx(file, &size) && size >= 84 && size <= 16 * 1024 * 1024) {
        u8 *bytes = malloc((u32)size);
        if (!bytes) hr = 0x8007000e;
        else {
            __builtin_memcpy(bytes, &magic, 4);
            u32 pos = 4;
            while (pos < size && ReadFile(file, bytes + pos, (u32)size - pos, &got, NULL) &&
                   got && got <= (u32)size - pos) pos += got;
            if (pos == size && msft_metadata(bytes, pos, metadata)) hr = 0;
            if (hr) free(bytes);
            else lib->bytes = bytes, lib->length = pos;
        }
    }
    CloseHandle(file);
    return hr;
}

u32 WIN(LoadTypeLib, 8) LoadTypeLib(const u16 *path, void **out) {
    if (!out) return INVALID_ARG;
    *out = NULL;
    if (!path) return INVALID_ARG;
    if (!absolute_library(path)) return 0x80029c4a;
    MsftLibrary *lib = malloc(sizeof *lib);
    if (!lib) return 0x8007000e;
    u32 hr = msft_read(path, lib);
    if (hr) { free(lib); return hr; }
    LibraryAttr *a = &lib->metadata.attr;
    lib->base = (LocalTypeLib){msft_methods, 1, a->id, a->major, a->minor, lib->metadata.count};
    *out = lib;
    return 0;
}

const void *wxe_library_bytes(const void *library, u32 *length) {
    const MsftLibrary *lib = library;
    *length = lib->length;
    return lib->bytes;
}

static u16 *msft_hex(u16 *to, u32 x) {
    if (x >= 16) to = msft_hex(to, x >> 4);
    *to++ = "0123456789abcdef"[x & 15];
    *to = 0;
    return to;
}

static int msft_write(const u16 *path, const u16 *value, u32 len) {
    u32 key;
    if (RegCreateKeyExW(0x80000000, path, 0, NULL, 0, 2, NULL, &key, NULL)) return 0;
    long err = RegSetValueExW(key, NULL, 0, 1, value, (len + 1) * sizeof(u16));
    RegCloseKey(key);
    return !err;
}

static unsigned msft_len(const u16 *s) {
    unsigned n = 0;
    while (s[n]) ++n;
    return n;
}

u32 WIN(RegisterTypeLib, 12) RegisterTypeLib(LocalTypeLib *lib, const u16 *path, const u16 *help) {
    if (!lib || !absolute_library(path)) return INVALID_ARG;
    if (lib->vt != msft_methods) return NOT_IMPL;
    const u32 error = 0x8002801c; // TYPE_E_REGISTRYACCESS
    MsftMetadata *m = &((MsftLibrary *)lib)->metadata;
    u16 key[96] = L"TypeLib\\", flags[5];
    if (StringFromGUID2(lib->id.bytes, key + 8, 39) != 39) return INVALID_ARG;
    u16 *p = key + 46;
    *p++ = '\\';
    p = msft_hex(p, lib->major);
    *p++ = '.';
    p = msft_hex(p, lib->minor);
    const u16 *name = m->description[0] ? m->description : m->name;
    if (!msft_write(key, name, msft_len(name))) return error;
    *p++ = '\\';
    __builtin_memcpy(p, L"FLAGS", sizeof L"FLAGS");
    msft_hex(flags, m->attr.flags);
    if (!msft_write(key, flags, msft_len(flags))) return error;
    unsigned n = msft_len(path);
    u16 *dir = NULL;
    if (!help) {
        unsigned end = n;
        while (end > 3 && path[end-1] != '\\' && path[end-1] != '/') --end;
        if (end > 3) --end;
        dir = malloc((end + 1) * sizeof *dir);
        if (!dir) return 0x8007000e;
        __builtin_memcpy(dir, path, end * sizeof *dir);
        dir[end] = 0;
        help = dir;
    }
    __builtin_memcpy(p, L"HELPDIR", sizeof L"HELPDIR");
    int written = msft_write(key, help, msft_len(help));
    free(dir);
    if (!written) return error;
    u16 version[16];
    u16 *dot = msft_hex(version, lib->major);
    *dot = L'.';
    msft_hex(dot + 1, lib->minor);
    if (!wxe_register_interfaces(lib, lib->id.bytes, version)) return error;
    p = msft_hex(p, m->attr.locale);
    __builtin_memcpy(p, L"\\win32", sizeof L"\\win32");
    return msft_write(key, path, n) ? 0 : error;
}

u32 API SearchPathW(const u16 *, const u16 *, const u16 *, u32, u16 *, u16 **);

u32 WIN(LoadTypeLibEx, 12) LoadTypeLibEx(const u16 *path, u32 kind, void **out) {
    if (!out) return INVALID_ARG;
    *out = NULL;
    // As on PE64, the low five bits select the registration policy.
    kind &= 0x1f;
    if (!path || kind > 2) return INVALID_ARG;
    int relative = !absolute_library(path);
    u16 full[1024];
    if (relative) {
        u32 n = SearchPathW(NULL, path, NULL, 1024, full, NULL);
        if (!n || n >= 1024) return 0x80029c4a;
        path = full;
    }
    u32 hr = LoadTypeLib(path, out);
    if (!hr && (kind == 1 || (kind == 0 && relative))) {
        hr = RegisterTypeLib(*out, path, NULL);
        if (hr) {
            msft_release(*out);
            *out = NULL;
        }
    }
    return hr;
}
