// SPDX-License-Identifier: MIT
// The same default TrueType family exposed by EnumFontFamiliesExW.
// Immutable system objects keep one permanent process reference each.
static const Guid dw_font_id = {0xacd16696,0x8c14,0x4f5d,{0x87,0x7e,0xfe,0x3f,0xc1,0xd3,0x27,0x37}};
static const Guid dw_fonts_id = {0xa84cee02,0x3eea,0x4eee,{0xa8,0x27,0x87,0xc1,0xa0,0x2a,0x0f,0xcc}};
static const Guid dw_list_id = {0x1a0d8438,0x1d97,0x4ec1,{0xae,0xf9,0xa2,0xfb,0x86,0xed,0x6a,0xcb}};
static const Guid dw_family_id = {0xda20d8ef,0x812a,0x4c43,{0x98,0x02,0x62,0xec,0x4a,0xbd,0x7a,0xdd}};
static const Guid dw_strings_id = {0x08256209,0x099a,0x4b34,{0xb8,0x6d,0xc2,0x2b,0x11,0x0e,0x77,0x71}};
static const void *const dw_fonts_methods[13], *const dw_family_methods[14], *const dw_strings_methods[9];
static const void *const dw_font_methods[24];
static const Guid dw_font1_id = {0xacd16696,0x8c14,0x4f5d,{0x87,0x7e,0xfe,0x3f,0xc1,0xd3,0x27,0x38}};
// IDWriteFont2 and IDWriteFont3 share one identifier in the Windows SDK.
static const Guid dw_font3_id = {0x29748ed6,0x8c9c,0x4a6a,{0xbe,0x0b,0xd9,0x12,0xe8,0x53,0x89,0x44}};
static const Guid dw_fonts1_id = {0x53585141,0xd9f8,0x4095,{0x83,0x21,0xd7,0x3c,0xf6,0xbd,0x11,0x6c}};
static const Guid dw_set_id = {0x53585141,0xd9f8,0x4095,{0x83,0x21,0xd7,0x3c,0xf6,0xbd,0x11,0x6b}};
static const Guid dw_family1_id = {0xda20d8ef,0x812a,0x4c43,{0x98,0x02,0x62,0xec,0x4a,0xbd,0x7a,0xdf}};
static const Guid dw_fonts2_id = {0x514039c6,0x4617,0x4064,{0xbf,0x8b,0x92,0xea,0x83,0xe5,0x06,0xe0}};
static const Guid dw_family2_id = {0x3ed49e77,0xa398,0x4261,{0xb9,0xcf,0xc1,0x26,0xc2,0x13,0x1e,0xf3}};
static const Guid dw_fallback_id = {0xefa008f9,0xf7a1,0x48bf,{0xb0,0x5c,0xf2,0x24,0x71,0x3c,0xc0,0xff}};
static const void *const dw_set_methods[13], *const dw_fallback_methods[4];
static Object dw_set = {dw_set_methods, 1, NULL};
static const void *const dw_no_set_methods[13];
static Object dw_no_set = {dw_no_set_methods, 1, NULL}; // without fonts
static Object dw_regular = {dw_font_methods, 1, NULL};
static Object dw_styles = {dw_strings_methods, 1, NULL};
static Object dw_fonts = {dw_fonts_methods, 1, NULL};
// The same family for programs that ask for the typographic family model. With
// one installed family both models have the same contents.
static Object dw_typographic = {dw_fonts_methods, 1, NULL};
static int dw_is_system(const Object *o) { return o == &dw_fonts || o == &dw_typographic; }
static Object dw_primary = {dw_family_methods, 1, NULL};
static Object dw_names = {dw_strings_methods, 1, NULL};
static const void *const dw_eudc_methods[7];
static Object dw_eudc = {dw_eudc_methods, 1, NULL};

static Hr dw_return_object(Object *obj, void **out) {
    if (!out) return POINTER;
    *out = obj;
    retain(obj);
    return 0;
}
static Hr dw_font_query(Object *obj, const Guid *iid, void **out) {
    if (!out) return POINTER;
    *out = NULL;
    if (!iid) return BAD_ARG;
    if (same(iid, &unknown) || (dw_is_system(obj) && (same(iid, &dw_fonts_id) || same(iid, &dw_fonts1_id) || same(iid, &dw_fonts2_id))) ||
        (obj == &dw_eudc && same(iid, &dw_fonts_id)) ||
        ((obj == &dw_set || obj == &dw_no_set) && same(iid, &dw_set_id)) ||
        (obj->methods == dw_fallback_methods && same(iid, &dw_fallback_id)) ||
        (obj == &dw_primary && (same(iid, &dw_family1_id) || same(iid, &dw_family2_id))) ||
        (obj == &dw_primary && (same(iid, &dw_family_id) || same(iid, &dw_list_id))) ||
        (obj == &dw_regular && (same(iid, &dw_font_id) || same(iid, &dw_font1_id) || same(iid, &dw_font3_id))) ||
        (obj->methods == dw_strings_methods && same(iid, &dw_strings_id))) return dw_return_object(obj, out);
    return NO_INTERFACE;
}
static Hr dw_fonts_collection(Object *obj, void **out) {
    (void)obj;
    return dw_return_object(&dw_fonts, out);
}
static Hr dw_system_fonts(Object *factory, void **out, int update) {
    (void)update;
    return dw_fonts_collection(factory, out);
}
static unsigned dw_one(Object *obj) { (void)obj; return 1; }
static Hr dw_font_family(Object *obj, unsigned index, void **out) {
    (void)obj;
    if (!out) return POINTER;
    *out = NULL;
    if (index) return BAD_ARG;
    return dw_return_object(&dw_primary, out);
}
static int dw_name_is(const uint16_t *name, const uint16_t *known) {
    for (;; name++, known++) {
        unsigned a = *name, b = *known;
        if (a >= 'A' && a <= 'Z') a += 'a' - 'A';
        if (b >= 'A' && b <= 'Z') b += 'a' - 'A';
        if (a != b) return 0;
        if (!a) return 1;
    }
}
static Hr dw_find_name(Object *obj, const uint16_t *name, unsigned *index, int *exists) {
    if (!name || !index || !exists) return BAD_ARG;
    // The families of the Windows user interface exist on every Windows
    // system, and programs rely on finding one of them. They and the generic
    // Sans resolve to the installed system sans face, which keeps its actual
    // family name in the returned localized strings. Fixed-pitch families
    // stay absent: the system face is no substitute for them.
    static const uint16_t *const families[] = {
        u"Inter", u"Sans", u"Segoe UI", u"Tahoma", u"Arial", u"Verdana", u"Microsoft Sans Serif",
    };
    *index = UINT32_MAX;
    *exists = 0;
    if (!dw_is_system(obj)) {
        *exists = dw_name_is(name, u"en-us");
    } else {
        for (unsigned i = 0; i < sizeof families / sizeof *families && !*exists; i++)
            *exists = dw_name_is(name, families[i]);
    }
    if (*exists) *index = 0;
    return 0;
}
static Hr dw_font_names(Object *obj, void **out) {
    (void)obj;
    return dw_return_object(&dw_names, out);
}
static Hr dw_locale_size(Object *obj, unsigned i, unsigned *len) {
    (void)obj;
    if (i || !len) return BAD_ARG;
    *len = 5;
    return 0;
}
static Hr dw_name_size(Object *obj, unsigned i, unsigned *len) {
    if (i || !len) return BAD_ARG;
    *len = obj == &dw_styles ? 7 : 5; // "Regular", "Inter"
    return 0;
}
static Hr dw_get_locale_name(Object *obj, unsigned i, uint16_t *out, unsigned cap) {
    (void)obj;
    if (i || !out) return BAD_ARG;
    if (cap < 6) return 0x8007007a;
    for (unsigned j = 0; j < 6; j++) out[j] = L"en-us"[j];
    return 0;
}
static Hr dw_get_family_name(Object *obj, unsigned i, uint16_t *out, unsigned cap) {
    unsigned len;
    if (!out || dw_name_size(obj, i, &len)) return BAD_ARG;
    if (cap <= len) return 0x8007007a;
    const uint16_t *s = obj == &dw_styles ? L"Regular" : L"Inter";
    for (unsigned j = 0; j <= len; j++) out[j] = s[j];
    return 0;
}
static Hr dw_family_font(Object *obj, unsigned i, void **out) {
    (void)obj;
    if (!out) return POINTER;
    *out = NULL;
    if (i) return BAD_ARG;
    return dw_return_object(&dw_regular, out);
}
static Hr dw_match_font(Object *obj, unsigned weight, unsigned stretch, unsigned style, void **out) {
    if (!out) return POINTER;
    *out = NULL;
    if (!weight || weight > 999 || stretch > 9 || style > 2) return BAD_ARG;
    return dw_family_font(obj, 0, out);
}
// All installed fonts of the family, the closest one first. The family is a
// list of its fonts, and it has one.
static Hr dw_matching_fonts(Object *obj, unsigned weight, unsigned stretch, unsigned style, void **out) {
    if (!out) return POINTER;
    *out = NULL;
    if (!weight || weight > 999 || stretch > 9 || style > 2) return BAD_ARG;
    return dw_return_object(obj, out);
}
static unsigned dw_family_model(Object *obj) { return obj != &dw_typographic; }
static Hr dw_font_parent(Object *obj, void **out) {
    (void)obj;
    return dw_return_object(&dw_primary, out);
}
static Hr dw_style_names(Object *obj, void **out) {
    (void)obj;
    return dw_return_object(&dw_styles, out);
}
static Hr dw_font_info(Object *obj, unsigned what, void **out, int *exists) {
    if (!out || !exists) return POINTER;
    *out = NULL;
    *exists = 1;
    switch (what) {
    case 11: case 13: case 16: case 19: return dw_font_names(obj, out);
    case 12: case 14: return dw_style_names(obj, out);
    default: *exists = 0; return 0;
    }
}
// Default instance of the bundled System/fonts/inter-regular.ttf. Units per em
// come from head, vertical metrics from OS/2 and underline from post.
typedef struct { uint16_t width; int16_t left, xmin, ymin, xmax, ymax; } DwGlyph;
static int dw_file_metrics(Object *obj, int16_t *out);
static void dw_font_metrics(Object *obj, int16_t *out) {
    if (out && dw_file_metrics(obj, out)) return;
    static const int16_t metrics[] = {2048,1984,494,0,1490,1118,-348,140,671,140};
    if (out) for (unsigned i = 0; i < 10; i++) out[i] = metrics[i];
}
static unsigned dw_normal_weight(Object *obj) { (void)obj; return 400; }
static unsigned dw_normal_stretch(Object *obj) { (void)obj; return 5; }
static unsigned dw_zero(Object *obj) { (void)obj; return 0; }
#include "dwrite_face.h"
#include "dwrite_font3.h"
// Both collection overloads enumerate the same installed local font.
// There is no downloadable font provider.
static Hr dw_system_fonts1(Object *f, int downloadable, void **out, int update) {
    (void)downloadable;
    return dw_system_fonts(f, out, update);
}
static Hr dw_get_set(Object *obj, void **out) {
    (void)obj;
    return dw_return_object(&dw_set, out);
}
static Hr dw_from_set(Object *obj, Object *set, void **out) {
    if (!out) return POINTER;
    *out = NULL;
    if (set != &dw_set) return set ? dw_unsupported() : BAD_ARG;
    return dw_fonts_collection(obj, out);
}
static unsigned dw_locality(Object *obj, unsigned index) {
    (void)obj;
    return index ? 0 : 2;
}
#include "dwrite_fallback.h"
static Hr dw_system_fallback(Object *obj, void **out) {
    (void)obj;
    return dw_return_object(&dw_fallback.base, out);
}
static const void *const dw_set_methods[] = {
    dw_font_query, retain, release, dw_one, DW_NO(3), DW_NO(4), DW_NO(4),
    DW_NO(3), DW_NO(4), DW_NO(5), DW_NO(3), DW_NO(6), DW_NO(4)
};
static const void *const dw_no_set_methods[] = {
    dw_font_query, retain, release, dw_zero, DW_NO(3), DW_NO(4), DW_NO(4),
    DW_NO(3), DW_NO(4), DW_NO(5), DW_NO(3), DW_NO(6), DW_NO(4)
};
static const void *const dw_fonts_methods[] = {
    dw_font_query, retain, release, dw_one, dw_font_family, dw_find_name, dw_font_from_face,
    dw_get_set, dw_font_family,
    // IDWriteFontCollection2
    dw_font_family, DW_NO(5), dw_family_model, DW_NO(2)
};
static const void *const dw_family_methods[] = {
    dw_font_query, retain, release, dw_fonts_collection, dw_one, dw_family_font, dw_font_names,
    dw_match_font, dw_matching_fonts, dw_locality, dw_family_font, DW_NO(3),
    // IDWriteFontFamily2
    DW_NO(4), DW_NO(2)
};
static const void *const dw_strings_methods[] = {
    dw_font_query, retain, release, dw_one, dw_find_name, dw_locale_size,
    dw_get_locale_name, dw_name_size, dw_get_family_name
};
// IDWriteFactory1::GetEudcFontCollection: no end-user defined characters are
// installed, so the documented result is a collection without families.
static Hr dw_no_family(Object *obj, unsigned index, void **out) {
    (void)obj; (void)index;
    if (!out) return POINTER;
    *out = NULL;
    return BAD_ARG;
}
static Hr dw_no_name(Object *obj, const uint16_t *name, unsigned *index, int *exists) {
    (void)obj;
    if (!name || !index || !exists) return BAD_ARG;
    *index = UINT32_MAX;
    *exists = 0;
    return 0;
}
static Hr dw_no_font(Object *obj, Object *face, void **out) {
    (void)obj;
    if (!out) return POINTER;
    *out = NULL;
    return face ? 0x88985002 : BAD_ARG; // DWRITE_E_NOFONT
}
static const void *const dw_eudc_methods[] = {
    dw_font_query, retain, release, dw_zero, dw_no_family, dw_no_name, dw_no_font
};
static Hr dw_eudc_fonts(Object *factory, void **out, int update) {
    (void)factory; (void)update;
    return dw_return_object(&dw_eudc, out);
}
