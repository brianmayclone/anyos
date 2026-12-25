// SPDX-License-Identifier: MIT
// IDWriteFont1 to 3 of the installed font. A font object stands for one face,
// so all values come from that face.
static void dw_font1_metrics(Object *o, DwMetrics1 *out) { (void)o; dw_metrics1(&dw_face, out); }
static void dw_font1_panose(Object *o, uint8_t *out) { (void)o; dw_panose(&dw_face, out); }
static Hr dw_font1_ranges(Object *o, unsigned cap, unsigned *out, unsigned *actual) {
    (void)o;
    return dw_unicode_ranges(&dw_face, cap, out, actual);
}
static int dw_font1_monospaced(Object *o) { (void)o; return dw_monospaced(&dw_face); }
static int dw_font2_color(Object *o) { (void)o; return dw_is_color(&dw_face); }
static int dw_font3_equals(Object *o, Object *other) { return o == other; }
static Hr dw_font3_reference(Object *o, Object **out) {
    (void)o;
    if (!out) return POINTER;
    *out = NULL;
    return dw_face_reference(&dw_face, out);
}
static int dw_font3_has(Object *o, uint32_t cp) { (void)o; return dw_has_char(&dw_face, cp); }
static unsigned dw_font3_locality(Object *o) { (void)o; return 2; } // DWRITE_LOCALITY_LOCAL
static const void *const dw_font_methods[] = {
    dw_font_query, retain, release, dw_font_parent, dw_normal_weight, dw_normal_stretch,
    dw_zero, dw_zero, dw_style_names, dw_font_info, dw_zero, dw_font_metrics,
    dw_has_character, dw_create_face,
    // IDWriteFont1
    dw_font1_metrics, dw_font1_panose, dw_font1_ranges, dw_font1_monospaced,
    // IDWriteFont2
    dw_font2_color,
    // IDWriteFont3
    dw_create_face, dw_font3_equals, dw_font3_reference, dw_font3_has, dw_font3_locality
};
