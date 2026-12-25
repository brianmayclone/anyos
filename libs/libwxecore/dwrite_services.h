// SPDX-License-Identifier: MIT
// Win64 DirectWrite GDI interop and text analysis. Use the same memory DCs
// as ordinary GDI clients. Unimplemented operations return E_NOTIMPL.
static const Guid dw_interop_id = {0x1edd9491,0x9853,0x4299,{0x89,0x8f,0x64,0x32,0x98,0x3b,0x6f,0x3a}};
static const Guid dw_bitmap_id = {0x5e5a32a3,0x8dff,0x4773,{0x9f,0xf6,0x06,0x96,0xea,0xb7,0x72,0x67}};
static const Guid dw_analyzer_id = {0xb7e6163e,0x7f46,0x43b4,{0x84,0xb3,0xe4,0xe6,0x24,0x9c,0x36,0x5d}};
static const Guid dw_analyzer1_id = {0x80dad800,0xe21f,0x4e83,{0x96,0xce,0xbf,0xcc,0xe5,0x00,0xdb,0x7c}};
static const Guid dw_interop1_id = {0x4556be70,0x3abd,0x4f70,{0x90,0xbe,0x42,0x17,0x80,0xa6,0xf5,0x15}};
static const void *const dw_interop[12], *const dw_bitmap[11], *const dw_analyzer[19];

static Hr dw_service_query(Object *o, const Guid *iid, void **out) {
    if (!out) return POINTER;
    *out = NULL;
    if (!iid) return BAD_ARG;
    const Guid *type = o->methods == dw_interop ? &dw_interop_id :
                       o->methods == dw_bitmap ? &dw_bitmap_id : &dw_analyzer_id;
    if (!same(iid, &unknown) && !same(iid, type) &&
        !(o->methods == dw_analyzer && same(iid, &dw_analyzer1_id)) &&
        !(o->methods == dw_interop && same(iid, &dw_interop1_id))) return NO_INTERFACE;
    *out = o;
    retain(o);
    return 0;
}

typedef struct {
    Object base;
    Handle dc, bitmap;
    Size size;
    Matrix transform;
    float scale;
} DwBitmap;

static unsigned dw_bitmap_release(DwBitmap *b) {
    unsigned refs = __atomic_sub_fetch(&b->base.refs, 1, __ATOMIC_ACQ_REL);
    if (!refs) {
        if (b->dc) DeleteDC(b->dc);
        if (b->bitmap) DeleteObject(b->bitmap);
        HeapFree(GetProcessHeap(), 0, b);
    }
    return refs;
}
static Hr dw_bitmap_resize(DwBitmap *b, unsigned w, unsigned h) {
    if (w > MAX_EDGE || h > MAX_EDGE) return BAD_ARG;
    Handle bitmap = CreateCompatibleBitmap(b->dc, w ? w : 1, h ? h : 1);
    if (!bitmap) return NO_MEMORY;
    if (!SelectObject(b->dc, bitmap)) {
        DeleteObject(bitmap);
        return LOST;
    }
    if (b->bitmap) DeleteObject(b->bitmap);
    b->bitmap = bitmap;
    b->size = (Size){w, h};
    return 0;
}
static Handle dw_bitmap_dc(DwBitmap *b) { return b->dc; }
static float dw_bitmap_scale(DwBitmap *b) { return b->scale; }
static Hr dw_bitmap_set_scale(DwBitmap *b, float scale) {
    if (!(scale > 0) || !__builtin_isfinite(scale)) return BAD_ARG;
    b->scale = scale;
    return 0;
}
static Hr dw_bitmap_get_transform(DwBitmap *b, Matrix *out) {
    if (!out) return POINTER;
    *out = b->transform;
    return 0;
}
static Hr dw_bitmap_set_transform(DwBitmap *b, const Matrix *m) {
    b->transform = m ? *m : (Matrix){1,0,0,1,0,0};
    return 0;
}
static Hr dw_bitmap_get_size(DwBitmap *b, Size *out) {
    if (!out) return POINTER;
    *out = b->size;
    return 0;
}
static const void *const dw_bitmap[] = {
    dw_service_query, retain, dw_bitmap_release, DW_NO(8), dw_bitmap_dc,
    dw_bitmap_scale, dw_bitmap_set_scale, dw_bitmap_get_transform, dw_bitmap_set_transform,
    dw_bitmap_get_size, dw_bitmap_resize
};

static Hr dw_new_bitmap(Object *o, Handle dc, unsigned w, unsigned h, DwBitmap **out) {
    (void)o;
    if (!out) return POINTER;
    *out = NULL;
    DwBitmap *b = create(NULL, dw_bitmap, sizeof *b);
    if (!b) return NO_MEMORY;
    b->dc = CreateCompatibleDC(dc);
    Hr status = b->dc ? dw_bitmap_resize(b, w, h) : NO_MEMORY;
    if (status) {
        dw_bitmap_release(b);
        return status;
    }
    b->scale = GetDpiForSystem() / 96.f;
    dw_bitmap_set_transform(b, NULL);
    *out = b;
    return 0;
}
#include "dwrite_logfont.h"
static const void *const dw_interop[] = {
    dw_service_query, retain, release, dw_font_from_logfont, dw_font_to_logfont, dw_face_to_logfont,
    dw_face_from_dc, dw_new_bitmap,
    dw_font_from_logfont1, dw_font_signature, dw_font_signature, dw_fonts_by_logfont
};
static Hr dw_get_interop(Object *factory, void **out) {
    (void)factory;
    if (!out) return POINTER;
    static Object shared = {dw_interop, 1, NULL};
    retain(&shared);
    *out = &shared;
    return 0;
}

// IDWriteTextAnalyzer1::GetGlyphOrientationTransform rotates clockwise in
// screen coordinates. Sideways glyphs already carry a quarter turn.
static Hr dw_orientation(Object *o, unsigned angle, int sideways, Matrix *out) {
    (void)o;
    if (!out) return POINTER;
    if (angle > 3) return BAD_ARG;
    static const Matrix rotations[] = {
        {1,0,0,1,0,0}, {0,1,-1,0,0,0}, {-1,0,0,-1,0,0}, {0,-1,1,0,0,0}
    };
    *out = rotations[(angle + !!sideways) & 3];
    return 0;
}

// Forward the source's contiguous number substitution runs to the sink. A
// run without a substitution is not reported, sinks rely on an object.
static Hr dw_numbers(Object *o, Object *source, unsigned pos, unsigned len, Object *sink) {
    (void)o;
    if (!source || !sink || len > UINT32_MAX - pos) return BAD_ARG;
    typedef Hr (*Read)(Object *, unsigned, unsigned *, Object **);
    typedef Hr (*Write)(Object *, unsigned, unsigned, Object *);
    while (len) {
        Object *sub = NULL;
        unsigned n = 0;
        Hr hr = ((Read)source->methods[7])(source, pos, &n, &sub);
        if ((int32_t)hr < 0) return hr;
        if (n > len) n = len;
        if (!n) hr = BAD_ARG;
        else if (sub) hr = ((Write)sink->methods[6])(sink, pos, n, sub);
        if (sub) ((unsigned (*)(Object *))sub->methods[2])(sub);
        if ((int32_t)hr < 0) return hr;
        len -= n;
        pos += n;
    }
    return 0;
}
// AnalyzeVerticalGlyphOrientation needs a face with vertical metrics.
static const void *const dw_analyzer[] = {
    dw_service_query, retain, release, dw_analyze_script, dw_analyze_bidi, dw_numbers,
    dw_analyze_breaks, dw_get_glyphs, dw_place, dw_place_gdi,
    dw_spacing, dw_baseline, DW_NO(5), dw_orientation, dw_script_properties,
    dw_complexity, dw_opportunities, dw_justify, dw_justified_glyphs
};
static Hr dw_create_analyzer(Object *factory, void **out) {
    (void)factory;
    if (!out) return POINTER;
    *out = create(NULL, dw_analyzer, sizeof(Object));
    return *out ? 0 : NO_MEMORY;
}
