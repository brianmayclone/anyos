// SPDX-License-Identifier: MIT
// IDWriteFactory4 to 6. Qt 6 takes its list of fonts from the collection of
// IDWriteFactory6 and has no fonts at all without it. What needs font axes,
// font sets or fonts from the network answers E_NOTIMPL.
static Hr dw_translate4(Object *factory, float x, float y, const DwGlyphRun *run, const void *description,
                        unsigned formats, unsigned measuring, const Matrix *world, unsigned palette, Object **out) {
    (void)formats;
    Object *runs;
    if (!out) return POINTER;
    *out = NULL;
    Hr hr = dw_translate(factory, x, y, run, description, measuring, world, palette, &runs);
    if (hr) return hr; // among others DWRITE_E_NOCOLOR
    release(runs);
    return dw_unsupported(); // the runs of version 1 name their format
}
static unsigned dw_container(Object *factory, const uint8_t *data, unsigned size) {
    (void)factory;
    if (!data || size < 4 || data[0] != 'w' || data[1] != 'O' || data[2] != 'F') return 0;
    return data[3] == 'F' ? 1 : data[3] == '2' ? 2 : 0; // WOFF, WOFF2
}
static Hr dw_system_fonts6(Object *factory, int downloadable, unsigned model, void **out) {
    (void)factory; (void)downloadable;
    if (!out) return POINTER;
    *out = NULL;
    if (model > 1) return BAD_ARG;
    return dw_return_object(model ? &dw_fonts : &dw_typographic, out);
}
static Hr dw_from_set6(Object *factory, Object *set, unsigned model, void **out) {
    if (!out) return POINTER;
    *out = NULL;
    if (!set) return BAD_ARG;
    return set == &dw_set ? dw_system_fonts6(factory, 0, model, out) : dw_unsupported();
}
// Overloads are in reverse order, as in the base methods.
#define DW_FACTORY6 \
    dw_translate4, DW_NO(5), DW_NO(7), \
    DW_NO(2), DW_NO(2), DW_NO(4), dw_container, DW_NO(5), \
    DW_NO(7), DW_NO(4), DW_NO(3), dw_system_fonts6, dw_from_set6, DW_NO(2), DW_NO(8)
