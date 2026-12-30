// SPDX-License-Identifier: MIT
// Font collections with the files of a program, for example the web fonts of
// Chromium. The collection owns the faces, families and fonts only refer to it.
typedef struct { Object *face; Object *names; unsigned family; } DwCollectedFace;
typedef struct {
    Object base;
    unsigned count, families, room;
    DwCollectedFace *faces;
} DwCollected;
// A family, a list of fonts or, with the number of its face, a font.
typedef struct { Object base; DwCollected *owner; unsigned count, faces[]; } DwCollectedPart;
static const void *const dw_collected_methods[7], *const dw_collected_family[9], *const dw_collected_list[6];
static const void *const dw_collected_font[24];

static void dw_collected_close(Object *o) {
    if (o->methods == dw_collected_family || o->methods == dw_collected_list || o->methods == dw_collected_font)
        dw_drop(&((DwCollectedPart *)o)->owner->base);
    if (o->methods != dw_collected_methods) return;
    DwCollected *c = (DwCollected *)o;
    for (unsigned i = 0; i < c->count; ++i) {
        dw_drop(c->faces[i].face);
        dw_drop(c->faces[i].names);
    }
    if (c->faces) HeapFree(GetProcessHeap(), 0, c->faces);
}
static Object *dw_collected_face(Object *o) {
    if (o->methods != dw_collected_font) return NULL;
    DwCollectedPart *p = (DwCollectedPart *)o;
    return p->owner->faces[p->faces[0]].face;
}
static Hr dw_collected_part(DwCollected *c, const void *const *methods, unsigned count, DwCollectedPart **out) {
    DwCollectedPart *p = create(NULL, methods, sizeof *p + count * sizeof *p->faces);
    if (!p) return NO_MEMORY;
    dw_add(&c->base);
    p->owner = c;
    p->count = count;
    *out = p;
    return 0;
}
static Hr dw_collected_query(Object *o, const Guid *iid, void **out) {
    if (!out) return POINTER;
    *out = NULL;
    if (!iid) return BAD_ARG;
    const void *const *m = o->methods;
    int family = m == dw_collected_family;
    return same(iid, &unknown) || (m == dw_collected_methods && same(iid, &dw_fonts_id)) ||
        (family && same(iid, &dw_family_id)) || ((family || m == dw_collected_list) && same(iid, &dw_list_id)) ||
        (m == dw_collected_font && (same(iid, &dw_font_id) || same(iid, &dw_font1_id) || same(iid, &dw_font3_id)))
        ? dw_return_object(o, out) : NO_INTERFACE;
}
static Hr dw_collected_name(Object *names, uint16_t out[256]) {
    return DW_CALL(names, 8, unsigned, uint16_t *, unsigned)(names, 0, out, 256);
}
// Takes over the reference of the face. Faces of one family share its name.
static Hr dw_collected_add(DwCollected *c, Object *face) {
    uint16_t name[256], other[256];
    Object *names = NULL;
    Hr hr = 0;
    if (c->count == c->room) {
        unsigned room = c->room ? c->room * 2 : 4;
        DwCollectedFace *grown = HeapAlloc(GetProcessHeap(), 0, room * sizeof *grown);
        if (!grown) hr = NO_MEMORY;
        else {
            for (unsigned i = 0; i < c->count; ++i) grown[i] = c->faces[i];
            if (c->faces) HeapFree(GetProcessHeap(), 0, c->faces);
            c->faces = grown;
            c->room = room;
        }
    }
    if (!hr) hr = dw_face_family(face, (void **)&names);
    if (hr) { dw_drop(face); return hr; }
    unsigned family = c->families;
    if (!dw_collected_name(names, name))
        for (unsigned i = 0; i < c->count && family == c->families; ++i)
            if (!dw_collected_name(c->faces[i].names, other) && dw_name_is(name, other)) family = c->faces[i].family;
    if (family == c->families) ++c->families;
    c->faces[c->count++] = (DwCollectedFace){face, names, family};
    return 0;
}

static unsigned dw_collected_families(DwCollected *c) { return c->families; }
static Hr dw_collected_get_family(DwCollected *c, unsigned index, void **out) {
    if (!out) return POINTER;
    *out = NULL;
    if (index >= c->families) return BAD_ARG;
    unsigned n = 0;
    for (unsigned i = 0; i < c->count; ++i) n += c->faces[i].family == index;
    DwCollectedPart *p;
    Hr hr = dw_collected_part(c, dw_collected_family, n, &p);
    if (hr) return hr;
    n = 0;
    for (unsigned i = 0; i < c->count; ++i) if (c->faces[i].family == index) p->faces[n++] = i;
    *out = p;
    return 0;
}
static Hr dw_collected_find(DwCollected *c, const uint16_t *name, unsigned *index, int *exists) {
    if (!name || !index || !exists) return BAD_ARG;
    uint16_t known[256];
    *index = UINT32_MAX;
    *exists = 0;
    for (unsigned i = 0; i < c->count; ++i) {
        if (dw_collected_name(c->faces[i].names, known) || !dw_name_is(name, known)) continue;
        *index = c->faces[i].family;
        *exists = 1;
        break;
    }
    return 0;
}
static Hr dw_collected_new_font(DwCollected *c, unsigned face, void **out) {
    DwCollectedPart *p;
    Hr hr = dw_collected_part(c, dw_collected_font, 1, &p);
    if (hr) return hr;
    p->faces[0] = face;
    *out = p;
    return 0;
}
static Hr dw_collected_by_face(DwCollected *c, Object *face, void **out) {
    if (!out) return POINTER;
    *out = NULL;
    if (!face) return BAD_ARG;
    for (unsigned i = 0; i < c->count; ++i)
        if (c->faces[i].face == face) return dw_collected_new_font(c, i, out);
    return 0x88985002; // DWRITE_E_NOFONT
}
static const void *const dw_collected_methods[] = {
    dw_collected_query, retain, release, dw_collected_families, dw_collected_get_family, dw_collected_find,
    dw_collected_by_face
};

static Hr dw_collected_owner(DwCollectedPart *p, void **out) { return dw_return_object(&p->owner->base, out); }
static unsigned dw_collected_count(DwCollectedPart *p) { return p->count; }
static Hr dw_collected_get_font(DwCollectedPart *p, unsigned index, void **out) {
    if (!out) return POINTER;
    *out = NULL;
    return index < p->count ? dw_collected_new_font(p->owner, p->faces[index], out) : BAD_ARG;
}
static Hr dw_collected_names(DwCollectedPart *p, void **out) {
    return dw_return_object(p->owner->faces[p->faces[0]].names, out);
}
static unsigned dw_apart(unsigned a, unsigned b) { return a > b ? a - b : b - a; }
// The width counts most, then the style, then the weight.
static Hr dw_collected_matching(DwCollectedPart *p, unsigned weight, unsigned stretch, unsigned style, void **out) {
    if (!out) return POINTER;
    *out = NULL;
    if (!weight || weight > 999 || stretch > 9 || style > 2) return BAD_ARG;
    DwCollectedPart *list;
    Hr hr = dw_collected_part(p->owner, dw_collected_list, p->count, &list);
    if (hr) return hr;
    uint64_t before = 0;
    for (unsigned done = 0; done < p->count; ++done) {
        uint64_t best = UINT64_MAX;
        unsigned found = 0;
        for (unsigned i = 0; i < p->count; ++i) {
            Object *face = p->owner->faces[p->faces[i]].face;
            unsigned slant = dw_face_style(face);
            unsigned far = dw_apart(dw_face_stretch(face), stretch ? stretch : 5) * 4 +
                (slant == style ? 0 : slant && style ? 1 : 2);
            far = far * 1024 + dw_apart(dw_face_weight(face), weight);
            // Break ties by the full family index, even for large collections.
            uint64_t rank = ((uint64_t)far << 32) | i;
            if (rank < best && (!done || rank > before)) { best = rank; found = i; }
        }
        before = best;
        list->faces[done] = p->faces[found];
    }
    *out = list;
    return 0;
}
static Hr dw_collected_match(DwCollectedPart *p, unsigned weight, unsigned stretch, unsigned style, void **out) {
    DwCollectedPart *list;
    if (!out) return POINTER;
    *out = NULL;
    Hr hr = dw_collected_matching(p, weight, stretch, style, (void **)&list);
    if (hr) return hr;
    hr = dw_collected_get_font(list, 0, out);
    dw_drop(&list->base);
    return hr;
}
static const void *const dw_collected_family[] = {
    dw_collected_query, retain, release, dw_collected_owner, dw_collected_count, dw_collected_get_font,
    dw_collected_names, dw_collected_match, dw_collected_matching
};
static const void *const dw_collected_list[] = {
    dw_collected_query, retain, release, dw_collected_owner, dw_collected_count, dw_collected_get_font
};

static Hr dw_collected_parent(DwCollectedPart *p, void **out) {
    return dw_collected_get_family(p->owner, p->owner->faces[p->faces[0]].family, out);
}
static unsigned dw_collected_weight(Object *o) { return dw_face_weight(dw_collected_face(o)); }
static unsigned dw_collected_stretch(Object *o) { return dw_face_stretch(dw_collected_face(o)); }
static unsigned dw_collected_style(Object *o) { return dw_face_style(dw_collected_face(o)); }
static int dw_collected_symbol(Object *o) { return dw_face_symbol(dw_collected_face(o)); }
static unsigned dw_collected_simulations(Object *o) { return dw_face_simulations(dw_collected_face(o)); }
static Hr dw_collected_styles(Object *o, void **out) { return dw_face_names(dw_collected_face(o), out); }
static Hr dw_collected_info(Object *o, unsigned what, void **out, int *exists) {
    return dw_face_info(dw_collected_face(o), what, out, exists);
}
static int dw_collected_equals(Object *o, Object *other) {
    return other && dw_collected_face(o) == dw_collected_face(other);
}
static const void *const dw_collected_font[] = {
    dw_collected_query, retain, release, dw_collected_parent, dw_collected_weight, dw_collected_stretch,
    dw_collected_style, dw_collected_symbol, dw_collected_styles, dw_collected_info, dw_collected_simulations,
    dw_font_metrics, dw_has_character, dw_create_face,
    // IDWriteFont1 to 3
    dw_font1_metrics, dw_font1_panose, dw_font1_ranges, dw_font1_monospaced, dw_font2_color,
    dw_create_face, dw_collected_equals, dw_font3_reference, dw_font3_has, dw_font3_locality
};

// All faces of one file of the program.
static Hr dw_collected_file(DwCollected *c, Object *file) {
    int supported = 0;
    unsigned type = 0, kind = 0, faces = 0;
    Hr hr = DW_CALL(file, 5, int *, unsigned *, unsigned *, unsigned *)(file, &supported, &type, &kind, &faces);
    if (hr) return hr;
    if (!supported || !faces) return 0x88985000; // DWRITE_E_FILEFORMAT
    for (unsigned i = 0; i < faces && !hr; ++i) {
        Object *face;
        hr = dw_open_face(file, i, 0, &face);
        if (!hr) hr = dw_collected_add(c, face);
    }
    return hr;
}
