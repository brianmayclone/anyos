// SPDX-License-Identifier: MIT
// Gradients along a line and from the outline of a path to its center.
#include "brush.h"

void gp_blend_free(Blend *b) {
    if (b->places) free(b->places);
    if (b->values) free(b->values);
    *b = (Blend){0};
}
int gp_blend_set(Blend *b, const void *values, const float *places, int count, int bytes) {
    if (!values || (count > 1 && !places) || count <= 0 || count > 1 << 16) return GP_INVALID;
    Blend next = {malloc((size_t)count * 4), malloc((size_t)count * (size_t)bytes), count};
    if (!next.places || !next.values) {
        gp_blend_free(&next);
        return GP_NO_MEMORY;
    }
    for (int i = 0; i < count; ++i) next.places[i] = places ? places[i] : 0;
    __builtin_memcpy(next.values, values, (size_t)count * (size_t)bytes);
    gp_blend_free(b);
    *b = next;
    return GP_OK;
}
static u32 mix(u32 a, u32 b, float t) {
    u32 out = 0;
    for (int s = 0; s < 32; s += 8) {
        float x = (float)(a >> s & 255), y = (float)(b >> s & 255);
        out |= (u32)(x + (y - x) * t + .5f) << s;
    }
    return out;
}
// The entry before `t` and how far `t` is on the way to the next one.
static int entry(const Blend *b, float t, float *rest) {
    int i = 0;
    while (i + 2 < b->count && t >= b->places[i + 1]) ++i;
    float length = b->places[i + 1] - b->places[i];
    *rest = length > 0 ? (t - b->places[i]) / length : t >= b->places[i + 1];
    if (*rest < 0) *rest = 0;
    if (*rest > 1) *rest = 1;
    return i;
}
static u32 color_at(const Brush *b, float t, u32 from, u32 to) {
    float rest;
    if (b->preset.count > 1) {
        const u32 *c = b->preset.values;
        int i = entry(&b->preset, t, &rest);
        return mix(c[i], c[i + 1], rest);
    }
    const float *f = b->blend.values;
    if (b->blend.count > 1) {
        int i = entry(&b->blend, t, &rest);
        t = f[i] + (f[i + 1] - f[i]) * rest;
    } else if (b->blend.count) t *= f[0];
    return mix(from, to, t < 0 ? 0 : t > 1 ? 1 : t);
}
void gp_line_begin(Paint *p) {
    const Brush *b = p->brush;
    float x = b->to.x - b->from.x, y = b->to.y - b->from.y, square = x * x + y * y;
    p->slope_x = square > 0 ? x / square : 0;
    p->slope_y = square > 0 ? y / square : 0;
    p->start = -(b->from.x * p->slope_x + b->from.y * p->slope_y);
}
u32 gp_line_at(const Paint *p, PointF q) {
    const Brush *b = p->brush;
    float t = q.x * p->slope_x + q.y * p->slope_y + p->start;
    if (b->wrap == WRAP_CLAMP) t = t < 0 ? 0 : t > 1 ? 1 : t;
    else t = gp_wrap(t, 1, b->wrap & WRAP_FLIP_X);
    return color_at(b, t, b->argb, b->back);
}
// Follows the ray from the center through a point to the outline. There the
// blend begins with 0, it ends with 1 at the center.
u32 gp_shape_at(const Paint *p, PointF q) {
    const Brush *b = p->brush;
    if (b->wrap != WRAP_CLAMP && b->rect.w > 0 && b->rect.h > 0) {
        q.x = b->rect.x + gp_wrap(q.x - b->rect.x, b->rect.w, b->wrap & WRAP_FLIP_X);
        q.y = b->rect.y + gp_wrap(q.y - b->rect.y, b->rect.h, b->wrap & WRAP_FLIP_Y);
    }
    float x = q.x - b->center.x, y = q.y - b->center.y, best = 0, place = 0;
    const Path *o = &p->outline;
    int found = 0, side = 0;
    if (!gp_path_contains(o, q)) return 0;
    for (int i = 0; i < o->count; ++i) {
        PointF a = o->points[i], e = o->points[(i + 1) % o->count];
        float ax = a.x - b->center.x, ay = a.y - b->center.y, dx = e.x - a.x, dy = e.y - a.y;
        float det = x * dy - y * dx;
        if (!det) continue;
        float ahead = (ax * dy - ay * dx) / det, across = (ax * y - ay * x) / det;
        if (ahead < 1 - 1e-4f || across < -1e-4f || across > 1 + 1e-4f || (found && ahead >= best)) continue;
        found = 1, best = ahead, side = i, place = across;
    }
    float t = found ? 1 - 1 / best : 1;
    u32 edge = b->around_count ? b->around[0] : 0;
    if (b->around_count > 1 && found) {
        u32 c0 = b->around[side < b->around_count ? side : b->around_count - 1];
        int next = (side + 1) % o->count;
        u32 c1 = b->around[next < b->around_count ? next : b->around_count - 1];
        edge = mix(c0, c1, place < 0 ? 0 : place > 1 ? 1 : place);
    }
    float focus = (b->focus.x + b->focus.y) / 2;
    if (focus > 0) t = focus < 1 ? t / (1 - focus) : 1;
    return color_at(b, t > 1 ? 1 : t, edge, b->argb);
}

int WIN(GdipCreateLineBrush, 24)
GdipCreateLineBrush(const PointF *a, const PointF *b, u32 from, u32 to, int wrap, Brush **out) {
    if (!a || !b || wrap < 0 || wrap >= WRAP_CLAMP) return GP_INVALID;
    if (a->x == b->x && a->y == b->y) return GP_NO_MEMORY; // as Windows answers
    int status = gp_brush_new(BRUSH_LINE, out);
    if (status) return status;
    Brush *line = *out;
    line->from = *a, line->to = *b, line->argb = from, line->back = to, line->wrap = wrap;
    float x = a->x < b->x ? a->x : b->x, y = a->y < b->y ? a->y : b->y;
    line->rect = (RectF){x, y, a->x + b->x - 2 * x, a->y + b->y - 2 * y};
    return GP_OK;
}
int WIN(GdipCreateLineBrushI, 24)
GdipCreateLineBrushI(const PointI *a, const PointI *b, u32 from, u32 to, int wrap, Brush **out) {
    if (!a || !b) return GP_INVALID;
    PointF f = {(float)a->x, (float)a->y}, g = {(float)b->x, (float)b->y};
    return GdipCreateLineBrush(&f, &g, from, to, wrap, out);
}
int WIN(GdipCreateLineBrushFromRectWithAngle, 28)
GdipCreateLineBrushFromRectWithAngle(const RectF *r, u32 from, u32 to, float angle, int scaled, int wrap, Brush **out) {
    if (!r || !out || !(r->w != 0) || !(r->h != 0)) return r && out ? GP_NO_MEMORY : GP_INVALID;
    Matrix turn = gp_rotation(angle);
    float c = turn.m[0], s = turn.m[1], w = r->w < 0 ? -r->w : r->w, h = r->h < 0 ? -r->h : r->h;
    // The gradient reaches from corner to corner. A scaled angle is one of
    // the square that the rectangle was stretched from.
    float x = scaled ? c / w : c, y = scaled ? s / h : s;
    float span = (x < 0 ? -x : x) * w + (y < 0 ? -y : y) * h, square = x * x + y * y;
    x *= span / square / 2, y *= span / square / 2;
    PointF mid = {r->x + r->w / 2, r->y + r->h / 2}, a = {mid.x - x, mid.y - y}, b = {mid.x + x, mid.y + y};
#ifdef _M_ARM64
    // Keep axis-aligned starts exact. A rounded reciprocal can place
    // the first sample just below zero, wrapping it to the last color.
    if (angle == 0) a.x = r->x + (r->w < 0 ? r->w : 0), b.x = a.x + w, a.y = b.y = mid.y;
    if (angle == 90) a.y = r->y + (r->h < 0 ? r->h : 0), b.y = a.y + h, a.x = b.x = mid.x;
#endif
    int status = GdipCreateLineBrush(&a, &b, from, to, wrap, out);
    if (!status) (*out)->rect = *r;
    return status;
}
int WIN(GdipCreateLineBrushFromRectWithAngleI, 28)
GdipCreateLineBrushFromRectWithAngleI(const int *r, u32 from, u32 to, float angle, int scaled, int wrap, Brush **out) {
    if (!r) return GP_INVALID;
    RectF f = {(float)r[0], (float)r[1], (float)r[2], (float)r[3]};
    return GdipCreateLineBrushFromRectWithAngle(&f, from, to, angle, scaled, wrap, out);
}
int WIN(GdipCreateLineBrushFromRect, 24)
GdipCreateLineBrushFromRect(const RectF *r, u32 from, u32 to, int mode, int wrap, Brush **out) {
    static const float angles[] = {0, 90, 45, 135};
    if (mode < 0 || mode > 3) return GP_INVALID;
    return GdipCreateLineBrushFromRectWithAngle(r, from, to, angles[mode], 1, wrap, out);
}
int WIN(GdipCreateLineBrushFromRectI, 24)
GdipCreateLineBrushFromRectI(const int *r, u32 from, u32 to, int mode, int wrap, Brush **out) {
    if (!r) return GP_INVALID;
    RectF f = {(float)r[0], (float)r[1], (float)r[2], (float)r[3]};
    return GdipCreateLineBrushFromRect(&f, from, to, mode, wrap, out);
}
int WIN(GdipSetLineColors, 12) GdipSetLineColors(Brush *b, u32 from, u32 to) {
    if (!b || b->kind != BRUSH_LINE) return GP_INVALID;
    b->argb = from, b->back = to;
    return GP_OK;
}
int WIN(GdipGetLineColors, 8) GdipGetLineColors(const Brush *b, u32 *out) {
    if (!b || !out || b->kind != BRUSH_LINE) return GP_INVALID;
    out[0] = b->argb, out[1] = b->back;
    return GP_OK;
}
static int get_blend(const Blend *b, void *values, float *places, int count) {
    if (!values || !places || count <= 0) return GP_INVALID;
    int have = b->count ? b->count : 1;
    if (count < have) return GP_SMALL_BUFFER;
    float whole = 1;
    __builtin_memcpy(values, b->count ? b->values : &whole, (size_t)have * 4);
    for (int i = 0; i < have; ++i) places[i] = b->count ? b->places[i] : 0;
    return GP_OK;
}
// A ramp to `focus` and back. The sigma form eases in and out.
static int set_ramp(Blend *b, float focus, float scale, int eased) {
    if (!(focus >= 0 && focus <= 1 && scale >= 0 && scale <= 1)) return GP_INVALID;
    enum { STEPS = 32 };
    float values[2 * STEPS + 1], places[2 * STEPS + 1];
    int count = 0, steps = eased ? STEPS : 1;
    for (int i = 0; i <= 2 * steps; ++i) {
        int up = i <= steps;
        float t = (float)(up ? i : 2 * steps - i) / (float)steps;
        if ((up && focus == 0 && i < steps) || (!up && focus == 1)) continue;
        places[count] = up ? focus * t : 1 - (1 - focus) * t;
        values[count++] = scale * (eased ? (float)(.5 - .5 * cos(3.14159265358979 * t)) : t);
    }
    return gp_blend_set(b, values, places, count, 4);
}
#define BLENDS(Name, wanted) \
    int WIN(GdipSet##Name##Blend, 16) \
    GdipSet##Name##Blend(Brush *b, const float *factors, const float *places, int count) { \
        if (!b || b->kind != wanted) return GP_INVALID; \
        int status = gp_blend_set(&b->blend, factors, places, count, 4); \
        if (!status) gp_blend_free(&b->preset); \
        return status; \
    } \
    int WIN(GdipGet##Name##Blend, 16) \
    GdipGet##Name##Blend(const Brush *b, float *factors, float *places, int count) { \
        return b && b->kind == wanted ? get_blend(&b->blend, factors, places, count) : GP_INVALID; \
    } \
    int WIN(GdipGet##Name##BlendCount, 8) GdipGet##Name##BlendCount(const Brush *b, int *out) { \
        if (!b || !out || b->kind != wanted) return GP_INVALID; \
        *out = b->blend.count ? b->blend.count : 1; \
        return GP_OK; \
    } \
    int WIN(GdipSet##Name##PresetBlend, 16) \
    GdipSet##Name##PresetBlend(Brush *b, const u32 *colors, const float *places, int count) { \
        if (!b || b->kind != wanted || count < 2) return GP_INVALID; \
        return gp_blend_set(&b->preset, colors, places, count, 4); \
    } \
    int WIN(GdipGet##Name##PresetBlend, 16) \
    GdipGet##Name##PresetBlend(const Brush *b, u32 *colors, float *places, int count) { \
        if (!b || b->kind != wanted || !b->preset.count) return GP_INVALID; \
        return get_blend(&b->preset, colors, places, count); \
    } \
    int WIN(GdipGet##Name##PresetBlendCount, 8) GdipGet##Name##PresetBlendCount(const Brush *b, int *out) { \
        if (!b || !out || b->kind != wanted) return GP_INVALID; \
        *out = b->preset.count; \
        return GP_OK; \
    } \
    int WIN(GdipSet##Name##LinearBlend, 12) GdipSet##Name##LinearBlend(Brush *b, float focus, float scale) { \
        return b && b->kind == wanted ? set_ramp(&b->blend, focus, scale, 0) : GP_INVALID; \
    } \
    int WIN(GdipSet##Name##SigmaBlend, 12) GdipSet##Name##SigmaBlend(Brush *b, float focus, float scale) { \
        return b && b->kind == wanted ? set_ramp(&b->blend, focus, scale, 1) : GP_INVALID; \
    } \
    int WIN(GdipGet##Name##Rect, 8) GdipGet##Name##Rect(const Brush *b, RectF *out) { \
        if (!b || !out || b->kind != wanted) return GP_INVALID; \
        *out = b->rect; \
        return GP_OK; \
    } \
    int WIN(GdipGet##Name##RectI, 8) GdipGet##Name##RectI(const Brush *b, int *out) { \
        if (!b || !out || b->kind != wanted) return GP_INVALID; \
        out[0] = gp_round(b->rect.x), out[1] = gp_round(b->rect.y); \
        out[2] = gp_round(b->rect.w), out[3] = gp_round(b->rect.h); \
        return GP_OK; \
    }
BLENDS(Line, BRUSH_LINE)
BLENDS(PathGradient, BRUSH_PATH)
#undef BLENDS
GP_BRUSH_TRANSFORM(Line, BRUSH_LINE)
GP_BRUSH_TRANSFORM(PathGradient, BRUSH_PATH)
GP_BRUSH_VALUE(LineWrapMode, int, wrap, BRUSH_LINE, value >= 0 && value < WRAP_CLAMP)
GP_BRUSH_VALUE(LineGammaCorrection, int, gamma, BRUSH_LINE, 1)
GP_BRUSH_VALUE(PathGradientWrapMode, int, wrap, BRUSH_PATH, value >= 0 && value <= WRAP_CLAMP)
GP_BRUSH_VALUE(PathGradientGammaCorrection, int, gamma, BRUSH_PATH, 1)
GP_BRUSH_VALUE(PathGradientCenterColor, u32, argb, BRUSH_PATH, 1)

static int outline(Brush *b, const Path *path) {
    Path copy;
    int status = gp_path_copy(path, &copy);
    if (status) return status;
    gp_path_free(&b->path);
    b->path = copy;
    b->rect = gp_path_bounds(&copy, NULL);
    b->center = (PointF){0, 0};
    for (int i = 0; i < copy.count; ++i) {
        b->center.x += copy.points[i].x / (float)copy.count;
        b->center.y += copy.points[i].y / (float)copy.count;
    }
    return GP_OK;
}
int WIN(GdipCreatePathGradientFromPath, 8) GdipCreatePathGradientFromPath(const Path *path, Brush **out) {
    if (!path || path->count < 2) return path ? GP_NO_MEMORY : GP_INVALID;
    int status = gp_brush_new(BRUSH_PATH, out);
    if (status) return status;
    Brush *b = *out;
    b->wrap = WRAP_CLAMP, b->argb = 0xff000000, b->around_count = 1;
    status = outline(b, path);
    if (!status && !(b->around = malloc(4))) status = GP_NO_MEMORY;
    if (status) {
        gp_brush_free(b);
        *out = NULL;
    } else b->around[0] = 0xffffffff;
    return status;
}
int WIN(GdipCreatePathGradient, 16) GdipCreatePathGradient(const PointF *points, int count, int wrap, Brush **out) {
    if (!points || count < 2 || wrap < 0 || wrap > WRAP_CLAMP) return GP_INVALID;
    Path path;
    gp_path_init(&path, FILL_ALTERNATE);
    int status = gp_path_closed(&path, points, count, PT_LINE);
    if (!status) status = GdipCreatePathGradientFromPath(&path, out);
    if (!status) (*out)->wrap = wrap;
    gp_path_free(&path);
    return status;
}
int WIN(GdipCreatePathGradientI, 16) GdipCreatePathGradientI(const PointI *points, int count, int wrap, Brush **out) {
    if (!points || count < 2 || count > 1 << 20) return GP_INVALID;
    PointF *f = malloc((size_t)count * sizeof *f);
    if (!f) return GP_NO_MEMORY;
    for (int i = 0; i < count; ++i) f[i] = (PointF){(float)points[i].x, (float)points[i].y};
    int status = GdipCreatePathGradient(f, count, wrap, out);
    free(f);
    return status;
}
int WIN(GdipSetPathGradientPath, 8) GdipSetPathGradientPath(Brush *b, const Path *path) {
    return b && b->kind == BRUSH_PATH && path && path->count > 1 ? outline(b, path) : GP_INVALID;
}
int WIN(GdipGetPathGradientPath, 8) GdipGetPathGradientPath(const Brush *b, Path *out) {
    if (!b || b->kind != BRUSH_PATH || !out) return GP_INVALID;
    Path copy;
    int status = gp_path_copy(&b->path, &copy);
    if (status) return status;
    gp_path_free(out);
    *out = copy;
    return GP_OK;
}
int WIN(GdipSetPathGradientCenterPoint, 8) GdipSetPathGradientCenterPoint(Brush *b, const PointF *at) {
    if (!b || b->kind != BRUSH_PATH || !at) return GP_INVALID;
    b->center = *at;
    return GP_OK;
}
int WIN(GdipSetPathGradientCenterPointI, 8) GdipSetPathGradientCenterPointI(Brush *b, const PointI *at) {
    PointF f = at ? (PointF){(float)at->x, (float)at->y} : (PointF){0, 0};
    return GdipSetPathGradientCenterPoint(b, at ? &f : NULL);
}
int WIN(GdipGetPathGradientCenterPoint, 8) GdipGetPathGradientCenterPoint(const Brush *b, PointF *out) {
    if (!b || b->kind != BRUSH_PATH || !out) return GP_INVALID;
    *out = b->center;
    return GP_OK;
}
int WIN(GdipGetPathGradientCenterPointI, 8) GdipGetPathGradientCenterPointI(const Brush *b, PointI *out) {
    if (!b || b->kind != BRUSH_PATH || !out) return GP_INVALID;
    *out = (PointI){gp_round(b->center.x), gp_round(b->center.y)};
    return GP_OK;
}
int WIN(GdipGetPathGradientPointCount, 8) GdipGetPathGradientPointCount(const Brush *b, int *out) {
    if (!b || b->kind != BRUSH_PATH || !out) return GP_INVALID;
    *out = b->path.count;
    return GP_OK;
}
int WIN(GdipSetPathGradientFocusScales, 12) GdipSetPathGradientFocusScales(Brush *b, float x, float y) {
    if (!b || b->kind != BRUSH_PATH) return GP_INVALID;
    b->focus = (PointF){x, y};
    return GP_OK;
}
int WIN(GdipGetPathGradientFocusScales, 12) GdipGetPathGradientFocusScales(const Brush *b, float *x, float *y) {
    if (!b || b->kind != BRUSH_PATH || !x || !y) return GP_INVALID;
    *x = b->focus.x, *y = b->focus.y;
    return GP_OK;
}
int WIN(GdipSetPathGradientSurroundColorsWithCount, 12)
GdipSetPathGradientSurroundColorsWithCount(Brush *b, const u32 *colors, int *count) {
    if (!b || b->kind != BRUSH_PATH || !colors || !count || *count <= 0 || *count > b->path.count) return GP_INVALID;
    int n = *count;
    while (n > 1 && colors[n - 1] == colors[0]) --n;
    if (n > 1) n = *count;
    u32 *next = malloc((size_t)n * 4);
    if (!next) return GP_NO_MEMORY;
    for (int i = 0; i < n; ++i) next[i] = colors[i];
    if (b->around) free(b->around);
    b->around = next;
    b->around_count = n;
    return GP_OK;
}
int WIN(GdipGetPathGradientSurroundColorCount, 8) GdipGetPathGradientSurroundColorCount(const Brush *b, int *out) {
    if (!b || b->kind != BRUSH_PATH || !out) return GP_INVALID;
    *out = b->path.count;
    return GP_OK;
}
int WIN(GdipGetPathGradientSurroundColorsWithCount, 12)
GdipGetPathGradientSurroundColorsWithCount(const Brush *b, u32 *out, int *count) {
    if (!b || b->kind != BRUSH_PATH || !out || !count || *count < b->path.count) return GP_INVALID;
    for (int i = 0; i < b->path.count; ++i) out[i] = b->around[i < b->around_count ? i : b->around_count - 1];
    *count = b->around_count;
    return GP_OK;
}
