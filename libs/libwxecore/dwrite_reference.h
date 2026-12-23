// SPDX-License-Identifier: MIT
// Font faces of files from registered loaders, and references to them.
typedef struct { Object base; Object *file; unsigned index, simulations; } DwFaceReference;
static const Guid dw_reference_id = {0x5e7fa7ca,0xdde3,0x424c,{0x89,0xf0,0x9f,0xcd,0x6f,0xed,0x58,0xcd}};
static Hr dw_open_file(Object *file, Object **stream) {
    const void *key;
    unsigned n;
    Object *loader = NULL;
    *stream = NULL;
    Hr hr = DW_CALL(file, 3, const void **, unsigned *)(file, &key, &n);
    if (!hr) hr = DW_CALL(file, 4, Object **)(file, &loader);
    if (hr) return hr;
    hr = DW_CALL(loader, 3, const void *, unsigned, Object **)(loader, key, n, stream);
    dw_drop(loader);
    return hr || *stream ? hr : 0x88985003; // DWRITE_E_FILENOTFOUND
}
static void dw_face_close(DwSfnt *f) {
    if (f->data) DW_CALL(f->stream, 4, void *)(f->stream, f->context);
    if (f->stream) dw_drop(f->stream);
    if (f->file) dw_drop(f->file);
}
// Checks the tables that every later access depends on. OpenType fonts with
// CFF outlines are not supported.
static Hr dw_face_parse(DwSfnt *f, unsigned index) {
    SfTable all = sf_whole(f);
    f->collection = sf_u32(f, all, 0) == 0x74746366; // ttcf
    if (f->collection) {
        if (index >= sf_u32(f, all, 8) || index > f->size / 4) return BAD_ARG;
        f->directory = sf_u32(f, all, 12 + index * 4);
    } else if (index) return BAD_ARG;
    uint32_t kind = sf_u32(f, all, f->directory);
    if (kind == 0x4f54544f) return dw_unsupported(); // OTTO
    if (kind != 0x00010000 && kind != 0x74727565) return 0x88985000;
    f->index = index;
    f->head = sf_table(f, DW_HEAD);
    f->hhea = sf_table(f, DW_HHEA);
    f->hmtx = sf_table(f, SF_TAG('h','m','t','x'));
    f->cmap = sf_table(f, SF_TAG('c','m','a','p'));
    f->loca = sf_table(f, SF_TAG('l','o','c','a'));
    f->glyf = sf_table(f, SF_TAG('g','l','y','f'));
    f->os2 = sf_table(f, DW_OS2);
    f->post = sf_table(f, SF_TAG('p','o','s','t'));
    f->name = sf_table(f, SF_TAG('n','a','m','e'));
    f->em = sf_u16(f, f->head, 18);
    f->count = sf_u16(f, sf_table(f, SF_TAG('m','a','x','p')), 4);
    f->advances = sf_u16(f, f->hhea, 34);
    if (f->em < 16 || f->em > 16384 || !f->count || !f->advances || f->advances > f->count ||
        f->advances * 4 > f->hmtx.size || !f->loca.size) return 0x88985000;
    sf_charmap(f);
    return 0;
}
static Hr dw_open_face(Object *file, unsigned index, unsigned simulations, Object **out) {
    if (!out) return POINTER;
    *out = NULL;
    if (!file || simulations > 3) return BAD_ARG;
    if (simulations & 1) return dw_unsupported(); // emboldened outlines
    if (file == &dw_file && !index && !simulations) return dw_return_object(&dw_face, (void **)out);
    DwSfnt *f = create(NULL, dw_face_methods, sizeof *f);
    if (!f) return NO_MEMORY;
    dw_add(file);
    f->file = file;
    f->simulations = simulations;
    uint64_t size = 0;
    Hr hr = dw_open_file(file, &f->stream);
    if (!hr) hr = DW_CALL(f->stream, 5, uint64_t *)(f->stream, &size);
    if (!hr && (size < 12 || size > 256 * 1024 * 1024)) hr = 0x88985000;
    if (!hr) hr = DW_CALL(f->stream, 3, const uint8_t **, uint64_t, uint64_t, void **)
        (f->stream, &f->data, 0, size, &f->context);
    if (!hr && !f->data) hr = 0x88985000;
    f->size = (unsigned)size;
    if (!hr) hr = dw_face_parse(f, index);
    if (hr) { release(&f->base); return hr; }
    *out = &f->base;
    return 0;
}
static Hr dw_font_face(Object *factory, unsigned type, unsigned n, Object *const *files, unsigned index,
                       unsigned simulations, Object **out) {
    (void)factory;
    if (!out) return POINTER;
    *out = NULL;
    if (n != 1 || !files || type > 7) return BAD_ARG;
    Hr hr = dw_open_face(*files, index, simulations, out);
    if (hr || type == dw_face_type(*out)) return hr;
    dw_drop(*out);
    *out = NULL;
    return 0x88985000;
}
// DWRITE_FONT_FILE_TYPE and DWRITE_FONT_FACE_TYPE of a loader's file.
static Hr dw_analyze_custom(Object *file, int *supported, unsigned *type, unsigned *face, unsigned *count) {
    if (!supported || !type || !count) return POINTER;
    *supported = 0;
    *type = *count = 0;
    if (face) *face = 6;
    Object *stream;
    Hr hr = dw_open_file(file, &stream);
    if (hr) return hr;
    uint64_t size = 0;
    const uint8_t *data = NULL;
    void *context = NULL;
    hr = DW_CALL(stream, 5, uint64_t *)(stream, &size);
    if (!hr && size >= 12)
        hr = DW_CALL(stream, 3, const uint8_t **, uint64_t, uint64_t, void **)(stream, &data, 0, 12, &context);
    if (!hr && data) {
        uint32_t kind = __builtin_bswap32(*(const uint32_t *)data);
        int collection = kind == 0x74746366;
        if (kind == 0x00010000 || kind == 0x74727565 || collection) {
            *supported = 1;
            *type = collection ? 3 : 2;
            if (face) *face = collection ? 2 : 1;
            *count = collection ? __builtin_bswap32(((const uint32_t *)data)[2]) : 1;
        } else if (kind == 0x4f54544f) *type = 1; // CFF, not supported
        DW_CALL(stream, 4, void *)(stream, context);
    }
    dw_drop(stream);
    return hr;
}

static const void *const dw_reference_methods[17];
static Hr dw_new_reference(Object *file, unsigned index, unsigned simulations, Object **out) {
    if (!out) return POINTER;
    *out = NULL;
    if (!file || simulations > 3) return BAD_ARG;
    DwFaceReference *r = create(NULL, dw_reference_methods, sizeof *r);
    if (!r) return NO_MEMORY;
    dw_add(file);
    r->file = file;
    r->index = index;
    r->simulations = simulations;
    *out = &r->base;
    return 0;
}
static Hr dw_factory_reference(Object *factory, Object *file, unsigned index, unsigned simulations, Object **out) {
    (void)factory;
    return dw_new_reference(file, index, simulations, out);
}
static Hr dw_reference_query(Object *o, const Guid *iid, void **out) {
    if (!out) return POINTER;
    *out = NULL;
    if (!iid) return BAD_ARG;
    return same(iid, &unknown) || same(iid, &dw_reference_id) ? dw_return_object(o, out) : NO_INTERFACE;
}
static Hr dw_reference_face(DwFaceReference *r, Object **out) {
    return dw_open_face(r->file, r->index, r->simulations, out);
}
static Hr dw_reference_simulated(DwFaceReference *r, unsigned simulations, Object **out) {
    return dw_open_face(r->file, r->index, simulations, out);
}
static int dw_same_file(Object *a, Object *b) {
    const uint8_t *x, *y;
    unsigned n, m;
    Object *first = NULL, *second = NULL;
    if (a == b) return 1;
    if (DW_CALL(a, 3, const uint8_t **, unsigned *)(a, &x, &n) ||
        DW_CALL(b, 3, const uint8_t **, unsigned *)(b, &y, &m) || n != m) return 0;
    for (unsigned i = 0; i < n; ++i) if (x[i] != y[i]) return 0;
    DW_CALL(a, 4, Object **)(a, &first);
    DW_CALL(b, 4, Object **)(b, &second);
    int equal = first == second;
    if (first) dw_drop(first);
    if (second) dw_drop(second);
    return equal;
}
static int dw_reference_equals(DwFaceReference *r, DwFaceReference *other) {
    return other && other->base.methods == dw_reference_methods && r->index == other->index &&
        r->simulations == other->simulations && dw_same_file(r->file, other->file);
}
static unsigned dw_reference_index(DwFaceReference *r) { return r->index; }
static unsigned dw_reference_simulations(DwFaceReference *r) { return r->simulations; }
static Hr dw_reference_file(DwFaceReference *r, void **out) { return dw_return_object(r->file, out); }
static uint64_t dw_reference_size(DwFaceReference *r) {
    Object *stream;
    uint64_t size = 0;
    if (dw_open_file(r->file, &stream)) return 0;
    if (DW_CALL(stream, 5, uint64_t *)(stream, &size)) size = 0;
    dw_drop(stream);
    return size;
}
static Hr dw_reference_time(DwFaceReference *r, uint64_t *out) {
    if (!out) return POINTER;
    Object *stream;
    Hr hr = dw_open_file(r->file, &stream);
    if (hr) return hr;
    hr = DW_CALL(stream, 6, uint64_t *)(stream, out);
    dw_drop(stream);
    return hr;
}
static unsigned dw_reference_locality(Object *o) { (void)o; return 2; } // LOCAL
// Nothing has to be downloaded.
// Every font is local, so there is nothing to download.
static Hr dw_enqueue_text(Object *o, const uint16_t *items, unsigned n) { (void)o; (void)items; (void)n; return 0; }
static Hr dw_enqueue_part(Object *o, uint64_t offset, uint64_t size) { (void)o; (void)offset; (void)size; return 0; }
static const void *const dw_reference_methods[] = {
    dw_reference_query, retain, release, dw_reference_face, dw_reference_simulated, dw_reference_equals,
    dw_reference_index, dw_reference_simulations, dw_reference_file, dw_reference_size, dw_reference_size,
    dw_reference_time, dw_reference_locality, dw_zero, dw_enqueue_text, dw_enqueue_text, dw_enqueue_part
};
