// SPDX-License-Identifier: MIT
// IDWriteGdiInterop and IDWriteGdiInterop1: fonts and faces by GDI description
// and back. Office uses GDI names only if IDWriteGdiInterop1 exists.
typedef struct {
    int32_t height, width, escapement, orientation, weight;
    uint8_t italic, underline, strike, charset, precision, clipping, quality, pitch;
    uint16_t face[32];
} DwLogFont;
_Static_assert(sizeof(DwLogFont) == 92, "LOGFONTW ABI");

// GDI gives the weights of a family that go beyond regular and bold names of
// their own, for example "Segoe UI Semibold". DirectWrite has one family.
static Object *dw_gdi_font(const uint16_t *name) {
    static const uint16_t *const weighted[] = {
        u"Segoe UI Light", u"Segoe UI Semilight", u"Segoe UI Semibold", u"Segoe UI Black",
    };
    unsigned index;
    int found = 0;
    dw_find_name(&dw_fonts, name, &index, &found);
    for (unsigned i = 0; i < sizeof weighted / sizeof *weighted && !found; i++)
        if ((found = dw_name_is(name, weighted[i]))) index = DW_SEGOE;
    return found ? &dw_installed[index].font : NULL;
}
static void dw_logfont_name(const DwLogFont *lf, uint16_t name[33]) {
    for (unsigned i = 0; i < 32; i++) name[i] = lf->face[i];
    name[32] = 0; // a name of 32 characters has no terminator
}
// The family of a collection that the program implements itself.
static Hr dw_font_in(Object *collection, const uint16_t *name, const DwLogFont *lf, void **out) {
    Object *family = NULL;
    unsigned index = 0;
    int found = 0;
    Hr hr = ((Hr (*)(Object *, const uint16_t *, unsigned *, int *))collection->methods[5])
        (collection, name, &index, &found);
    if (hr) return hr;
    if (!found) return 0x88985002; // DWRITE_E_NOFONT
    hr = ((Hr (*)(Object *, unsigned, Object **))collection->methods[4])(collection, index, &family);
    if (hr) return hr;
    unsigned weight = lf->weight > 0 && lf->weight < 1000 ? (unsigned)lf->weight : 400;
    hr = ((Hr (*)(Object *, unsigned, unsigned, unsigned, void **))family->methods[7])
        (family, weight, 5, lf->italic ? 2 : 0, out);
    dw_com_drop(family);
    return hr;
}
static Hr dw_font_from_logfont1(Object *o, const DwLogFont *lf, Object *collection, void **out) {
    (void)o;
    if (!out) return POINTER;
    *out = NULL;
    if (!lf) return BAD_ARG;
    uint16_t name[33];
    dw_logfont_name(lf, name);
    if (collection && !dw_is_system(collection)) return dw_font_in(collection, name, lf, out);
    Object *font = dw_gdi_font(name);
    return font ? dw_return_object(font, out) : 0x88985002; // DWRITE_E_NOFONT
}
static Hr dw_font_from_logfont(Object *o, const DwLogFont *lf, void **out) {
    return dw_font_from_logfont1(o, lf, NULL, out);
}
static void dw_system_logfont(DwLogFont *lf, unsigned entry) {
    const uint16_t *name = dw_family_names[entry];
    __builtin_memset(lf, 0, sizeof *lf);
    lf->weight = (int32_t)dw_normal_weight(NULL);
    lf->charset = 1; // DEFAULT_CHARSET
    if (entry >= DW_FIXED) lf->pitch = 0x31; // FIXED_PITCH | FF_MODERN
    for (unsigned i = 0; name[i]; i++) lf->face[i] = name[i];
}
static Hr dw_font_to_logfont(Object *o, Object *font, DwLogFont *lf, int *installed) {
    (void)o;
    if (!lf || !installed) return POINTER;
    *installed = 0;
    if (!font) return BAD_ARG;
    if (!dw_is_installed(font)) return dw_unsupported(); // a font of the program
    dw_system_logfont(lf, dw_entry(font));
    *installed = 1;
    return 0;
}
static Hr dw_face_to_logfont(Object *o, Object *face, DwLogFont *lf) {
    (void)o;
    if (!lf) return POINTER;
    if (!face) return BAD_ARG;
    unsigned entry = face == &dw_face ? 0 : DW_FIXED;
    if (entry && (!dw_sfnt(face) || face != dw_fixed_face())) return dw_unsupported(); // a font file of the program
    dw_system_logfont(lf, entry);
    return 0;
}

typedef struct { uint32_t unicode[4], pages[2]; } DwSignature;
_Static_assert(sizeof(DwSignature) == 24, "FONTSIGNATURE ABI");
static uint32_t dw_big32(const uint8_t *p) {
    return (uint32_t)p[0] << 24 | (uint32_t)p[1] << 16 | (uint32_t)p[2] << 8 | p[3];
}
// Both overloads of GetFontSignature: the argument is a font or a face.
static Hr dw_font_signature(Object *o, Object *source, DwSignature *out) {
    (void)o;
    if (!out) return POINTER;
    __builtin_memset(out, 0, sizeof *out);
    if (!source) return BAD_ARG;
    Object *font = NULL, *face = NULL;
    Hr hr = 0;
    if (!((Hr (*)(Object *, const Guid *, Object **))source->methods[0])(source, &dw_font_id, &font) && font) {
        hr = ((Hr (*)(Object *, Object **))font->methods[13])(font, &face);
        dw_com_drop(font);
        if (hr) return hr;
    } else dw_add(face = source);
    const uint8_t *table = NULL;
    unsigned size = 0;
    void *ctx = NULL;
    int exists = 0;
    hr = ((Hr (*)(Object *, uint32_t, const uint8_t **, unsigned *, void **, int *))face->methods[12])
        (face, 0x322f534f, &table, &size, &ctx, &exists); // "OS/2"
    if (!hr && exists) {
        for (unsigned i = 0; i < 4 && 46 + 4 * i <= size; i++) out->unicode[i] = dw_big32(table + 42 + 4 * i);
        for (unsigned i = 0; i < 2 && 82 + 4 * i <= size; i++) out->pages[i] = dw_big32(table + 78 + 4 * i);
        out->unicode[3] |= 0x80000000u; // marks a Unicode signature, as in GDI
        ((void (*)(Object *, void *))face->methods[13])(face, ctx);
    }
    dw_com_drop(face);
    return hr;
}
static Hr dw_fonts_by_logfont(Object *o, const DwLogFont *lf, Object *set, void **out) {
    (void)o;
    if (!out) return POINTER;
    *out = NULL;
    if (!lf || !set) return BAD_ARG;
    if (set != &dw_set && set != &dw_no_set) return dw_unsupported(); // a set of the program
    uint16_t name[33];
    dw_logfont_name(lf, name);
    return dw_return_object(set == &dw_set && dw_gdi_font(name) ? &dw_set : &dw_no_set, out);
}

#ifndef DW_NO_GDI
// GDI enumerates the same system collection, including its logical aliases.
// Never call the program while holding or selecting a font on its DC.
int wxe_has_fixed_face(void) { return dw_fixed_face() != NULL; }
const uint16_t *wxe_family_name(unsigned index, const uint16_t *filter, int *fixed) {
    if (*filter) {
        int found = 0;
        if (index || dw_find_name(&dw_fonts, filter, &index, &found) || !found) return NULL;
    } else if (index >= dw_family_count(&dw_fonts)) return NULL;
    *fixed = index >= DW_FIXED;
    return dw_family_names[index];
}
void wxe_gdi_signature(int fixed, uint32_t *out) {
    DwSignature signature;
    dw_font_signature(NULL, fixed ? dw_fixed_face() : &dw_face, &signature);
    __builtin_memcpy(out, &signature, sizeof signature);
}
#endif
