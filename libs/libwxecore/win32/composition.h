// SPDX-License-Identifier: MIT
static u32 __stdcall color_brush(Object *owner, u32 color, void **out) {
    if (!out) return POINTER;
    *out = NULL;
    CompositionBrush *brush = malloc(sizeof(*brush));
    if (!brush) return NOMEM;
    retain(owner);
    *brush = (CompositionBrush){.base = {methods(COLOR_BRUSH), 1, COLOR_BRUSH, owner, NULL},
                                .color = color};
    *out = brush;
    return 0;
}
static u32 __stdcall empty_brush(Object *owner, void **out) {
    return color_brush(owner, 0, out);
}
static u32 __stdcall get_brush_color(CompositionBrush *brush, u32 *out) {
    if (!out) return POINTER;
    *out = brush_color(brush);
    return 0;
}
static void refresh_brush(CompositionBrush *brush) {
    for (Visual *node = brush->users; node; node = node->next_user)
        refresh_visual(node);
}
static void brush_changed(CompositionBrush *brush) {
    refresh_brush(brush);
    for (BrushInput *p = brush->dependents; p; p = p->next)
        refresh_brush(p->owner);
}
static u32 __stdcall set_brush_color(CompositionBrush *brush, u32 color) {
    __atomic_store_n(&brush->color, color, __ATOMIC_RELEASE);
    brush_changed(brush);
    return 0;
}
static u32 create_mask_brush(Object *link, void **out) {
    if (!out) return POINTER;
    *out = NULL;
    Object *owner = link->snapshot;
    if (((Compositor *)owner)->thread != GetCurrentThreadId()) return 0x8001010e;
    CompositionBrush *brush = malloc(sizeof *brush);
    if (!brush) return NOMEM;
    retain(owner);
    *brush = (CompositionBrush){.base = {methods(MASK_BRUSH), 1, MASK_BRUSH, owner, NULL}};
    *out = brush;
    return 0;
}
static u32 get_input(BrushInput *input, Object **out) {
    if (!out) return POINTER;
    *out = input->value;
    if (*out) retain(*out);
    return 0;
}
static u32 put_input(CompositionBrush *brush, BrushInput *input, Object *value) {
    if (value) {
        if (value->table != methods(BASE_BRUSH) || value->snapshot->snapshot != brush->base.snapshot)
            return BAD_ARG;
        // Keep the mask graph acyclic. One input may be a texture.
        if (value->snapshot->kind == MASK_BRUSH) return BAD_ARG;
        Object *other = input == &brush->mask ? brush->source.value : brush->mask.value;
        if (other && other->snapshot->kind == SURFACE_BRUSH && value->snapshot->kind == SURFACE_BRUSH)
            return NOT_IMPL;
        retain(value);
    }
    unlink_input(input);
    if (value) {
        CompositionBrush *child = (CompositionBrush *)value->snapshot;
        *input = (BrushInput){brush, value, child->dependents};
        child->dependents = input;
    }
    refresh_brush(brush);
    return 0;
}
static u32 get_mask(CompositionBrush *b, Object **out) { return get_input(&b->mask, out); }
static u32 get_source(CompositionBrush *b, Object **out) { return get_input(&b->source, out); }
static u32 put_mask(CompositionBrush *b, Object *v) { return put_input(b, &b->mask, v); }
static u32 put_source(CompositionBrush *b, Object *v) { return put_input(b, &b->source, v); }
static u32 __stdcall no_bezier(Object *o, uint64_t x, uint64_t y, void **out) {
    (void)x; (void)y;
    return unavailable(o, out);
}
static u32 __stdcall no_insets(Object *o, float l, float t, float r, float b, void **out) {
    (void)l; (void)t; (void)r; (void)b;
    return unavailable(o, out);
}

static u32 __stdcall ensure_thread(Object *link, u32 tid) {
    return ((Compositor *)link->snapshot)->thread == tid ? 0 : 0x8001010e;
}
static u32 __stdcall create_target(Object *link, uintptr_t hwnd, int top, void **out) {
    if (!out) return POINTER;
    *out = NULL;
#ifdef _WIN64
    u32 error = ensure_thread(link, GetCurrentThreadId());
    if (error) return error;
    DesktopTarget *target = malloc(sizeof(*target));
    if (!target) return NOMEM;
    target->base = (Object){methods(DESKTOP_TARGET), 1, DESKTOP_TARGET, link->snapshot, NULL};
    target->hwnd = hwnd;
    target->top = !!top;
    target->root = NULL;
    target->plate = NULL;
    error = wxe_bind_target(hwnd, top, target, 1);
    if (error) {
        free(target);
        return error;
    }
    retain(link->snapshot);
    *out = target;
    return 0;
#else
    (void)link; (void)hwnd; (void)top;
    return NOT_IMPL;
#endif
}
static u32 __stdcall target_top(DesktopTarget *target, u8 *out) {
    if (!out) return POINTER;
    *out = (u8)target->top;
    return 0;
}
static u32 __stdcall target_root(Object *link, Object **out) {
    if (!out) return POINTER;
    *out = ((DesktopTarget *)link->snapshot)->root;
    if (*out) retain(*out);
    return 0;
}

// Secondary interface -> owning visual, brush or target -> compositor.
static u32 __stdcall composition_owner(Object *link, Object **out) {
    if (!out) return POINTER;
    *out = link->snapshot->snapshot;
    retain(*out);
    return 0;
}
