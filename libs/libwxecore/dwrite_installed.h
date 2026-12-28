// SPDX-License-Identifier: MIT
// The font families of the system collection. Every Windows has the families
// of its user interface and Courier New, and programs that walk the list look
// for these names. They share two files: Inter, whose tables are compiled in,
// and JetBrains Mono for the families of a fixed width.
typedef struct { Object family, names, font; } DwInstalled;
enum { DW_FAMILIES = 9, DW_SEGOE = 1, DW_FIXED = 6 };
static const uint16_t *const dw_family_names[DW_FAMILIES] = {
    u"Inter", u"Segoe UI", u"Tahoma", u"Arial", u"Verdana", u"Microsoft Sans Serif",
    u"JetBrains Mono", u"Courier New", u"Consolas",
};
static DwInstalled dw_installed[DW_FAMILIES] = {
    [0 ... DW_FAMILIES - 1] = {{dw_family_methods, 1, NULL}, {dw_strings_methods, 1, NULL}, {dw_font_methods, 1, NULL}}};
#define dw_primary dw_installed[0].family
#define dw_names dw_installed[0].names
#define dw_regular dw_installed[0].font

static int dw_is_installed(const Object *o) {
    return (uintptr_t)o - (uintptr_t)dw_installed < sizeof dw_installed;
}
// The number of the family that a family, its names or its font belong to.
static unsigned dw_entry(const Object *o) {
    return dw_is_installed(o) ? (unsigned)(((uintptr_t)o - (uintptr_t)dw_installed) / sizeof *dw_installed) : 0;
}
// The face of the fixed width, opened once and kept. NULL without its file.
static Object *dw_fixed_face(void);
// The face behind a font. Faces stand for themselves.
static Object *dw_face_of(Object *o);
static Object dw_own_fonts;
static unsigned dw_family_count(Object *o) {
    if (o == &dw_own_fonts) return 1;
    return dw_fixed_face() ? DW_FAMILIES : DW_FIXED;
}
