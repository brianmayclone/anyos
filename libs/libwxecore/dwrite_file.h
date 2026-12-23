// SPDX-License-Identifier: MIT
// The local DirectWrite file of the system face and the local file loader.
// Files by path are in dwrite_local.h, they have a second kind of key.
static const Guid dw_file_id = {0x739d886a,0xcef5,0x47dc,{0x87,0x69,0x1a,0x8b,0x41,0xbe,0xbb,0xb0}};
static const Guid dw_loader_id = {0x727cad4e,0xd6af,0x4c9e,{0x8a,0x08,0xd6,0x95,0xb1,0x1c,0xaa,0x49}};
static const Guid dw_local_id = {0xb2d9f3ec,0xc9fe,0x4a11,{0xa2,0xec,0xd8,0x62,0x08,0xf7,0xc0,0xa2}};
static const Guid dw_stream_id = {0x6d4865fe,0x0ab8,0x4d91,{0x8f,0x62,0x5d,0xd6,0xbe,0x34,0xa3,0xe0}};
static const void *const dw_custom_methods[6], *const dw_local_methods[7];
static const void *const dw_file_methods[6], *const dw_loader_methods[7], *const dw_stream_methods[7];
static Object dw_file = {dw_file_methods, 1, NULL};
static Object dw_loader = {dw_loader_methods, 1, NULL};
static Object dw_stream = {dw_stream_methods, 1, NULL};
static const uint16_t dw_path[] = L"C:\\Windows\\Fonts\\wxe-inter.ttf";
static const unsigned char dw_file_key[] = {'S','F','P',1};

static Hr dw_file_query(Object *o, const Guid *iid, void **out) {
    if (!out) return POINTER;
    *out = NULL;
    if (!iid) return BAD_ARG;
    if (same(iid, &unknown) || ((o == &dw_file || o->methods == dw_custom_methods) && same(iid, &dw_file_id)) ||
        (o == &dw_loader && (same(iid, &dw_loader_id) || same(iid, &dw_local_id))) ||
        ((o == &dw_stream || o->methods == dw_local_methods) && same(iid, &dw_stream_id))) return dw_return_object(o, out);
    return NO_INTERFACE;
}
static Hr dw_face_files(Object *face, unsigned *n, void **files) {
    DwSfnt *f = dw_sfnt(face);
    if (!n) return POINTER;
    unsigned capacity = files ? *n : 0;
    *n = 1;
    if (!files) return 0;
    if (!capacity) return 0x8007007a;
    return dw_return_object(f ? f->file : &dw_file, files);
}
static Hr dw_reference_key(Object *file, const void **key, unsigned *n) {
    (void)file;
    if (!key || !n) return POINTER;
    *key = dw_file_key;
    *n = sizeof dw_file_key;
    return 0;
}
static Hr dw_get_loader(Object *file, void **out) {
    (void)file;
    return dw_return_object(&dw_loader, out);
}
static Hr dw_analyze_file(Object *file, int *supported, unsigned *type, unsigned *face, unsigned *count) {
    (void)file;
    if (!supported || !type || !count) return POINTER;
    *supported = wxe_font_data(0, 0, NULL, 0) != UINT32_MAX;
    *type = *supported ? 2 : 0; // DWRITE_FONT_FILE_TYPE_TRUETYPE
    if (face) *face = *supported ? 1 : 6;
    *count = *supported;
    return *supported ? 0 : 0x88985000;
}
static int dw_known_key(const unsigned char *key, unsigned n) {
    if (!key || n != sizeof dw_file_key) return 0;
    for (unsigned i = 0; i < n; ++i) if (key[i] != dw_file_key[i]) return 0;
    return 1;
}
static unsigned dw_local_length(const void *, unsigned);
static Hr dw_open_local(const void *, Object **);
static const uint16_t *dw_local_path(const void *);
static Hr dw_key_time(Object *, const void *, unsigned, uint64_t *);
static Hr dw_open_stream(Object *o, const void *key, unsigned n, void **out) {
    (void)o;
    if (!out) return POINTER;
    *out = NULL;
    if (dw_local_length(key, n)) return dw_open_local(key, (Object **)out);
    if (!dw_known_key(key, n)) return BAD_ARG;
    return dw_return_object(&dw_stream, out);
}
static Hr dw_path_length(Object *o, const void *key, unsigned n, unsigned *len) {
    (void)o;
    if (!len) return POINTER;
    *len = dw_local_length(key, n);
    if (*len) return 0;
    if (!dw_known_key(key, n)) return BAD_ARG;
    *len = sizeof dw_path / sizeof *dw_path - 1;
    return 0;
}
static Hr dw_get_path(Object *o, const void *key, unsigned n, uint16_t *out, unsigned cap) {
    unsigned len;
    Hr hr = dw_path_length(o, key, n, &len);
    if (hr) return hr;
    if (!out) return POINTER;
    if (cap <= len) return 0x8007007a;
    const uint16_t *path = dw_local_length(key, n) ? dw_local_path(key) : dw_path;
    for (unsigned i = 0; i <= len; ++i) out[i] = path[i];
    return 0;
}
static Hr dw_stream_size(Object *o, uint64_t *out) {
    (void)o;
    if (!out) return POINTER;
    unsigned n = wxe_font_data(0, 0, NULL, 0);
    if (n == UINT32_MAX) return 0x88985000;
    *out = n;
    return 0;
}
static Hr dw_fragment(Object *o, const void **out, uint64_t offset, uint64_t size, void **ctx) {
    if (!out || !ctx) return POINTER;
    *out = *ctx = NULL;
    uint64_t limit;
    Hr hr = dw_stream_size(o, &limit);
    if (hr) return hr;
    if (offset > limit || size > limit - offset) return BAD_ARG;
    void *copy = HeapAlloc(GetProcessHeap(), 0, size ? size : 1);
    if (!copy) return NO_MEMORY;
    if (wxe_font_data(0, (unsigned)offset, copy, (unsigned)size) != size) {
        HeapFree(GetProcessHeap(), 0, copy);
        return 0x88985000;
    }
    *out = *ctx = copy;
    return 0;
}
static const void *const dw_file_methods[] = {
    dw_file_query, retain, release, dw_reference_key, dw_get_loader, dw_analyze_file
};
static const void *const dw_loader_methods[] = {
    dw_file_query, retain, release, dw_open_stream, dw_path_length, dw_get_path, dw_key_time
};
static const void *const dw_stream_methods[] = {
    dw_file_query, retain, release, dw_fragment, dw_release_table, dw_stream_size, dw_unsupported
};
