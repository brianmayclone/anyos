// SPDX-License-Identifier: MIT
// BeginUpdateResource, UpdateResource and EndUpdateResource: icons, version
// information and other resources of a program or library that lies on disk.
#include "dispatcher.h"
#include "pe_resources.h"
#define IMPORT DISPATCH_IMPORT
void *malloc(size_t);
void free(void *);
IMPORT uintptr_t __stdcall CreateFileW(const u16 *, u32, u32, const void *, u32, u32, uintptr_t);
IMPORT int __stdcall CloseHandle(uintptr_t);
IMPORT int __stdcall ReadFile(uintptr_t, void *, u32, u32 *, void *);
IMPORT int __stdcall WriteFile(uintptr_t, const void *, u32, u32 *, void *);
IMPORT int __stdcall SetEndOfFile(uintptr_t);
IMPORT u32 __stdcall SetFilePointer(uintptr_t, int, int *, u32);
int __stdcall GetFileSizeEx(uintptr_t, int64_t *);
IMPORT u32 __stdcall GetFullPathNameW(const u16 *, u32, u16 *, u16 **);
IMPORT int __stdcall MultiByteToWideChar(u32, u32, const char *, int, u16 *, int);
IMPORT u32 __stdcall GetLastError(void);
u32 __stdcall CharUpperBuffW(u16 *, u32);

enum { MAGIC = 0x44505552, MOST_TEXT = 255 }; // "RUPD"
typedef struct {
    u32 magic;
    size_t size;
    uint8_t *file; // as it was at the start
    ResourceList list;
    u16 path[]; // full, since the current directory can change
} Update;

static int fail(u32 error) {
    SetLastError(error);
    return 0;
}
static void end(Update *u) {
    wxe_resources_free(&u->list);
    free(u->file);
    u->magic = 0;
    free(u);
}
// Returns 0 or an error of Windows.
static u32 load(Update *u, int clear) {
    uintptr_t h = CreateFileW(u->path, 0xc0000000u, 1, NULL, 3, 0x80, 0);
    if (h == UINTPTR_MAX) return GetLastError();
    int64_t length = 0;
    u32 size = 0, done = 0, error = GetFileSizeEx(h, &length) ? 0 : GetLastError();
    if (!error && length >= 64 && length <= 0x7fff0000) size = (u32)length;
    if (!error && !size) error = RESOURCES_BAD_IMAGE;
    if (error) {
        CloseHandle(h);
        return error;
    }
    if (!(u->file = malloc(size))) error = RESOURCES_NO_MEMORY;
    else if (!ReadFile(h, u->file, size, &done, NULL)) error = GetLastError();
    else if (done != size) error = 38; // ERROR_HANDLE_EOF
    CloseHandle(h);
    if (error) return error;
    u->size = size;
    if (!wxe_resources_check(u->file, size)) return RESOURCES_BAD_IMAGE;
    return clear ? 0 : (u32)wxe_resources_read(u->file, size, &u->list);
}
uintptr_t WIN(BeginUpdateResourceW, 8) BeginUpdateResourceW(const u16 *path, int clear) {
    u32 n = path && *path ? GetFullPathNameW(path, 0, NULL, NULL) : 0;
    if (!n) return (uintptr_t)fail(path ? 2 : 87);
    Update *u = malloc(sizeof *u + (size_t)n * 2);
    if (!u) return (uintptr_t)fail(8);
    *u = (Update){.magic = MAGIC};
    u32 got = GetFullPathNameW(path, n, u->path, NULL), error = got && got < n ? load(u, clear) : 2;
    if (!error) return (uintptr_t)u;
    end(u);
    return (uintptr_t)fail(error);
}

// A number, "#number" or a text, which is kept in upper case.
static int read_name(const u16 *given, ResourceKey *key, u16 *text) {
    *key = (ResourceKey){NULL, (u32)(uintptr_t)given};
    if ((uintptr_t)given <= 0xffff) return 1;
    if (*given == '#') {
        u32 number = 0;
        const u16 *p = given + 1;
        for (; *p >= '0' && *p <= '9' && number <= 0xffff; ++p) number = number * 10 + (*p - '0');
        if (p == given + 1 || *p || number > 0xffff) return 0;
        key->value = number;
        return 1;
    }
    u32 n = 0;
    for (; given[n]; ++n) {
        if (n == MOST_TEXT) return 0;
        text[n] = given[n];
    }
    if (!n) return 0;
    CharUpperBuffW(text, n);
    *key = (ResourceKey){text, n};
    return 1;
}
int WIN(UpdateResourceW, 24) UpdateResourceW(uintptr_t h, const u16 *type, const u16 *name, u16 language, const void *data, u32 size) {
    Update *u = (Update *)h;
    u16 type_text[MOST_TEXT + 1], name_text[MOST_TEXT + 1];
    ResourceKey type_key, name_key;
    if (!u || u->magic != MAGIC) return fail(6);
    if (!read_name(type, &type_key, type_text) || !read_name(name, &name_key, name_text) || (!data && size)) return fail(87);
    if (!data) return wxe_resources_remove(&u->list, type_key, name_key, language) ? 1 : fail(87);
    int error = wxe_resources_set(&u->list, type_key, name_key, language, data, size);
    return error ? fail((u32)error) : 1;
}
static u32 store(uintptr_t h, const uint8_t *data, size_t size) {
    u32 done = 0;
    if (SetFilePointer(h, 0, NULL, 0) || !WriteFile(h, data, (u32)size, &done, NULL)) return GetLastError();
    if (done != size) return 112; // ERROR_DISK_FULL
    return SetEndOfFile(h) ? 0 : GetLastError();
}
int WIN(EndUpdateResourceW, 8) EndUpdateResourceW(uintptr_t h, int discard) {
    Update *u = (Update *)h;
    if (!u || u->magic != MAGIC) return fail(6);
    u32 error = 0;
    if (!discard) {
        uint8_t *result = NULL;
        size_t size = 0;
        error = (u32)wxe_resources_write(u->file, u->size, &u->list, &result, &size);
        uintptr_t file = error ? UINTPTR_MAX : CreateFileW(u->path, 0xc0000000u, 1, NULL, 3, 0x80, 0);
        if (file != UINTPTR_MAX) {
            error = store(file, result, size);
            if (error) store(file, u->file, u->size); // rather the old program than half of a new one
            if (!CloseHandle(file) && !error) error = GetLastError();
        } else if (!error) {
            error = GetLastError();
        }
        free(result);
    }
    end(u);
    return error ? fail(error) : 1;
}

// ---- With names in the code page of the system
static u16 *widen(const char *text) {
    int n = MultiByteToWideChar(0, 0, text, -1, NULL, 0);
    u16 *wide = n > 0 ? malloc((size_t)n * 2) : NULL;
    if (wide) MultiByteToWideChar(0, 0, text, -1, wide, n);
    return wide;
}
uintptr_t WIN(BeginUpdateResourceA, 8) BeginUpdateResourceA(const char *path, int clear) {
    u16 *wide = path ? widen(path) : NULL;
    if (!wide) return (uintptr_t)fail(path ? 8 : 87);
    uintptr_t h = BeginUpdateResourceW(wide, clear);
    u32 error = h ? 0 : GetLastError();
    free(wide);
    if (error) SetLastError(error);
    return h;
}
int WIN(UpdateResourceA, 24) UpdateResourceA(uintptr_t h, const char *type, const char *name, u16 language, const void *data, u32 size) {
    int own_type = (uintptr_t)type > 0xffff, own_name = (uintptr_t)name > 0xffff, done = 0;
    u16 *t = own_type ? widen(type) : (u16 *)type, *n = own_name ? widen(name) : (u16 *)name;
    u32 error = 8;
    if ((!own_type || t) && (!own_name || n)) {
        done = UpdateResourceW(h, t, n, language, data, size);
        error = done ? 0 : GetLastError();
    }
    if (own_type) free(t);
    if (own_name) free(n);
    if (error) SetLastError(error);
    return done;
}
int WIN(EndUpdateResourceA, 8) EndUpdateResourceA(uintptr_t h, int discard) { return EndUpdateResourceW(h, discard); }
