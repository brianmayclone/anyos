// SPDX-License-Identifier: MIT
// Snapshot ordinary filesystem metadata without creating a property handler.
// A PROPVARIANT is 24 bytes long on Win64 and 16 bytes on Win32.
#ifdef _M_IX86
int API GetFileAttributesExW(const uint16_t *, unsigned, void *);
uint32_t API GetLastError(void);
#else
__declspec(dllimport) int GetFileAttributesExW(const uint16_t *, unsigned, void *);
__declspec(dllimport) uint32_t GetLastError(void);
#endif
typedef struct { Guid fmt; uint32_t pid; } FileProperty;
typedef struct {
    uint64_t type, value;
#ifndef _M_IX86
    uint64_t extra;
#endif
} FileVariant;
_Static_assert(sizeof(FileVariant) == 8 + 2 * sizeof(void *), "PROPVARIANT ABI");

uint32_t API PropVariantClear(FileVariant *); // win32/propvariant.c

typedef struct {
    const void *const *methods;
    uint32_t refs;
    uint32_t attributes[9];
} FileStore;
static const Guid store_id = {{0xeb,0x8e,0x6d,0x88,0xf2,0x8c,0x46,0x44,
                               0x8d,0x02,0xcd,0xba,0x1d,0xbd,0xcf,0x99}};
static const Guid storage_fmt = {{0x30,0xf1,0x25,0xb7,0xef,0x47,0x1a,0x10,
                                  0xa5,0xf1,0x02,0x60,0x8c,0x9e,0xeb,0xac}};
static unsigned API store_add(FileStore *self) {
    return __atomic_add_fetch(&self->refs, 1, __ATOMIC_RELAXED);
}
static unsigned API store_release(FileStore *self) {
    unsigned n = __atomic_sub_fetch(&self->refs, 1, __ATOMIC_ACQ_REL);
    if (!n) CoTaskMemFree(self);
    return n;
}
static unsigned API store_query(FileStore *self, const Guid *iid, void **out) {
    static const Guid unknown = {{[8] = 0xc0, [15] = 0x46}};
    if (!out) return BAD_PTR;
    *out = NULL;
    if (!iid) return INVALID_ARG;
    if (!equal_id(iid, &store_id) && !equal_id(iid, &unknown)) return 0x80004002;
    store_add(self);
    *out = self;
    return 0;
}
static unsigned API store_count(FileStore *self, unsigned *out) {
    (void)self;
    if (!out) return BAD_PTR;
    *out = 5;
    return 0;
}
static unsigned API store_at(FileStore *self, unsigned i, FileProperty *out) {
    (void)self;
    if (!out) return BAD_PTR;
    if (i >= 5) return INVALID_ARG;
    *out = (FileProperty){storage_fmt, 12 + i};
    return 0;
}
static unsigned API store_get(FileStore *self, const FileProperty *key, FileVariant *out) {
    if (!key || !out) return BAD_PTR;
    *out = (FileVariant){0};
    if (!equal_id(&key->fmt, &storage_fmt)) return 0;
    const uint32_t *a = self->attributes;
    switch (key->pid) {
    case 12: *out = (FileVariant){.type = 21, .value = ((uint64_t)a[7] << 32) | a[8]}; break;
    case 13: *out = (FileVariant){.type = 19, .value = a[0]}; break;
    case 14: case 15: case 16: {
        unsigned i = key->pid == 14 ? 5 : key->pid == 15 ? 1 : 3;
        *out = (FileVariant){.type = 64, .value = ((uint64_t)a[i+1] << 32) | a[i]};
        break;
    }
    }
    return 0;
}
static unsigned API store_set(FileStore *self, const FileProperty *key, const FileVariant *value) {
    (void)self; (void)key; (void)value;
    return 0x80030005; // STG_E_ACCESSDENIED
}
static unsigned API store_commit(FileStore *self) {
    (void)self;
    return 0x80030005;
}
uint32_t WIN(SHGetPropertyStoreFromParsingName, 20)
SHGetPropertyStoreFromParsingName(const uint16_t *path, void *ctx, unsigned flags,
                                  const Guid *iid, void **out) {
    static const void *const methods[] = {store_query, store_add, store_release,
        store_count, store_at, store_get, store_set, store_commit};
    if (!out) return BAD_PTR;
    *out = NULL;
    if (!path || !*path || !iid || flags & ~0x1fff) return INVALID_ARG;
    // Local filesystem attributes need no binding services. The optional
    // IBindCtx is borrowed and never retained by this snapshot.
    (void)ctx;
    if (flags & ~0xf8u) return NOT_IMPL;
    FileStore *self = CoTaskMemAlloc(sizeof *self);
    if (!self) return 0x8007000e;
    self->methods = methods;
    self->refs = 1;
    unsigned hr;
    if (!GetFileAttributesExW(path, 0, self->attributes))
        hr = 0x80070000 | (GetLastError() & 0xffff);
    else
        hr = store_query(self, iid, out);
    store_release(self);
    return hr;
}
