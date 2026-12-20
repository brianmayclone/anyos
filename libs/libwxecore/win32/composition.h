// SPDX-License-Identifier: MIT
// Windows.UI.Color is four bytes (A, R, G, B) by value, not COLORREF.
// Preserve the original value regardless of the native pixel representation.
typedef struct {
    Object base;
    u32 color;
} CompositionColorBrush;

static u32 __stdcall color_brush(Object *owner, u32 color, void **out) {
    if (!out) return POINTER;
    *out = NULL;
    CompositionColorBrush *brush = malloc(sizeof(*brush));
    if (!brush) return NOMEM;
    retain(owner);
    brush->base = (Object){methods(COLOR_BRUSH), 1, COLOR_BRUSH, owner, NULL};
    brush->color = color;
    *out = brush;
    return 0;
}
static u32 __stdcall empty_brush(Object *owner, void **out) {
    return color_brush(owner, 0, out);
}
static u32 __stdcall get_brush_color(CompositionColorBrush *brush, u32 *out) {
    if (!out) return POINTER;
    *out = __atomic_load_n(&brush->color, __ATOMIC_ACQUIRE);
    return 0;
}
static u32 __stdcall set_brush_color(CompositionColorBrush *brush, u32 color) {
    __atomic_store_n(&brush->color, color, __ATOMIC_RELEASE);
    return 0;
}
static u32 __stdcall no_bezier(Object *o, uint64_t x, uint64_t y, void **out) {
    (void)x; (void)y;
    return unavailable(o, out);
}
static u32 __stdcall no_insets(Object *o, float l, float t, float r, float b, void **out) {
    (void)l; (void)t; (void)r; (void)b;
    return unavailable(o, out);
}
