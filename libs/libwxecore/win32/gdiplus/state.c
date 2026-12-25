// SPDX-License-Identifier: MIT
// The state of graphics objects: world, page, clip, and its stack.
#include "emfplus.h"

void gp_state_init(State *s) {
    *s = (State){.world = gp_identity(), .base = gp_identity(), .page_scale = 1, .page_unit = 1, .contrast = 4, .smoothing = 3, .interpolation = 3};
    gp_region_init(&s->clip, REGION_INFINITE);
}
void gp_state_free(State *s) {
    gp_region_free(&s->clip);
    for (State *next = s->below; next;) {
        State *below = next->below;
        gp_region_free(&next->clip);
        free(next);
        next = below;
    }
    s->below = NULL;
}
int gp_usable(const Graphics *g) { return !g ? GP_INVALID : g->borrowed ? GP_BUSY : GP_OK; }
float gp_unit_scale(const Graphics *g, int unit) {
    static const float inches[] = {0, 0, 0, 1 / 72.f, 1, 1 / 300.f, 1 / 25.4f};
    float dpi = 96;
    GdipGetDpiX(g, &dpi);
    return unit < 3 || unit > 6 ? 1 : dpi * inches[unit];
}
Matrix gp_to_device(const Graphics *g) {
    float k = g->state.page_scale * gp_unit_scale(g, g->state.page_unit);
    Matrix page = {{k, 0, 0, k, 0, 0}};
    Matrix m = gp_multiply(&g->state.world, &page);
    return gp_multiply(&m, &g->state.base);
}
Span gp_target_span(const Graphics *g) { return (Span){0, 0, g->target->width, g->target->height}; }

static int whole(float v) { return v > -1e6f && v < 1e6f && gp_floor(v) == v; }
static Span shared(Span a, Span b) {
    return (Span){a.l > b.l ? a.l : b.l, a.t > b.t ? a.t : b.t, a.r < b.r ? a.r : b.r, a.b < b.b ? a.b : b.b};
}
int gp_clip_mask(const Graphics *g, Span *area, u8 **mask) {
    const Region *clip = &g->state.clip;
    *mask = NULL;
    if (clip->kind == REGION_INFINITE) return GP_OK;
    if (clip->kind == REGION_EMPTY) {
        area->r = area->l;
        return GP_OK;
    }
    RectF b = gp_region_bounds(clip);
    float limit = 1e6f, right = b.x + b.w, bottom = b.y + b.h;
    Span s = {b.x < -limit ? -(int)limit : b.x > limit ? (int)limit : (int)gp_floor(b.x),
              b.y < -limit ? -(int)limit : b.y > limit ? (int)limit : (int)gp_floor(b.y),
              right < -limit ? -(int)limit : right > limit ? (int)limit : -(int)gp_floor(-right),
              bottom < -limit ? -(int)limit : bottom > limit ? (int)limit : -(int)gp_floor(-bottom)};
    *area = shared(*area, s);
    if (area->r <= area->l || area->b <= area->t) {
        area->r = area->l;
        return GP_OK;
    }
    if (clip->kind == REGION_RECT && whole(b.x) && whole(b.y) && whole(right) && whole(bottom)) return GP_OK;
    *mask = malloc((size_t)(area->r - area->l) * (size_t)(area->b - area->t));
    if (!*mask) return GP_NO_MEMORY;
    int status = gp_region_mask(clip, NULL, *area, *mask);
    if (status) {
        free(*mask);
        *mask = NULL;
    }
    return status;
}

int WIN(GdipSetWorldTransform, 8) GdipSetWorldTransform(Graphics *g, const Matrix *m) {
    int status = m ? gp_usable(g) : GP_INVALID;
    if (!status) g->state.world = *m;
    return status || !GP_META(g) ? status : gp_meta_world(g);
}
int WIN(GdipGetWorldTransform, 8) GdipGetWorldTransform(const Graphics *g, Matrix *out) {
    int status = out ? gp_usable(g) : GP_INVALID;
    if (!status) *out = g->state.world;
    return status;
}
int WIN(GdipResetWorldTransform, 4) GdipResetWorldTransform(Graphics *g) {
    int status = gp_usable(g);
    if (!status) g->state.world = gp_identity();
    return status || !GP_META(g) ? status : gp_meta_state(g, PLUS_RESET_WORLD, 0, NULL, 0);
}
int WIN(GdipMultiplyWorldTransform, 12) GdipMultiplyWorldTransform(Graphics *g, const Matrix *m, int order) {
    int status = gp_usable(g);
    if (!status) status = gp_matrix_change(&g->state.world, m, order);
    return status || !GP_META(g) ? status : gp_meta_world(g);
}
int WIN(GdipTranslateWorldTransform, 16) GdipTranslateWorldTransform(Graphics *g, float x, float y, int order) {
    Matrix m = {{1, 0, 0, 1, x, y}};
    return GdipMultiplyWorldTransform(g, &m, order);
}
int WIN(GdipScaleWorldTransform, 16) GdipScaleWorldTransform(Graphics *g, float x, float y, int order) {
    Matrix m = {{x, 0, 0, y, 0, 0}};
    return GdipMultiplyWorldTransform(g, &m, order);
}
int WIN(GdipRotateWorldTransform, 12) GdipRotateWorldTransform(Graphics *g, float angle, int order) {
    Matrix m = gp_rotation(angle);
    return GdipMultiplyWorldTransform(g, &m, order);
}
int WIN(GdipSetPageScale, 8) GdipSetPageScale(Graphics *g, float scale) {
    if (!(scale > 0 && scale <= 1e9f)) return GP_INVALID;
    int status = gp_usable(g);
    if (!status) g->state.page_scale = scale;
    return status || !GP_META(g) ? status : gp_meta_page(g);
}
int WIN(GdipGetPageScale, 8) GdipGetPageScale(const Graphics *g, float *out) {
    int status = out ? gp_usable(g) : GP_INVALID;
    if (!status) *out = g->state.page_scale;
    return status;
}
int WIN(GdipResetPageTransform, 4) GdipResetPageTransform(Graphics *g) {
    int status = gp_usable(g);
    if (!status) g->state.page_scale = 1, g->state.page_unit = 1;
    return status || !GP_META(g) ? status : gp_meta_page(g);
}
#define STATE_VALUE(Name, type, field, test, stored) \
    int WIN(GdipSet##Name, 8) GdipSet##Name(Graphics *g, type value) { \
        if (!g || !(test)) return GP_INVALID; \
        if (g->borrowed) return GP_BUSY; \
        g->state.field = value; \
        return GP_META(g) ? stored : GP_OK; \
    } \
    int WIN(GdipGet##Name, 8) GdipGet##Name(const Graphics *g, type *out) { \
        if (!g || !out) return GP_INVALID; \
        if (g->borrowed) return GP_BUSY; \
        *out = g->state.field; \
        return GP_OK; \
    }
STATE_VALUE(PixelOffsetMode, int, pixel_offset, value >= 0 && value <= 4, gp_meta_state(g, PLUS_PIXEL_OFFSET, value, NULL, 0))
STATE_VALUE(TextContrast, int, contrast, value >= 0 && value <= 12, gp_meta_state(g, PLUS_CONTRAST, value, NULL, 0))
STATE_VALUE(SmoothingMode, int, smoothing, value >= 0 && value <= 5, gp_meta_state(g, PLUS_SMOOTHING, value << 1 | (value == 2 || value > 3), NULL, 0))
STATE_VALUE(InterpolationMode, int, interpolation, value >= 0 && value <= 7, gp_meta_state(g, PLUS_INTERPOLATION, value, NULL, 0))
STATE_VALUE(CompositingMode, int, compositing, value >= 0 && value <= 1, gp_meta_state(g, PLUS_COMPOSITING, value, NULL, 0))
STATE_VALUE(CompositingQuality, int, quality, value >= 0 && value <= 4, gp_meta_state(g, PLUS_QUALITY, value, NULL, 0))
STATE_VALUE(TextRenderingHint, int, text_hint, value >= 0 && value <= 5, gp_meta_state(g, PLUS_TEXT_HINT, value, NULL, 0))
STATE_VALUE(PageUnit, int, page_unit, value >= 1 && value <= 6, gp_meta_page(g))
#undef STATE_VALUE
int WIN(GdipSetRenderingOrigin, 12) GdipSetRenderingOrigin(Graphics *g, int x, int y) {
    int status = gp_usable(g);
    if (!status) g->state.origin = (PointI){x, y};
    return status || !GP_META(g) ? status : gp_meta_state(g, PLUS_ORIGIN, 0, &g->state.origin, 8);
}
int WIN(GdipGetRenderingOrigin, 12) GdipGetRenderingOrigin(const Graphics *g, int *x, int *y) {
    int status = x && y ? gp_usable(g) : GP_INVALID;
    if (!status) *x = g->state.origin.x, *y = g->state.origin.y;
    return status;
}

// A copy of the state goes on the stack. The number names the place, and a
// restore drops everything above it.
static int push(Graphics *g, unsigned *id) {
    int status = id ? gp_usable(g) : GP_INVALID;
    if (status) return status;
    State *copy = malloc(sizeof *copy);
    if (!copy) return GP_NO_MEMORY;
    *copy = g->state;
    status = gp_region_copy(&g->state.clip, &copy->clip);
    if (status) {
        free(copy);
        return status;
    }
    g->state.below = copy;
    static unsigned last;
    do copy->id = __atomic_add_fetch(&last, 1, __ATOMIC_RELAXED);
    while (!copy->id);
    *id = copy->id;
    return GP_OK;
}
int WIN(GdipSaveGraphics, 8) GdipSaveGraphics(Graphics *g, unsigned *id) {
    int status = push(g, id);
    return status || !GP_META(g) ? status : gp_meta_state(g, PLUS_SAVE, 0, id, 4);
}
static int restore(Graphics *g, unsigned id, int record) {
    int status = gp_usable(g);
    if (status) return status;
    const State *found = g->state.below;
    while (found && found->id != id) found = found->below;
    if (!found) return GP_OK;
    for (int more = 1; more;) {
        State *top = g->state.below;
        more = top != found;
        gp_region_free(&g->state.clip);
        g->state = *top; // takes over the clip and the rest of the stack
        free(top);
    }
    return GP_META(g) ? gp_meta_state(g, record, 0, &id, 4) : GP_OK;
}
int WIN(GdipRestoreGraphics, 8) GdipRestoreGraphics(Graphics *g, unsigned id) { return restore(g, id, PLUS_RESTORE); }
static int begin(Graphics *g, unsigned *id) {
    int status = push(g, id);
    if (status) return status;
    // The container starts anew, on top of what was in force.
    Matrix m = gp_to_device(g);
    State *s = &g->state;
    s->base = m;
    s->world = gp_identity();
    s->page_scale = 1, s->page_unit = 1;
    return GP_OK;
}
int WIN(GdipBeginContainer2, 8) GdipBeginContainer2(Graphics *g, unsigned *id) {
    int status = begin(g, id);
    return status || !GP_META(g) ? status : gp_meta_state(g, PLUS_BEGIN_PLAIN, 0, id, 4);
}
int WIN(GdipBeginContainer, 20)
GdipBeginContainer(Graphics *g, const RectF *to, const RectF *from, int unit, unsigned *id) {
    if (!to || !from || !(from->w != 0) || !(from->h != 0) || unit < 2 || unit > 6) return GP_INVALID;
    int status = begin(g, id);
    if (status) return status;
    float k = gp_unit_scale(g, unit), x = to->w / (from->w * k), y = to->h / (from->h * k);
    Matrix place = {{x, 0, 0, y, to->x - from->x * k * x, to->y - from->y * k * y}};
    g->state.base = gp_multiply(&place, &g->state.base);
    struct { RectF to, from; unsigned id; } data = {*to, *from, *id};
    return GP_META(g) ? gp_meta_state(g, PLUS_BEGIN, unit, &data, sizeof data) : GP_OK;
}
int WIN(GdipBeginContainerI, 20)
GdipBeginContainerI(Graphics *g, const int *a, const int *b, int unit, unsigned *id) {
    if (!a || !b) return GP_INVALID;
    RectF to = {(float)a[0], (float)a[1], (float)a[2], (float)a[3]}, from = {(float)b[0], (float)b[1], (float)b[2], (float)b[3]};
    return GdipBeginContainer(g, &to, &from, unit, id);
}
int WIN(GdipEndContainer, 8) GdipEndContainer(Graphics *g, unsigned id) { return restore(g, id, PLUS_END_CONTAINER); }

static int clip_with(Graphics *g, Region *with, int mode) {
    int status = gp_usable(g);
    Matrix m = status ? gp_identity() : gp_to_device(g);
    if (!status && GP_META(g)) status = gp_meta_clip(g, with, mode);
    if (!status) status = gp_region_transform(with, &m);
    if (status) {
        gp_region_free(with);
        return status;
    }
    return gp_region_combine(&g->state.clip, with, mode);
}
int WIN(GdipSetClipRect, 24) GdipSetClipRect(Graphics *g, float x, float y, float w, float h, int mode) {
    Region with;
    gp_region_init(&with, w && h ? REGION_RECT : REGION_EMPTY);
    with.rect = (RectF){w < 0 ? x + w : x, h < 0 ? y + h : y, w < 0 ? -w : w, h < 0 ? -h : h};
    return clip_with(g, &with, mode);
}
int WIN(GdipSetClipRectI, 24) GdipSetClipRectI(Graphics *g, int x, int y, int w, int h, int mode) {
    return GdipSetClipRect(g, (float)x, (float)y, (float)w, (float)h, mode);
}
int WIN(GdipSetClipPath, 12) GdipSetClipPath(Graphics *g, const Path *path, int mode) {
    if (!path) return GP_INVALID;
    Region with;
    gp_region_init(&with, REGION_EMPTY);
    int status = gp_region_set_path(&with, path);
    return status ? status : clip_with(g, &with, mode);
}
int WIN(GdipSetClipRegion, 12) GdipSetClipRegion(Graphics *g, const Region *region, int mode) {
    if (!region) return GP_INVALID;
    Region with;
    int status = gp_region_copy(region, &with);
    return status ? status : clip_with(g, &with, mode);
}
int gp_region_from_handle(uintptr_t handle, Region *out);
int gp_region_handle(const Region *r, const Matrix *m, uintptr_t *out);
// A region in device units already. A metafile wants it like any other.
static int clip_device(Graphics *g, Region *with, int mode) {
    if (GP_META(g)) {
        Matrix back = gp_to_device(g);
        Region world;
        int status = gp_invert(&back) ? gp_region_copy(with, &world) : GP_FAILURE;
        if (!status) {
            status = gp_region_transform(&world, &back);
            if (!status) status = gp_meta_clip(g, &world, mode);
            gp_region_free(&world);
        }
        if (status) {
            gp_region_free(with);
            return status;
        }
    }
    return gp_region_combine(&g->state.clip, with, mode);
}
int WIN(GdipSetClipHrgn, 12) GdipSetClipHrgn(Graphics *g, uintptr_t handle, int mode) {
    Region with;
    int status = gp_usable(g);
    if (!status) status = gp_region_from_handle(handle, &with);
    return status ? status : clip_device(g, &with, mode);
}
int WIN(GdipSetClipGraphics, 12) GdipSetClipGraphics(Graphics *g, const Graphics *from, int mode) {
    Region with;
    int status = gp_usable(g);
    if (!status) status = gp_usable(from);
    if (!status) status = gp_region_copy(&from->state.clip, &with);
    return status ? status : clip_device(g, &with, mode);
}
int WIN(GdipResetClip, 4) GdipResetClip(Graphics *g) {
    int status = gp_usable(g);
    if (status) return status;
    gp_region_free(&g->state.clip);
    g->state.clip.kind = REGION_INFINITE;
    return GP_META(g) ? gp_meta_state(g, PLUS_RESET_CLIP, 0, NULL, 0) : GP_OK;
}
int WIN(GdipTranslateClip, 12) GdipTranslateClip(Graphics *g, float x, float y) {
    int status = gp_usable(g);
    if (status) return status;
    Matrix d = gp_to_device(g), m = {{1, 0, 0, 1, x * d.m[0] + y * d.m[2], x * d.m[1] + y * d.m[3]}};
    status = gp_region_transform(&g->state.clip, &m);
    return status || !GP_META(g) ? status : gp_meta_state(g, PLUS_CLIP_OFFSET, 0, &(PointF){x, y}, 8);
}
int WIN(GdipTranslateClipI, 12) GdipTranslateClipI(Graphics *g, int x, int y) { return GdipTranslateClip(g, (float)x, (float)y); }
int WIN(GdipGetClip, 8) GdipGetClip(const Graphics *g, Region *out) {
    int status = out ? gp_usable(g) : GP_INVALID;
    if (status) return status;
    Region copy;
    status = gp_region_copy(&g->state.clip, &copy);
    Matrix back = gp_to_device(g);
    if (!status && gp_invert(&back)) status = gp_region_transform(&copy, &back);
    if (status) return status;
    gp_region_free(out);
    *out = copy;
    return GP_OK;
}
static RectF to_world(const Graphics *g, RectF r) {
    Matrix back = gp_to_device(g);
    PointF p[4] = {{r.x, r.y}, {r.x + r.w, r.y}, {r.x + r.w, r.y + r.h}, {r.x, r.y + r.h}};
    Path box = {.points = p, .count = 4};
    return gp_invert(&back) ? gp_path_bounds(&box, &back) : (RectF){0, 0, 0, 0};
}
static RectF visible(const Graphics *g) {
    Region part, all;
    gp_region_init(&part, REGION_RECT);
    gp_region_init(&all, REGION_RECT);
    part.rect = (RectF){0, 0, (float)g->target->width, (float)g->target->height};
    all.rect = gp_region_bounds(&g->state.clip);
    gp_region_combine(&part, &all, COMBINE_INTERSECT);
    return gp_region_bounds(&part);
}
static int whole_rect(int status, RectF r, int *out) {
    if (status) return status;
    out[0] = (int)gp_floor(r.x), out[1] = (int)gp_floor(r.y);
    out[2] = -(int)gp_floor(-r.x - r.w) - out[0], out[3] = -(int)gp_floor(-r.y - r.h) - out[1];
    return GP_OK;
}
int WIN(GdipGetClipBounds, 8) GdipGetClipBounds(const Graphics *g, RectF *out) {
    int status = out ? gp_usable(g) : GP_INVALID;
    if (!status) *out = g->state.clip.kind == REGION_INFINITE ? gp_region_bounds(&g->state.clip) : to_world(g, gp_region_bounds(&g->state.clip));
    return status;
}
int WIN(GdipGetClipBoundsI, 8) GdipGetClipBoundsI(const Graphics *g, int *out) {
    RectF r = {0, 0, 0, 0};
    int status = out ? GdipGetClipBounds(g, &r) : GP_INVALID;
    return whole_rect(status, r, out);
}
int WIN(GdipGetVisibleClipBounds, 8) GdipGetVisibleClipBounds(const Graphics *g, RectF *out) {
    int status = out ? gp_usable(g) : GP_INVALID;
    if (!status) *out = to_world(g, visible(g));
    return status;
}
int WIN(GdipGetVisibleClipBoundsI, 8) GdipGetVisibleClipBoundsI(const Graphics *g, int *out) {
    RectF r = {0, 0, 0, 0};
    int status = out ? GdipGetVisibleClipBounds(g, &r) : GP_INVALID;
    return whole_rect(status, r, out);
}
int WIN(GdipIsClipEmpty, 8) GdipIsClipEmpty(const Graphics *g, int *out) {
    int status = out ? gp_usable(g) : GP_INVALID;
    if (!status) *out = g->state.clip.kind == REGION_EMPTY;
    return status;
}
int WIN(GdipIsVisibleClipEmpty, 8) GdipIsVisibleClipEmpty(const Graphics *g, int *out) {
    int status = out ? gp_usable(g) : GP_INVALID;
    if (status) return status;
    RectF r = visible(g);
    *out = !(r.w > 0 && r.h > 0);
    return GP_OK;
}
static int region_has(const Region *r, const Matrix *m, RectF rect, int *out) {
    Span area = {(int)gp_floor(rect.x), (int)gp_floor(rect.y), -(int)gp_floor(-rect.x - rect.w), -(int)gp_floor(-rect.y - rect.h)};
    if (area.r <= area.l) area.r = area.l + 1;
    if (area.b <= area.t) area.b = area.t + 1;
    *out = 0;
    if (area.r - area.l > 16384 || area.b - area.t > 16384) return GP_INVALID;
    size_t size = (size_t)(area.r - area.l) * (size_t)(area.b - area.t);
    u8 *mask = malloc(size);
    if (!mask) return GP_NO_MEMORY;
    int status = gp_region_mask(r, m, area, mask);
    for (size_t i = 0; i < size && !status && !*out; ++i) *out = mask[i];
    free(mask);
    return status;
}
int WIN(GdipIsVisibleRect, 24) GdipIsVisibleRect(const Graphics *g, float x, float y, float w, float h, int *out) {
    int status = out ? gp_usable(g) : GP_INVALID;
    if (status) return status;
    Matrix m = gp_to_device(g);
    Path box;
    gp_path_init(&box, FILL_ALTERNATE);
    status = gp_path_rect(&box, (RectF){x, y, w, h});
    if (status) return status;
    RectF r = gp_path_bounds(&box, &m), v = visible(g);
    gp_path_free(&box);
    *out = 0;
    float left = r.x > v.x ? r.x : v.x, top = r.y > v.y ? r.y : v.y;
    float right = r.x + r.w < v.x + v.w ? r.x + r.w : v.x + v.w, bottom = r.y + r.h < v.y + v.h ? r.y + r.h : v.y + v.h;
    if (right < left || bottom < top || !(v.w > 0 && v.h > 0)) return GP_OK;
    return region_has(&g->state.clip, NULL, (RectF){left, top, right - left, bottom - top}, out);
}
int WIN(GdipIsVisibleRectI, 24) GdipIsVisibleRectI(const Graphics *g, int x, int y, int w, int h, int *out) {
    return GdipIsVisibleRect(g, (float)x, (float)y, (float)w, (float)h, out);
}
int WIN(GdipIsVisiblePoint, 16) GdipIsVisiblePoint(const Graphics *g, float x, float y, int *out) {
    return GdipIsVisibleRect(g, x, y, 0, 0, out);
}
int WIN(GdipIsVisiblePointI, 16) GdipIsVisiblePointI(const Graphics *g, int x, int y, int *out) {
    return GdipIsVisibleRect(g, (float)x, (float)y, 0, 0, out);
}

// Points between two of the systems: 0 world, 1 page, 2 device.
static int convert(const Graphics *g, int to, int from, Matrix *out) {
    int status = gp_usable(g);
    if (status) return status;
    if (to < 0 || to > 2 || from < 0 || from > 2) return GP_INVALID;
    Matrix device = gp_to_device(g), m[3] = {device, g->state.world, gp_identity()}, back = m[to];
    if (!gp_invert(&m[1])) return GP_INVALID;
    m[1] = gp_multiply(&m[1], &device); // page to device
    if (to == 1) back = m[1];
    if (!gp_invert(&back)) return GP_INVALID;
    *out = to == from ? gp_identity() : gp_multiply(&m[from], &back);
    return GP_OK;
}
int WIN(GdipTransformPoints, 20) GdipTransformPoints(const Graphics *g, int to, int from, PointF *p, int count) {
    Matrix m;
    int status = p && count > 0 ? convert(g, to, from, &m) : GP_INVALID;
    return status ? status : GdipTransformMatrixPoints(&m, p, count);
}
int WIN(GdipTransformPointsI, 20) GdipTransformPointsI(const Graphics *g, int to, int from, PointI *p, int count) {
    Matrix m;
    int status = p && count > 0 ? convert(g, to, from, &m) : GP_INVALID;
    return status ? status : GdipTransformMatrixPointsI(&m, p, count);
}

// Questions about regions, in the units of a graphics object if there is one.
static Matrix view(const Graphics *g) { return g ? gp_to_device(g) : gp_identity(); }
int WIN(GdipGetRegionBounds, 12) GdipGetRegionBounds(const Region *r, const Graphics *g, RectF *out) {
    if (!r || !g || !out) return GP_INVALID;
    *out = gp_region_bounds(r);
    return GP_OK;
}
int WIN(GdipGetRegionBoundsI, 12) GdipGetRegionBoundsI(const Region *r, const Graphics *g, int *out) {
    RectF f = {0, 0, 0, 0};
    int status = out ? GdipGetRegionBounds(r, g, &f) : GP_INVALID;
    return whole_rect(status, f, out);
}
int WIN(GdipGetRegionHRgn, 12) GdipGetRegionHRgn(const Region *r, const Graphics *g, uintptr_t *out) {
    if (!r || !out) return GP_INVALID;
    Matrix m = view(g);
    return gp_region_handle(r, &m, out);
}
int WIN(GdipIsInfiniteRegion, 12) GdipIsInfiniteRegion(const Region *r, const Graphics *g, int *out) {
    if (!r || !g || !out) return GP_INVALID;
    *out = r->kind == REGION_INFINITE;
    return GP_OK;
}
int WIN(GdipIsEmptyRegion, 12) GdipIsEmptyRegion(const Region *r, const Graphics *g, int *out) {
    if (!r || !g || !out) return GP_INVALID;
    if (r->kind != REGION_COMBINED) {
        RectF b = gp_region_bounds(r);
        *out = !(b.w > 0 && b.h > 0);
        return GP_OK;
    }
    int count, status = GdipGetRegionScansCount(r, &count, NULL);
    *out = !count;
    return status;
}
int WIN(GdipIsEqualRegion, 16) GdipIsEqualRegion(const Region *a, const Region *b, const Graphics *g, int *out) {
    if (!a || !b || !g || !out) return GP_INVALID;
    *out = 0;
    if ((a->kind == REGION_INFINITE) != (b->kind == REGION_INFINITE)) return GP_OK;
    if (a->kind == REGION_INFINITE) return *out = 1, GP_OK;
    Region both, with;
    int status = gp_region_copy(a, &both);
    if (status) return status;
    status = gp_region_copy(b, &with);
    if (!status) status = gp_region_combine(&both, &with, COMBINE_XOR);
    if (!status) status = GdipIsEmptyRegion(&both, g, out);
    gp_region_free(&both);
    return status;
}
int WIN(GdipIsVisibleRegionRect, 28)
GdipIsVisibleRegionRect(const Region *r, float x, float y, float w, float h, const Graphics *g, int *out) {
    if (!r || !out) return GP_INVALID;
    Matrix m = view(g);
    PointF p[4] = {{x, y}, {x + w, y}, {x + w, y + h}, {x, y + h}};
    Path box = {.points = p, .count = 4};
    return region_has(r, &m, gp_path_bounds(&box, &m), out);
}
int WIN(GdipIsVisibleRegionRectI, 28)
GdipIsVisibleRegionRectI(const Region *r, int x, int y, int w, int h, const Graphics *g, int *out) {
    return GdipIsVisibleRegionRect(r, (float)x, (float)y, (float)w, (float)h, g, out);
}
int WIN(GdipIsVisibleRegionPoint, 20) GdipIsVisibleRegionPoint(const Region *r, float x, float y, const Graphics *g, int *out) {
    return GdipIsVisibleRegionRect(r, x, y, 0, 0, g, out);
}
int WIN(GdipIsVisibleRegionPointI, 20) GdipIsVisibleRegionPointI(const Region *r, int x, int y, const Graphics *g, int *out) {
    return GdipIsVisibleRegionRect(r, (float)x, (float)y, 0, 0, g, out);
}
