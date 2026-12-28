// SPDX-License-Identifier: MIT
// Font files by path, IDWriteFactory::CreateFontFileReference. The local
// loader's key holds the write time and the full path. A stream maps the
// file, so that faces of large fonts only read the pages they need.
IMPORT Handle CreateFileW(const uint16_t *, unsigned, unsigned, void *, unsigned, unsigned, Handle);
IMPORT int GetFileSizeEx(Handle, uint64_t *);
IMPORT int GetFileTime(Handle, uint64_t *, uint64_t *, uint64_t *);
IMPORT Handle CreateFileMappingW(Handle, const void *, unsigned, unsigned, unsigned, const uint16_t *);
IMPORT void *MapViewOfFile(Handle, unsigned, unsigned, unsigned, size_t);
IMPORT int UnmapViewOfFile(const void *);
IMPORT int CloseHandle(Handle);
IMPORT unsigned GetFullPathNameW(const uint16_t *, unsigned, uint16_t *, uint16_t **);
IMPORT unsigned GetLastError(void);

enum { DW_NOT_FOUND = 0x88985003, DW_NO_ACCESS = 0x88985004, DW_LOCAL_KEY = 0x4c504653, DW_LONG_PATH = 32767 };
typedef struct { unsigned magic, time[2]; uint16_t path[]; } DwLocalKey;
typedef struct { Object base; const uint8_t *data; uint64_t size, time; } DwLocalStream;

// Characters of the path without its terminator, zero for a foreign key.
static unsigned dw_local_length(const void *data, unsigned n) {
    const DwLocalKey *key = data;
    if (!key || n < sizeof *key + 4 || n & 1 || key->magic != DW_LOCAL_KEY) return 0;
    unsigned len = (n - sizeof *key) / 2 - 1;
    return key->path[len] ? 0 : len;
}
static uint64_t dw_local_time(const DwLocalKey *key) { return key->time[0] | (uint64_t)key->time[1] << 32; }
static Hr dw_local_file(const uint16_t *path, Handle *file, uint64_t *time) {
    *file = CreateFileW(path, 0x80000000, 5, NULL, 3, 0x80, 0); // share read and delete
    if (*file == (Handle)-1) {
        unsigned error = GetLastError();
        return error == 2 || error == 3 ? DW_NOT_FOUND : DW_NO_ACCESS;
    }
    if (GetFileTime(*file, NULL, NULL, time)) return 0;
    CloseHandle(*file);
    return DW_NO_ACCESS;
}
static const uint16_t *dw_local_path(const void *key) { return ((const DwLocalKey *)key)->path; }
static Hr dw_open_local(const void *source, Object **out) {
    const DwLocalKey *key = source;
    Handle file;
    uint64_t time, size;
    Hr hr = dw_local_file(key->path, &file, &time);
    if (hr) return hr;
    // The reference stands for the file as it was, not for a later version.
    if (time != dw_local_time(key) || !GetFileSizeEx(file, &size)) hr = DW_NO_ACCESS;
    else if (!size) hr = 0x88985000;
    const uint8_t *data = NULL;
    if (!hr) {
        Handle mapping = CreateFileMappingW(file, NULL, 2, 0, 0, NULL); // PAGE_READONLY
        if (mapping) {
            data = MapViewOfFile(mapping, 4, 0, 0, 0); // FILE_MAP_READ
            CloseHandle(mapping);
        }
        if (!data) hr = DW_NO_ACCESS;
    }
    CloseHandle(file);
    if (hr) return hr;
    DwLocalStream *s = create(NULL, dw_local_methods, sizeof *s);
    if (!s) {
        UnmapViewOfFile(data);
        return NO_MEMORY;
    }
    s->data = data;
    s->size = size;
    s->time = time;
    *out = &s->base;
    return 0;
}
static Hr dw_local_size(DwLocalStream *s, uint64_t *out) {
    if (!out) return POINTER;
    *out = s->size;
    return 0;
}
static Hr dw_local_written(DwLocalStream *s, uint64_t *out) {
    if (!out) return POINTER;
    *out = s->time;
    return 0;
}
static Hr dw_local_fragment(DwLocalStream *s, const void **out, uint64_t offset, uint64_t size, void **ctx) {
    if (!out || !ctx) return POINTER;
    *out = *ctx = NULL;
    if (offset > s->size || size > s->size - offset) return BAD_ARG;
    *out = s->data + offset;
    return 0;
}
static void dw_local_done(Object *o, void *context) { (void)o; (void)context; }
static Hr dw_key_time(Object *o, const void *key, unsigned n, uint64_t *out) {
    (void)o;
    if (!out) return POINTER;
    if (!dw_local_length(key, n)) return dw_known_key(key, n) ? dw_unsupported() : BAD_ARG;
    *out = dw_local_time(key);
    return 0;
}
static Hr dw_file_by_path(Object *factory, const uint16_t *path, const uint64_t *time, Object **out) {
    (void)factory;
    if (!out) return POINTER;
    *out = NULL;
    if (!path || !*path) return BAD_ARG;
    unsigned cap = GetFullPathNameW(path, 0, NULL, NULL);
    if (!cap || cap > DW_LONG_PATH) return DW_NOT_FOUND;
    unsigned bytes = sizeof(DwLocalKey) + cap * 2;
    DwReference *ref = create(NULL, dw_custom_methods, sizeof *ref + bytes);
    if (!ref) return NO_MEMORY;
    retain(&dw_loader);
    ref->loader = &dw_loader;
    DwLocalKey *key = (DwLocalKey *)ref->key;
    unsigned len = GetFullPathNameW(path, cap, key->path, NULL);
    Hr hr = len && len < cap ? 0 : DW_NOT_FOUND;
    // The system face keeps its identity, also for its path.
    unsigned same_path = 0;
    while (!hr && dw_path[same_path] && key->path[same_path] == dw_path[same_path]) ++same_path;
    if (!hr && !dw_path[same_path] && !key->path[same_path]) {
        release(&ref->base);
        return dw_return_object(&dw_file, (void **)out);
    }
    uint64_t written = 0;
    if (!hr && !time) {
        Handle file;
        hr = dw_local_file(key->path, &file, &written);
        if (!hr) CloseHandle(file);
    }
    if (hr) {
        release(&ref->base);
        return hr;
    }
    if (time) __builtin_memcpy(&written, time, sizeof written);
    ref->size = sizeof *key + (len + 1) * 2;
    key->magic = DW_LOCAL_KEY;
    key->time[0] = (unsigned)written;
    key->time[1] = (unsigned)(written >> 32);
    *out = &ref->base;
    return 0;
}
static Hr dw_reference_by_path(Object *factory, const uint16_t *path, const uint64_t *time, unsigned index,
                               unsigned simulations, Object **out) {
    if (!out) return POINTER;
    Object *file;
    Hr hr = dw_file_by_path(factory, path, time, &file);
    *out = NULL;
    if (hr) return hr;
    hr = dw_new_reference(file, index, simulations, out);
    dw_drop(file);
    return hr;
}
static Object *dw_fixed_face(void) {
    static Object *kept;
    static unsigned missing;
    Object *face = __atomic_load_n(&kept, __ATOMIC_ACQUIRE), *file, *none = NULL;
    if (face || __atomic_load_n(&missing, __ATOMIC_RELAXED)) return face;
    Hr hr = dw_file_by_path(NULL, u"C:\\Windows\\Fonts\\wxe-mono.ttf", NULL, &file);
    if (!hr) {
        hr = dw_open_face(file, 0, 0, &face);
        dw_drop(file);
    }
    if (hr) {
        __atomic_store_n(&missing, 1, __ATOMIC_RELAXED);
        return NULL;
    }
    if (__atomic_compare_exchange_n(&kept, &none, face, 0, __ATOMIC_ACQ_REL, __ATOMIC_ACQUIRE)) return face;
    dw_drop(face); // another thread was faster
    return none;
}
static const void *const dw_local_methods[] = {
    dw_file_query, retain, release, dw_local_fragment, dw_local_done, dw_local_size, dw_local_written
};
