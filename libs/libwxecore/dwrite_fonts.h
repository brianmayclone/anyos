// SPDX-License-Identifier: MIT
// The same default TrueType family exposed by EnumFontFamiliesExW.
// Immutable system objects keep one permanent process reference each.
static const Guid dw_font_id = {0xacd16696,0x8c14,0x4f5d,{0x87,0x7e,0xfe,0x3f,0xc1,0xd3,0x27,0x37}};
static const Guid dw_fonts_id = {0xa84cee02,0x3eea,0x4eee,{0xa8,0x27,0x87,0xc1,0xa0,0x2a,0x0f,0xcc}};
static const Guid dw_list_id = {0x1a0d8438,0x1d97,0x4ec1,{0xae,0xf9,0xa2,0xfb,0x86,0xed,0x6a,0xcb}};
static const Guid dw_family_id = {0xda20d8ef,0x812a,0x4c43,{0x98,0x02,0x62,0xec,0x4a,0xbd,0x7a,0xdd}};
static const Guid dw_strings_id = {0x08256209,0x099a,0x4b34,{0xb8,0x6d,0xc2,0x2b,0x11,0x0e,0x77,0x71}};
static const void *const dw_fonts_methods[7], *const dw_family_methods[9], *const dw_strings_methods[9];
static const void *const dw_font_methods[14];
static Object dw_regular = {dw_font_methods, 1, NULL};
static Object dw_styles = {dw_strings_methods, 1, NULL};
static Object dw_fonts = {dw_fonts_methods, 1, NULL};
static Object dw_primary = {dw_family_methods, 1, NULL};
static Object dw_names = {dw_strings_methods, 1, NULL};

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
    if (same(iid, &unknown) || (obj == &dw_fonts && same(iid, &dw_fonts_id)) ||
        (obj == &dw_primary && (same(iid, &dw_family_id) || same(iid, &dw_list_id))) ||
        (obj == &dw_regular && same(iid, &dw_font_id)) ||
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
static Hr dw_find_name(Object *obj, const uint16_t *name, unsigned *index, int *exists) {
    if (!name || !index || !exists) return BAD_ARG;
    const uint16_t *expected = obj == &dw_fonts ? L"sf pro" : L"en-us";
    *index = UINT32_MAX;
    *exists = 0;
    for (; *expected; expected++, name++) {
        unsigned c = *name;
        if (c >= 'A' && c <= 'Z') c += 'a' - 'A';
        if (c != *expected) return 0;
    }
    if (!*name) { *index = 0; *exists = 1; }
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
    *len = obj == &dw_styles ? 7 : 6;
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
    const uint16_t *s = obj == &dw_styles ? L"Regular" : L"SF Pro";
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
// Default instance of the bundled System/fonts/sfpro.ttf. Units per em
// come from head, vertical metrics from OS/2 and underline from post.
static void dw_font_metrics(Object *obj, int16_t *out) {
    (void)obj;
    static const int16_t metrics[] = {2048,1950,494,0,1443,1040,-310,120,620,120};
    if (out) for (unsigned i = 0; i < 10; i++) out[i] = metrics[i];
}
static unsigned dw_normal_weight(Object *obj) { (void)obj; return 400; }
static unsigned dw_normal_stretch(Object *obj) { (void)obj; return 5; }
static unsigned dw_zero(Object *obj) { (void)obj; return 0; }
#include "dwrite_face.h"
static const void *const dw_font_methods[] = {
    dw_font_query, retain, release, dw_font_parent, dw_normal_weight, dw_normal_stretch,
    dw_zero, dw_zero, dw_style_names, dw_font_info, dw_zero, dw_font_metrics,
    dw_has_character, dw_create_face
};
static const void *const dw_fonts_methods[] = {
    dw_font_query, retain, release, dw_one, dw_font_family, dw_find_name, dw_font_from_face
};
static const void *const dw_family_methods[] = {
    dw_font_query, retain, release, dw_fonts_collection, dw_one, dw_family_font, dw_font_names,
    dw_match_font, dw_unsupported
};
static const void *const dw_strings_methods[] = {
    dw_font_query, retain, release, dw_one, dw_find_name, dw_locale_size,
    dw_get_locale_name, dw_name_size, dw_get_family_name
};
