// SPDX-License-Identifier: MIT
// Shapes on a graphics object: filling, lines, and how pixels blend.
#include "emfplus.h"

typedef struct {
    Graphics *g;
    Span area;
    const u8 *mask;
    ColorFn color;
    const void *source;
} Target;
static u32 fade(u32 color, unsigned coverage) {
    return (color & 0xffffff) | (((color >> 24) * coverage + 127) / 255) << 24;
}
static void put(const Target *t, int x, int y, unsigned coverage) {
    if (t->mask && !t->mask[(size_t)(y - t->area.t) * (size_t)(t->area.r - t->area.l) + (size_t)(x - t->area.l)]) return;
    const Bitmap *b = t->g->target;
    u32 *out = b->pixels + (ptrdiff_t)y * b->pitch + x, solid = b->rgb ? 0xff000000u : 0, front = t->color(t->source, x, y);
    // Copying replaces what is there. Pixels at a smooth edge get the part of
    // the alpha channel that the shape covers.
    if (t->g->state.compositing && !solid) *out = coverage == 255 ? front : fade(front, coverage);
    else if (t->g->state.compositing) *out = gp_over(fade(front | solid, coverage), *out | solid, 0);
    else *out = gp_over(coverage == 255 ? front : fade(front, coverage), *out | solid, t->g->state.quality);
}
static int put_row(void *context, int y, int x, int count, const u8 *coverage) {
    for (int i = 0; i < count; ++i)
        if (coverage[i]) put(context, x + i, y, coverage[i]);
    return GP_OK;
}
static int smooth(const Graphics *g) { return g->state.smoothing == 2 || g->state.smoothing > 3; }
// Without an offset, whole numbers lie in the middle of the pixels.
static float pixel_shift(const Graphics *g) { return g->state.pixel_offset == 2 || g->state.pixel_offset == 4 ? 0 : .5f; }

static int begin(Graphics *g, Target *t, RectF bounds, u8 **mask) {
    int status = gp_usable(g);
    *mask = NULL;
    if (status) return status;
    if (!gp_begin_draw(g)) return GP_INVALID;
    t->g = g;
    t->area = gp_target_span(g);
    Span *a = &t->area;
    if (!(bounds.x < (float)a->r && bounds.y < (float)a->b && bounds.x + bounds.w >= 0 && bounds.y + bounds.h >= 0)) a->r = a->l;
    else {
        if (bounds.x > 0) a->l = (int)bounds.x;
        if (bounds.y > 0) a->t = (int)bounds.y;
        if (bounds.x + bounds.w + 1 < (float)a->r) a->r = (int)(bounds.x + bounds.w) + 1;
        if (bounds.y + bounds.h + 1 < (float)a->b) a->b = (int)(bounds.y + bounds.h) + 1;
        status = gp_clip_mask(g, a, mask);
    }
    t->mask = *mask;
    return status;
}
int gp_draw_shape(Graphics *g, const Path *device, ColorFn color, const void *source) {
    Target t = {.color = color, .source = source};
    u8 *mask;
    int status = begin(g, &t, gp_path_bounds(device, NULL), &mask);
    if (!status && t.area.r > t.area.l) status = gp_raster(device, t.area, smooth(g), put_row, &t);
    if (mask) free(mask);
    return status;
}

typedef struct {
    Paint paint;
    float middle;
} Fill;
static u32 fill_color(const void *source, int x, int y) {
    const Fill *f = source;
    return gp_paint_at(&f->paint, (float)x + f->middle, (float)y + f->middle);
}
static int with_brush(Graphics *g, const Brush *brush, const Matrix *m, Fill *f) {
    f->middle = .5f - pixel_shift(g);
    return gp_paint_begin(&f->paint, brush, m, (PointF){(float)g->state.origin.x, (float)g->state.origin.y});
}
static int fill_flat(Graphics *g, Path *flat, const Brush *brush, const Matrix *m) {
    float shift = pixel_shift(g);
    Matrix move = {{1, 0, 0, 1, shift, shift}};
    gp_path_transform(flat, &move);
    Fill f;
    int status = with_brush(g, brush, m, &f);
    if (!status) status = gp_draw_shape(g, flat, fill_color, &f);
    gp_paint_end(&f.paint);
    return status;
}
int gp_fill_path(Graphics *g, const Path *path, const Brush *brush) {
    int status = path && brush ? gp_usable(g) : GP_INVALID;
    if (status) return status;
    if (GP_META(g)) return gp_meta_fill(g, path, brush);
    Matrix m = gp_to_device(g);
    Path flat;
    status = gp_path_flatten(path, &m, .1f, &flat);
    if (!status) status = fill_flat(g, &flat, brush, &m);
    gp_path_free(&flat);
    return status;
}
// Lines of one pixel visit each pixel along them once. The first one was
// drawn already with `skip` 1, both ends with 2.
static void thin_line(const Target *t, PointF a, PointF b, int skip) {
    float limit = 1e6f;
    if (!(a.x > -limit && a.x < limit && a.y > -limit && a.y < limit && b.x > -limit && b.x < limit && b.y > -limit && b.y < limit)) return;
    int x = gp_round(a.x), y = gp_round(a.y), dx = gp_round(b.x) - x, dy = gp_round(b.y) - y;
    int sx = dx < 0 ? -1 : 1, sy = dy < 0 ? -1 : 1;
    dx *= sx, dy *= sy;
    int flat = dx >= dy, steps = flat ? dx : dy, side = flat ? dy : dx, rest = steps / 2;
    for (int i = 0; i <= steps; ++i) {
        if ((!skip || i) && (skip < 2 || i < steps) && x >= t->area.l && x < t->area.r && y >= t->area.t && y < t->area.b) put(t, x, y, 255);
        if (flat) x += sx;
        else y += sy;
        if ((rest -= side) < 0) {
            rest += steps;
            if (flat) y += sy;
            else x += sx;
        }
    }
}
static int thin_path(Graphics *g, const Path *path, const Brush *brush, const Matrix *m) {
    Path flat;
    Fill f;
    u8 *mask = NULL;
    int status = gp_path_flatten(path, m, .1f, &flat);
    if (status) return status;
    status = with_brush(g, brush, m, &f);
    Target t = {.color = fill_color, .source = &f};
    RectF r = gp_path_bounds(&flat, NULL);
    if (!status) status = begin(g, &t, (RectF){r.x - 1, r.y - 1, r.w + 2, r.h + 2}, &mask);
    for (int i = 0, first = 0; i < flat.count && !status && t.area.r > t.area.l; ++i) {
        int kind = flat.types[i] & PT_KIND, next = i + 1 < flat.count && (flat.types[i + 1] & PT_KIND) != PT_START;
        if (kind == PT_START) first = i;
        if (next) thin_line(&t, flat.points[i], flat.points[i + 1], i != first);
        else if (flat.types[i] & PT_CLOSE && i != first) {
            PointF a = flat.points[i], b = flat.points[first];
            thin_line(&t, b, a, 2);
        }
    }
    if (mask) free(mask);
    gp_paint_end(&f.paint);
    gp_path_free(&flat);
    return status;
}
int gp_draw_path(Graphics *g, const Path *path, const Pen *pen) {
    int status = path && pen ? gp_usable(g) : GP_INVALID;
    if (status) return status;
    if (GP_META(g)) return gp_meta_draw(g, path, pen);
    Matrix m = gp_to_device(g);
    float unit = gp_unit_scale(g, pen->unit), width = pen->width * (pen->unit ? unit : gp_scale_of(&m));
    if (width <= 1.001f && !smooth(g) && !pen->dash_style && !pen->start_shape && !pen->end_shape && pen->start < CAP_NO_ANCHOR &&
        pen->end < CAP_NO_ANCHOR)
        return thin_path(g, path, pen->brush, &m);
    Path outline;
    status = gp_pen_outline(pen, path, &m, unit, .1f, &outline);
    if (!status) status = fill_flat(g, &outline, pen->brush, &m);
    gp_path_free(&outline);
    return status;
}

int WIN(GdipFillPath, 12) GdipFillPath(Graphics *g, const Brush *b, const Path *p) { return gp_fill_path(g, p, b); }
int WIN(GdipDrawPath, 12) GdipDrawPath(Graphics *g, const Pen *pen, const Path *p) { return gp_draw_path(g, p, pen); }

// Draws or fills what `add` puts into a new path. Exactly one tool is given.
#define SHAPE(fill, add) \
    Path path; \
    gp_path_init(&path, fill); \
    int status = add; \
    if (!status && path.count) status = PAINT; \
    gp_path_free(&path); \
    return status
#define PAINT gp_fill_path(g, &path, b)
int WIN(GdipFillRectangles, 16) GdipFillRectangles(Graphics *g, const Brush *b, const RectF *r, int count) {
    if (!b || !r || count <= 0) return GP_INVALID;
    int status = gp_usable(g);
    for (int i = 0; i < count && !status; ++i) {
        Path path;
        gp_path_init(&path, FILL_ALTERNATE);
        if (r[i].w > 0 && r[i].h > 0) status = gp_path_rect(&path, r[i]);
        if (!status && path.count) status = gp_fill_path(g, &path, b);
        gp_path_free(&path);
    }
    return status;
}
int WIN(GdipFillRectangle, 24) GdipFillRectangle(Graphics *g, const Brush *b, float x, float y, float w, float h) {
    RectF r = {x, y, w, h};
    return GdipFillRectangles(g, b, &r, 1);
}
int WIN(GdipFillRectangleI, 24) GdipFillRectangleI(Graphics *g, const Brush *b, int x, int y, int w, int h) {
    return GdipFillRectangle(g, b, (float)x, (float)y, (float)w, (float)h);
}
int WIN(GdipFillRectanglesI, 16) GdipFillRectanglesI(Graphics *g, const Brush *b, const int *r, int count) {
    if (!r || count <= 0) return GP_INVALID;
    int status = GP_OK;
    for (int i = 0; i < count && !status; ++i, r += 4) status = GdipFillRectangleI(g, b, r[0], r[1], r[2], r[3]);
    return status;
}
int WIN(GdipFillEllipse, 24) GdipFillEllipse(Graphics *g, const Brush *b, float x, float y, float w, float h) {
    SHAPE(FILL_ALTERNATE, GdipAddPathEllipse(&path, x, y, w, h));
}
int WIN(GdipFillEllipseI, 24) GdipFillEllipseI(Graphics *g, const Brush *b, int x, int y, int w, int h) {
    return GdipFillEllipse(g, b, (float)x, (float)y, (float)w, (float)h);
}
int WIN(GdipFillPie, 32)
GdipFillPie(Graphics *g, const Brush *b, float x, float y, float w, float h, float start, float sweep) {
    SHAPE(FILL_ALTERNATE, GdipAddPathPie(&path, x, y, w, h, start, sweep));
}
int WIN(GdipFillPieI, 32) GdipFillPieI(Graphics *g, const Brush *b, int x, int y, int w, int h, float start, float sweep) {
    return GdipFillPie(g, b, (float)x, (float)y, (float)w, (float)h, start, sweep);
}
int WIN(GdipFillPolygon, 20) GdipFillPolygon(Graphics *g, const Brush *b, const PointF *p, int count, int fill) {
    SHAPE(fill & 1, GdipAddPathPolygon(&path, p, count));
}
int WIN(GdipFillPolygonI, 20) GdipFillPolygonI(Graphics *g, const Brush *b, const PointI *p, int count, int fill) {
    SHAPE(fill & 1, GdipAddPathPolygonI(&path, p, count));
}
int WIN(GdipFillPolygon2, 16) GdipFillPolygon2(Graphics *g, const Brush *b, const PointF *p, int count) { return GdipFillPolygon(g, b, p, count, 0); }
int WIN(GdipFillPolygon2I, 16) GdipFillPolygon2I(Graphics *g, const Brush *b, const PointI *p, int count) { return GdipFillPolygonI(g, b, p, count, 0); }
int WIN(GdipFillClosedCurve2, 24)
GdipFillClosedCurve2(Graphics *g, const Brush *b, const PointF *p, int count, float tension, int fill) {
    SHAPE(fill & 1, GdipAddPathClosedCurve2(&path, p, count, tension));
}
int WIN(GdipFillClosedCurve2I, 24)
GdipFillClosedCurve2I(Graphics *g, const Brush *b, const PointI *p, int count, float tension, int fill) {
    SHAPE(fill & 1, GdipAddPathClosedCurve2I(&path, p, count, tension));
}
int WIN(GdipFillClosedCurve, 16) GdipFillClosedCurve(Graphics *g, const Brush *b, const PointF *p, int count) { return GdipFillClosedCurve2(g, b, p, count, .5f, 0); }
int WIN(GdipFillClosedCurveI, 16) GdipFillClosedCurveI(Graphics *g, const Brush *b, const PointI *p, int count) { return GdipFillClosedCurve2I(g, b, p, count, .5f, 0); }
// The region becomes the clip for a rectangle that covers everything.
int WIN(GdipFillRegion, 12) GdipFillRegion(Graphics *g, const Brush *b, const Region *r) {
    int status = b && r ? gp_usable(g) : GP_INVALID;
    if (status) return status;
    if (GP_META(g)) { // as a clip, too
        RectF area = {0, 0, 0, 0};
        unsigned id;
        status = GdipSaveGraphics(g, &id);
        if (!status) status = GdipSetClipRegion(g, r, COMBINE_INTERSECT);
        if (!status) status = GdipGetVisibleClipBounds(g, &area);
        if (!status && area.w > 0 && area.h > 0) status = GdipFillRectangles(g, b, &area, 1);
        int after = GdipRestoreGraphics(g, id);
        return status ? status : after;
    }
    Region kept;
    status = gp_region_copy(&g->state.clip, &kept);
    if (status) return status;
    status = GdipSetClipRegion(g, r, COMBINE_INTERSECT);
    Matrix m = gp_to_device(g);
    Path all;
    gp_path_init(&all, FILL_ALTERNATE);
    if (!status) status = gp_path_rect(&all, (RectF){-1, -1, (float)g->target->width + 2, (float)g->target->height + 2});
    if (!status) status = fill_flat(g, &all, b, &m);
    gp_path_free(&all);
    gp_region_free(&g->state.clip);
    g->state.clip = kept;
    return status;
}
#undef PAINT
#define PAINT gp_draw_path(g, &path, pen)
int WIN(GdipDrawLine, 24) GdipDrawLine(Graphics *g, const Pen *pen, float a, float b, float c, float d) {
    SHAPE(0, GdipAddPathLine(&path, a, b, c, d));
}
int WIN(GdipDrawLineI, 24) GdipDrawLineI(Graphics *g, const Pen *pen, int a, int b, int c, int d) {
    return GdipDrawLine(g, pen, (float)a, (float)b, (float)c, (float)d);
}
int WIN(GdipDrawLines, 16) GdipDrawLines(Graphics *g, const Pen *pen, const PointF *p, int count) {
    if (count < 2) return GP_INVALID;
    SHAPE(0, GdipAddPathLine2(&path, p, count));
}
int WIN(GdipDrawLinesI, 16) GdipDrawLinesI(Graphics *g, const Pen *pen, const PointI *p, int count) {
    if (count < 2) return GP_INVALID;
    SHAPE(0, GdipAddPathLine2I(&path, p, count));
}
int WIN(GdipDrawRectangle, 24) GdipDrawRectangle(Graphics *g, const Pen *pen, float x, float y, float w, float h) {
    if (w <= 0 || h <= 0) return g && pen ? GP_OK : GP_INVALID;
    SHAPE(0, GdipAddPathRectangle(&path, x, y, w, h));
}
int WIN(GdipDrawRectangleI, 24) GdipDrawRectangleI(Graphics *g, const Pen *pen, int x, int y, int w, int h) {
    return GdipDrawRectangle(g, pen, (float)x, (float)y, (float)w, (float)h);
}
int WIN(GdipDrawRectangles, 16) GdipDrawRectangles(Graphics *g, const Pen *pen, const RectF *r, int count) {
    if (!r || count <= 0) return GP_INVALID;
    int status = GP_OK;
    for (int i = 0; i < count && !status; ++i) status = GdipDrawRectangle(g, pen, r[i].x, r[i].y, r[i].w, r[i].h);
    return status;
}
int WIN(GdipDrawRectanglesI, 16) GdipDrawRectanglesI(Graphics *g, const Pen *pen, const int *r, int count) {
    if (!r || count <= 0) return GP_INVALID;
    int status = GP_OK;
    for (int i = 0; i < count && !status; ++i, r += 4) status = GdipDrawRectangleI(g, pen, r[0], r[1], r[2], r[3]);
    return status;
}
int WIN(GdipDrawEllipse, 24) GdipDrawEllipse(Graphics *g, const Pen *pen, float x, float y, float w, float h) {
    SHAPE(0, GdipAddPathEllipse(&path, x, y, w, h));
}
int WIN(GdipDrawEllipseI, 24) GdipDrawEllipseI(Graphics *g, const Pen *pen, int x, int y, int w, int h) {
    return GdipDrawEllipse(g, pen, (float)x, (float)y, (float)w, (float)h);
}
int WIN(GdipDrawArc, 32)
GdipDrawArc(Graphics *g, const Pen *pen, float x, float y, float w, float h, float start, float sweep) {
    SHAPE(0, GdipAddPathArc(&path, x, y, w, h, start, sweep));
}
int WIN(GdipDrawArcI, 32) GdipDrawArcI(Graphics *g, const Pen *pen, int x, int y, int w, int h, float start, float sweep) {
    return GdipDrawArc(g, pen, (float)x, (float)y, (float)w, (float)h, start, sweep);
}
int WIN(GdipDrawPie, 32)
GdipDrawPie(Graphics *g, const Pen *pen, float x, float y, float w, float h, float start, float sweep) {
    SHAPE(0, GdipAddPathPie(&path, x, y, w, h, start, sweep));
}
int WIN(GdipDrawPieI, 32) GdipDrawPieI(Graphics *g, const Pen *pen, int x, int y, int w, int h, float start, float sweep) {
    return GdipDrawPie(g, pen, (float)x, (float)y, (float)w, (float)h, start, sweep);
}
int WIN(GdipDrawBezier, 40)
GdipDrawBezier(Graphics *g, const Pen *pen, float a, float b, float c, float d, float e, float f, float h, float i) {
    SHAPE(0, GdipAddPathBezier(&path, a, b, c, d, e, f, h, i));
}
int WIN(GdipDrawBezierI, 40) GdipDrawBezierI(Graphics *g, const Pen *pen, int a, int b, int c, int d, int e, int f, int h, int i) {
    return GdipDrawBezier(g, pen, (float)a, (float)b, (float)c, (float)d, (float)e, (float)f, (float)h, (float)i);
}
#define DRAW_POINTS(Name, Add) \
    int WIN(GdipDraw##Name, 16) GdipDraw##Name(Graphics *g, const Pen *pen, const PointF *p, int count) { \
        SHAPE(0, GdipAddPath##Add(&path, p, count)); \
    } \
    int WIN(GdipDraw##Name##I, 16) GdipDraw##Name##I(Graphics *g, const Pen *pen, const PointI *p, int count) { \
        SHAPE(0, GdipAddPath##Add##I(&path, p, count)); \
    }
DRAW_POINTS(Beziers, Beziers)
DRAW_POINTS(Polygon, Polygon)
DRAW_POINTS(Curve, Curve)
DRAW_POINTS(ClosedCurve, ClosedCurve)
#undef DRAW_POINTS
#define DRAW_TENSION(Name) \
    int WIN(GdipDraw##Name, 20) GdipDraw##Name(Graphics *g, const Pen *pen, const PointF *p, int count, float tension) { \
        SHAPE(0, GdipAddPath##Name(&path, p, count, tension)); \
    } \
    int WIN(GdipDraw##Name##I, 20) GdipDraw##Name##I(Graphics *g, const Pen *pen, const PointI *p, int count, float tension) { \
        SHAPE(0, GdipAddPath##Name##I(&path, p, count, tension)); \
    }
DRAW_TENSION(Curve2)
DRAW_TENSION(ClosedCurve2)
#undef DRAW_TENSION
int WIN(GdipDrawCurve3, 28)
GdipDrawCurve3(Graphics *g, const Pen *pen, const PointF *p, int count, int offset, int segments, float tension) {
    SHAPE(0, GdipAddPathCurve3(&path, p, count, offset, segments, tension));
}
int WIN(GdipDrawCurve3I, 28)
GdipDrawCurve3I(Graphics *g, const Pen *pen, const PointI *p, int count, int offset, int segments, float tension) {
    SHAPE(0, GdipAddPathCurve3I(&path, p, count, offset, segments, tension));
}
static u32 plain(const void *source, int x, int y) {
    (void)x, (void)y;
    return *(const u32 *)source;
}
// Clearing replaces the pixels inside of the clip, whatever the way of compositing.
int WIN(GdipGraphicsClear, 8) GdipGraphicsClear(Graphics *g, u32 color) {
    int status = gp_usable(g);
    if (status) return status;
    if (GP_META(g)) return gp_meta_state(g, PLUS_CLEAR, 0, &color, 4);
    Path all;
    gp_path_init(&all, FILL_ALTERNATE);
    status = gp_path_rect(&all, (RectF){0, 0, (float)g->target->width, (float)g->target->height});
    int kept = g->state.compositing;
    g->state.compositing = 1;
    if (!status) status = gp_draw_shape(g, &all, plain, &color);
    g->state.compositing = kept;
    gp_path_free(&all);
    return status;
}
// Drawing happens at once. Only the memory of a bitmap section can wait.
extern void wxe_dc_end(uintptr_t);
int WIN(GdipFlush, 8) GdipFlush(Graphics *g, int intention) {
    (void)intention;
    if (!g) return GP_INVALID;
    if (g->dc) wxe_dc_end(g->dc);
    return GP_OK;
}
