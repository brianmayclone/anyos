// SPDX-License-Identifier: MIT
// Font files of registered loaders. Custom collections may only deliver the
// installed face so far, for example via a brokered file handle; that is
// checked against the complete stream.
typedef struct {
    Object base;
    unsigned busy;
    Object *loaders[2][16];
} DwRegistry;
typedef struct {
    Object base;
    Object *loader;
    unsigned size;
    unsigned char key[];
} DwReference;

#define DW_CALL(o, slot, ...) ((Hr (*)(Object *, ##__VA_ARGS__))(o)->methods[slot])
static void dw_drop(Object *o) { DW_CALL(o, 2)(o); }
static void dw_add(Object *o) { DW_CALL(o, 1)(o); }
#include "dwrite_reference.h"
#include "dwrite_local.h"
static void dw_colors_close(Object *);
static void dw_cleanup(Object *o) {
    dw_colors_close(o);
    if (o->methods == dw_custom_methods) dw_drop(((DwReference *)o)->loader);
    if (o->methods == dw_face_methods) dw_face_close((DwSfnt *)o);
    if (o->methods == dw_local_methods) UnmapViewOfFile(((DwLocalStream *)o)->data);
    if (o->methods == dw_reference_methods) dw_drop(((DwFaceReference *)o)->file);
    if (o->methods != dw_factory) return;
    DwRegistry *r = (DwRegistry *)o;
    for (unsigned kind = 0; kind < 2; ++kind)
        for (unsigned i = 0; i < 16; ++i)
            if (r->loaders[kind][i]) dw_drop(r->loaders[kind][i]);
}

// Keep callbacks outside the registry lock. A method caller holds its
// argument live for the duration of a call, even across unregister.
static Hr dw_registry(DwRegistry *r, Object *loader, unsigned kind, int change) {
    if (!loader) return BAD_ARG;
    if (change > 0) dw_add(loader);
    while (__atomic_exchange_n(&r->busy, 1, __ATOMIC_ACQUIRE)) __builtin_ia32_pause();
    Object **slots = r->loaders[kind];
    unsigned found = 16, empty = 16;
    for (unsigned i = 0; i < 16; ++i) {
        if (slots[i] == loader) found = i;
        if (!slots[i]) empty = i;
    }
    Hr hr = 0;
    if (change > 0) {
        if (found != 16) hr = 0x88985006; // DWRITE_E_ALREADYREGISTERED
        else if (empty == 16) hr = NO_MEMORY;
        else slots[empty] = loader;
    } else if (found == 16) hr = BAD_ARG;
    else if (change < 0) slots[found] = NULL;
    __atomic_store_n(&r->busy, 0, __ATOMIC_RELEASE);
    if ((change > 0 && hr) || (change < 0 && !hr)) dw_drop(loader);
    return hr;
}
static Hr dw_add_collection(DwRegistry *r, Object *o) { return dw_registry(r, o, 0, 1); }
static Hr dw_remove_collection(DwRegistry *r, Object *o) { return dw_registry(r, o, 0, -1); }
static Hr dw_add_file(DwRegistry *r, Object *o) { return dw_registry(r, o, 1, 1); }
static Hr dw_remove_file(DwRegistry *r, Object *o) { return dw_registry(r, o, 1, -1); }

static Hr dw_check_stream(Object *stream) {
    uint64_t size;
    Hr hr = DW_CALL(stream, 5, uint64_t *)(stream, &size);
    if (hr) return hr;
    if (!size || size > 64 * 1024 * 1024 || wxe_font_data(0, 0, NULL, 0) != size)
        return 0x88985000;
    const unsigned char *data = NULL;
    void *context = NULL;
    hr = DW_CALL(stream, 3, const unsigned char **, uint64_t, uint64_t, void **)
        (stream, &data, 0, size, &context);
    if (hr) return hr;
    unsigned char *local = HeapAlloc(GetProcessHeap(), 0, size);
    if (!local) hr = NO_MEMORY;
    else {
        if (!data || wxe_font_data(0, 0, local, (unsigned)size) != size) hr = 0x88985000;
        else for (unsigned i = 0; i < size; ++i) if (local[i] != data[i]) { hr = 0x88985000; break; }
        HeapFree(GetProcessHeap(), 0, local);
    }
    DW_CALL(stream, 4, void *)(stream, context);
    return hr;
}
static Hr dw_custom_key(DwReference *ref, const void **key, unsigned *n) {
    if (!key || !n) return POINTER;
    *key = ref->key;
    *n = ref->size;
    return 0;
}
static Hr dw_custom_loader(DwReference *ref, Object **out) {
    if (!out) return POINTER;
    dw_add(ref->loader);
    *out = ref->loader;
    return 0;
}
static Hr dw_reference(DwRegistry *r, const void *key, unsigned n, Object *loader, Object **out) {
    if (!out) return POINTER;
    *out = NULL;
    if (!key || !n || n > 65536 || dw_registry(r, loader, 1, 0)) return BAD_ARG;
    DwReference *ref = create(NULL, dw_custom_methods, sizeof *ref + n);
    if (!ref) return NO_MEMORY;
    ref->size = n;
    for (unsigned i = 0; i < n; ++i) ref->key[i] = ((const unsigned char *)key)[i];
    dw_add(loader);
    ref->loader = loader;
    *out = &ref->base;
    return 0;
}
static Hr dw_collection(DwRegistry *r, Object *loader, const void *key, unsigned n, void **out) {
    if (!out) return POINTER;
    *out = NULL;
    if ((!key && n) || dw_registry(r, loader, 0, 0)) return BAD_ARG;
    Object *it = NULL;
    Hr hr = DW_CALL(loader, 3, DwRegistry *, const void *, unsigned, Object **)(loader, r, key, n, &it);
    if (hr || !it) return hr ? hr : BAD_ARG;
    int more = 0;
    hr = DW_CALL(it, 3, int *)(it, &more);
    if (!hr && more) {
        Object *file = NULL;
        hr = DW_CALL(it, 4, Object **)(it, &file);
        if (!hr && file) {
            Object *stream = NULL;
            if (file != &dw_file) hr = file->methods == dw_custom_methods ? dw_open_file(file, &stream) : 0x88985000;
            if (stream) {
                hr = dw_check_stream(stream);
                dw_drop(stream);
            }
            dw_drop(file);
        } else if (!hr) hr = BAD_ARG;
        if (!hr) hr = DW_CALL(it, 3, int *)(it, &more);
        if (!hr && more) hr = dw_unsupported();
    } else if (!hr) hr = 0x88985000;
    dw_drop(it);
    return hr ? hr : dw_return_object(&dw_own_fonts, out);
}
static const void *const dw_custom_methods[] = {
    dw_file_query, retain, release, dw_custom_key, dw_custom_loader, dw_analyze_custom
};
#undef DW_CALL
