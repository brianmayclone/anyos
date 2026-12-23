// SPDX-License-Identifier: MIT
// Snapshot ordinary filesystem metadata without creating a property handler.
// PROPVARIANT uses an eight-byte header and a sixteen-byte payload on Win64.
__declspec(dllimport) int GetFileAttributesExW(const uint16_t *, unsigned, void *);
__declspec(dllimport) uint32_t GetLastError(void);
typedef struct { Guid fmt; uint32_t pid; } FileProperty;
typedef struct { uint64_t type, value, extra; } FileVariant;

uint32_t WIN(PropVariantClear, 4) PropVariantClear(FileVariant *v) {
    if (!v) return INVALID_ARG;
    uint16_t type = (uint16_t)v->type;
    void *data = (void *)(uintptr_t)v->value;
    switch (type) {
    case 0: case 1: case 2: case 3: case 4: case 5: case 6: case 7:
    case 10: case 11: case 14: case 16: case 17: case 18: case 19:
    case 20: case 21: case 22: case 23: case 64: // Scalars and FILETIME
        break;
    case 30: case 31: case 72: // LPSTR, LPWSTR, CLSID
        CoTaskMemFree(data);
        break;
    case 65: // BLOB has its pointer after the aligned byte count.
        CoTaskMemFree((void *)(uintptr_t)v->extra);
        break;
    case 9: case 13: case 66: case 67: case 68: case 69:
        if (data) ((Object *)data)->vt->release(data);
        break;
    default:
        // Preserve the caller's ownership for types without a destructor.
        return 0x80020008; // DISP_E_BADVARTYPE
    }
    *v = (FileVariant){0};
    return 0;
}

#ifdef _WIN64
// Copy what PropVariantClear releases. Other types are refused.
uint32_t WIN(PropVariantCopy, 8) PropVariantCopy(FileVariant *to, const FileVariant *from) {
    if (!to || !from) return INVALID_ARG;
    FileVariant copy = *from;
    const void *data = NULL;
    uint64_t bytes = 0;
    switch ((uint16_t)from->type) {
    case 0: case 1: case 2: case 3: case 4: case 5: case 6: case 7:
    case 10: case 11: case 14: case 16: case 17: case 18: case 19:
    case 20: case 21: case 22: case 23: case 64:
        break;
    case 30: // LPSTR
        for (data = (void *)from->value; data && ((const char *)data)[bytes++];) {}
        break;
    case 31: // LPWSTR
        for (data = (void *)from->value; data && ((const uint16_t *)data)[bytes++];) {}
        bytes *= 2;
        break;
    case 72: // CLSID
        data = (void *)from->value;
        bytes = 16;
        break;
    case 65: // BLOB
        data = (void *)from->extra;
        bytes = (uint32_t)from->value;
        break;
    case 9: case 13: case 66: case 67: case 68: case 69:
        if (from->value) ((Object *)from->value)->vt->add_ref((void *)from->value);
        break;
    default:
        return 0x80020008; // DISP_E_BADVARTYPE
    }
    if (data && bytes) {
        uint8_t *memory = CoTaskMemAlloc(bytes);
        if (!memory) return 0x8007000e;
        for (uint64_t i = 0; i < bytes; ++i) memory[i] = ((const uint8_t *)data)[i];
        *((uint16_t)from->type == 65 ? &copy.extra : &copy.value) = (uintptr_t)memory;
    }
    *to = copy;
    return 0;
}
#endif

typedef struct {
    const void *const *methods;
    uint32_t refs;
    uint32_t attributes[9];
} FileStore;
static const Guid store_id = {{0xeb,0x8e,0x6d,0x88,0xf2,0x8c,0x46,0x44,
                               0x8d,0x02,0xcd,0xba,0x1d,0xbd,0xcf,0x99}};
static const Guid storage_fmt = {{0x30,0xf1,0x25,0xb7,0xef,0x47,0x1a,0x10,
                                  0xa5,0xf1,0x02,0x60,0x8c,0x9e,0xeb,0xac}};
static unsigned store_add(FileStore *self) {
    return __atomic_add_fetch(&self->refs, 1, __ATOMIC_RELAXED);
}
static unsigned store_release(FileStore *self) {
    unsigned n = __atomic_sub_fetch(&self->refs, 1, __ATOMIC_ACQ_REL);
    if (!n) CoTaskMemFree(self);
    return n;
}
static unsigned store_query(FileStore *self, const Guid *iid, void **out) {
    static const Guid unknown = {{[8] = 0xc0, [15] = 0x46}};
    if (!out) return BAD_PTR;
    *out = NULL;
    if (!iid) return INVALID_ARG;
    if (!equal_id(iid, &store_id) && !equal_id(iid, &unknown)) return 0x80004002;
    store_add(self);
    *out = self;
    return 0;
}
static unsigned store_count(FileStore *self, unsigned *out) {
    (void)self;
    if (!out) return BAD_PTR;
    *out = 5;
    return 0;
}
static unsigned store_at(FileStore *self, unsigned i, FileProperty *out) {
    (void)self;
    if (!out) return BAD_PTR;
    if (i >= 5) return INVALID_ARG;
    *out = (FileProperty){storage_fmt, 12 + i};
    return 0;
}
static unsigned store_get(FileStore *self, const FileProperty *key, FileVariant *out) {
    if (!key || !out) return BAD_PTR;
    *out = (FileVariant){0};
    if (!equal_id(&key->fmt, &storage_fmt)) return 0;
    const uint32_t *a = self->attributes;
    switch (key->pid) {
    case 12: *out = (FileVariant){21, ((uint64_t)a[7] << 32) | a[8], 0}; break;
    case 13: *out = (FileVariant){19, a[0], 0}; break;
    case 14: case 15: case 16: {
        unsigned i = key->pid == 14 ? 5 : key->pid == 15 ? 1 : 3;
        *out = (FileVariant){64, ((uint64_t)a[i+1] << 32) | a[i], 0};
        break;
    }
    }
    return 0;
}
static unsigned store_set(FileStore *self, const FileProperty *key, const FileVariant *value) {
    (void)self; (void)key; (void)value;
    return 0x80030005; // STG_E_ACCESSDENIED
}
static unsigned store_commit(FileStore *self) {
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
