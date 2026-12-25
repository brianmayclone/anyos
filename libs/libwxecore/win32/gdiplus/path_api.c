// SPDX-License-Identifier: MIT
// Paths of programs: the exported functions around path.c.
#include "objects.h"

int WIN(GdipCreatePath, 8) GdipCreatePath(int fill, Path **out) {
    if (!out || fill < 0 || fill > 1) return GP_INVALID;
    *out = NULL;
    if (!gdip_active()) return 18;
    Path *p = malloc(sizeof *p);
    if (!p) return GP_NO_MEMORY;
    gp_path_init(p, fill);
    *out = p;
    return GP_OK;
}
int WIN(GdipDeletePath, 4) GdipDeletePath(Path *p) {
    if (!p) return GP_INVALID;
    gp_path_free(p);
    free(p);
    return GP_OK;
}
int WIN(GdipClonePath, 8) GdipClonePath(const Path *p, Path **out) {
    if (!p || !out) return GP_INVALID;
    *out = NULL;
    Path *copy = malloc(sizeof *copy);
    if (!copy) return GP_NO_MEMORY;
    int status = gp_path_copy(p, copy);
    if (status) free(copy);
    else *out = copy;
    return status;
}
// Point types have to begin with a start, and curves come in threes.
int WIN(GdipCreatePath2, 20) GdipCreatePath2(const PointF *points, const u8 *types, int count, int fill, Path **out) {
    if (!points || !types || count < 0 || !out) return GP_INVALID;
    int status = GdipCreatePath(fill, out);
    for (int i = 0; i < count && !status; ++i) status = gp_path_add(*out, points[i], i ? types[i] : PT_START);
    for (int i = 1, run = 0; i <= count && !status; ++i) {
        int bezier = i < count && (types[i] & PT_KIND) == PT_BEZIER;
        if (!bezier && run % 3) status = GP_INVALID;
        run = bezier ? run + 1 : 0;
    }
    if (status && *out) {
        GdipDeletePath(*out);
        *out = NULL;
    }
    return status;
}
static PointF *widen(const PointI *p, int count) {
    if (!p || count <= 0 || count > 1 << 22) return NULL;
    PointF *out = malloc((size_t)count * sizeof *out);
    for (int i = 0; out && i < count; ++i) out[i] = (PointF){(float)p[i].x, (float)p[i].y};
    return out;
}
// Calls the function for float points with a copy of whole ones.
#define WITH_POINTS(call) \
    PointF *f = widen(points, count); \
    if (!f) return points && count > 0 ? GP_NO_MEMORY : GP_INVALID; \
    int status = call; \
    free(f); \
    return status
int WIN(GdipCreatePath2I, 20) GdipCreatePath2I(const PointI *points, const u8 *types, int count, int fill, Path **out) {
    WITH_POINTS(GdipCreatePath2(f, types, count, fill, out));
}
int WIN(GdipResetPath, 4) GdipResetPath(Path *p) {
    if (!p) return GP_INVALID;
    gp_path_free(p);
    p->fill = FILL_ALTERNATE;
    return GP_OK;
}
int WIN(GdipGetPointCount, 8) GdipGetPointCount(const Path *p, int *out) {
    if (!p || !out) return GP_INVALID;
    *out = p->count;
    return GP_OK;
}
int WIN(GdipGetPathTypes, 12) GdipGetPathTypes(const Path *p, u8 *out, int count) {
    if (!p || !out || count < p->count) return GP_INVALID;
    for (int i = 0; i < p->count; ++i) out[i] = p->types[i];
    return GP_OK;
}
int WIN(GdipGetPathPoints, 12) GdipGetPathPoints(const Path *p, PointF *out, int count) {
    if (!p || !out || count < p->count) return GP_INVALID;
    for (int i = 0; i < p->count; ++i) out[i] = p->points[i];
    return GP_OK;
}
int WIN(GdipGetPathPointsI, 12) GdipGetPathPointsI(const Path *p, PointI *out, int count) {
    if (!p || !out || count < p->count) return GP_INVALID;
    for (int i = 0; i < p->count; ++i) out[i] = (PointI){gp_round(p->points[i].x), gp_round(p->points[i].y)};
    return GP_OK;
}
typedef struct {
    int count;
    PointF *points;
    u8 *types;
} PathData;
int WIN(GdipGetPathData, 8) GdipGetPathData(const Path *p, PathData *out) {
    if (!p || !out || !out->points || !out->types || out->count < p->count) return GP_INVALID;
    for (int i = 0; i < p->count; ++i) out->points[i] = p->points[i], out->types[i] = p->types[i];
    out->count = p->count;
    return GP_OK;
}
int WIN(GdipGetPathFillMode, 8) GdipGetPathFillMode(const Path *p, int *out) {
    if (!p || !out) return GP_INVALID;
    *out = p->fill;
    return GP_OK;
}
int WIN(GdipSetPathFillMode, 8) GdipSetPathFillMode(Path *p, int fill) {
    if (!p || fill < 0 || fill > 1) return GP_INVALID;
    p->fill = fill;
    return GP_OK;
}
int WIN(GdipGetPathLastPoint, 8) GdipGetPathLastPoint(const Path *p, PointF *out) {
    if (!p || !out || !p->count) return GP_INVALID;
    *out = p->points[p->count - 1];
    return GP_OK;
}
int WIN(GdipStartPathFigure, 4) GdipStartPathFigure(Path *p) {
    if (!p) return GP_INVALID;
    p->fresh = 1;
    return GP_OK;
}
int WIN(GdipClosePathFigure, 4) GdipClosePathFigure(Path *p) {
    if (!p) return GP_INVALID;
    if (p->count) p->types[p->count - 1] |= PT_CLOSE;
    p->fresh = 1;
    return GP_OK;
}
int WIN(GdipClosePathFigures, 4) GdipClosePathFigures(Path *p) {
    if (!p) return GP_INVALID;
    for (int i = 1; i <= p->count; ++i)
        if (i == p->count || (p->types[i] & PT_KIND) == PT_START) p->types[i - 1] |= PT_CLOSE;
    p->fresh = 1;
    return GP_OK;
}
int WIN(GdipSetPathMarker, 4) GdipSetPathMarker(Path *p) {
    if (!p) return GP_INVALID;
    if (p->count) p->types[p->count - 1] |= PT_MARKER;
    return GP_OK;
}
int WIN(GdipClearPathMarkers, 4) GdipClearPathMarkers(Path *p) {
    if (!p) return GP_INVALID;
    for (int i = 0; i < p->count; ++i) p->types[i] &= (u8)~PT_MARKER;
    return GP_OK;
}
// The figures keep their marks, the order of all points turns round.
int WIN(GdipReversePath, 4) GdipReversePath(Path *p) {
    if (!p) return GP_INVALID;
    Path out;
    gp_path_init(&out, p->fill);
    int status = GP_OK;
    for (int end = p->count; end > 0 && !status;) {
        int first = end - 1;
        while (first && (p->types[first] & PT_KIND) != PT_START) --first;
        u8 closed = p->types[end - 1] & PT_CLOSE;
        for (int i = end - 1; i >= first && !status; --i) {
            u8 kind = i == end - 1 ? PT_START : p->types[i + 1] & PT_KIND;
            status = gp_path_add(&out, p->points[i], (u8)(kind | (p->types[i] & PT_MARKER) | (i == first ? closed : 0)));
        }
        end = first;
    }
    if (status) {
        gp_path_free(&out);
        return status;
    }
    gp_path_free(p);
    *p = out;
    return GP_OK;
}

int WIN(GdipAddPathLine, 20) GdipAddPathLine(Path *p, float a, float b, float c, float d) {
    return p ? gp_path_segment(p, (PointF[]){{a, b}, {c, d}}, 2, PT_LINE) : GP_INVALID;
}
int WIN(GdipAddPathLineI, 20) GdipAddPathLineI(Path *p, int a, int b, int c, int d) {
    return GdipAddPathLine(p, (float)a, (float)b, (float)c, (float)d);
}
int WIN(GdipAddPathLine2, 12) GdipAddPathLine2(Path *p, const PointF *points, int count) {
    return p && points && count > 0 ? gp_path_segment(p, points, count, PT_LINE) : GP_INVALID;
}
int WIN(GdipAddPathLine2I, 12) GdipAddPathLine2I(Path *p, const PointI *points, int count) {
    WITH_POINTS(GdipAddPathLine2(p, f, count));
}
int WIN(GdipAddPathBeziers, 12) GdipAddPathBeziers(Path *p, const PointF *points, int count) {
    return p && points && count >= 4 && count % 3 == 1 ? gp_path_segment(p, points, count, PT_BEZIER) : GP_INVALID;
}
int WIN(GdipAddPathBeziersI, 12) GdipAddPathBeziersI(Path *p, const PointI *points, int count) {
    WITH_POINTS(GdipAddPathBeziers(p, f, count));
}
int WIN(GdipAddPathBezier, 36)
GdipAddPathBezier(Path *p, float a, float b, float c, float d, float e, float f, float g, float h) {
    return GdipAddPathBeziers(p, (PointF[]){{a, b}, {c, d}, {e, f}, {g, h}}, 4);
}
int WIN(GdipAddPathBezierI, 36) GdipAddPathBezierI(Path *p, int a, int b, int c, int d, int e, int f, int g, int h) {
    return GdipAddPathBezier(p, (float)a, (float)b, (float)c, (float)d, (float)e, (float)f, (float)g, (float)h);
}
int WIN(GdipAddPathArc, 28) GdipAddPathArc(Path *p, float x, float y, float w, float h, float start, float sweep) {
    return p ? gp_path_arc(p, (RectF){x, y, w, h}, start, sweep, 0) : GP_INVALID;
}
int WIN(GdipAddPathArcI, 28) GdipAddPathArcI(Path *p, int x, int y, int w, int h, float start, float sweep) {
    return GdipAddPathArc(p, (float)x, (float)y, (float)w, (float)h, start, sweep);
}
int WIN(GdipAddPathEllipse, 20) GdipAddPathEllipse(Path *p, float x, float y, float w, float h) {
    return p ? gp_path_arc(p, (RectF){x, y, w, h}, 0, 360, 1) : GP_INVALID;
}
int WIN(GdipAddPathEllipseI, 20) GdipAddPathEllipseI(Path *p, int x, int y, int w, int h) {
    return GdipAddPathEllipse(p, (float)x, (float)y, (float)w, (float)h);
}
int gp_path_pie(Path *p, RectF r, float start, float sweep) {
    if (sweep >= 360 || sweep <= -360) return gp_path_arc(p, r, 0, 360, 1);
    p->fresh = 1;
    int first = p->count, status = gp_path_add(p, (PointF){r.x + r.w / 2, r.y + r.h / 2}, PT_START);
    p->fresh = 0;
    if (!status) status = gp_path_arc(p, r, start, sweep, 0);
    if (status) p->count = first;
    else p->types[p->count - 1] |= PT_CLOSE;
    p->fresh = 1;
    return status;
}
int WIN(GdipAddPathPie, 28) GdipAddPathPie(Path *p, float x, float y, float w, float h, float start, float sweep) {
    return p ? gp_path_pie(p, (RectF){x, y, w, h}, start, sweep) : GP_INVALID;
}
int WIN(GdipAddPathPieI, 28) GdipAddPathPieI(Path *p, int x, int y, int w, int h, float start, float sweep) {
    return GdipAddPathPie(p, (float)x, (float)y, (float)w, (float)h, start, sweep);
}
int WIN(GdipAddPathRectangles, 12) GdipAddPathRectangles(Path *p, const RectF *r, int count) {
    if (!p || !r || count <= 0) return GP_INVALID;
    int status = GP_OK;
    for (int i = 0; i < count && !status; ++i)
        if (r[i].w && r[i].h) status = gp_path_rect(p, r[i]);
    return status;
}
int WIN(GdipAddPathRectangle, 20) GdipAddPathRectangle(Path *p, float x, float y, float w, float h) {
    RectF r = {x, y, w, h};
    return GdipAddPathRectangles(p, &r, 1);
}
int WIN(GdipAddPathRectangleI, 20) GdipAddPathRectangleI(Path *p, int x, int y, int w, int h) {
    return GdipAddPathRectangle(p, (float)x, (float)y, (float)w, (float)h);
}
int WIN(GdipAddPathRectanglesI, 12) GdipAddPathRectanglesI(Path *p, const int *r, int count) {
    if (!p || !r || count <= 0) return GP_INVALID;
    int status = GP_OK;
    for (int i = 0; i < count && !status; ++i, r += 4) status = GdipAddPathRectangleI(p, r[0], r[1], r[2], r[3]);
    return status;
}
int WIN(GdipAddPathPolygon, 12) GdipAddPathPolygon(Path *p, const PointF *points, int count) {
    if (!p || !points || count < 3) return GP_INVALID;
    if (points[0].x == points[count - 1].x && points[0].y == points[count - 1].y) --count;
    return gp_path_closed(p, points, count, PT_LINE);
}
int WIN(GdipAddPathPolygonI, 12) GdipAddPathPolygonI(Path *p, const PointI *points, int count) {
    WITH_POINTS(GdipAddPathPolygon(p, f, count));
}
// A cardinal spline through all points. The tension scales the tangents.
int gp_path_curve(Path *p, const PointF *points, int count, int offset, int segments, float tension, int closed) {
    if (!p || !points || count < 2 + closed || offset < 0 || segments < 1 || (!closed && segments > count - 1 - offset))
        return GP_INVALID;
    int total = segments * 3 + 1;
    PointF *c = malloc((size_t)total * sizeof *c);
    if (!c) return GP_NO_MEMORY;
    float k = tension / 3;
#define AT(i) points[closed ? ((i) % count + count) % count : (i) < 0 ? 0 : (i) >= count ? count - 1 : (i)]
    for (int s = 0; s < segments; ++s) {
        int i = offset + s;
        PointF before = AT(i - 1), a = AT(i), b = AT(i + 1), after = AT(i + 2);
        c[3 * s] = a;
        c[3 * s + 1] = (PointF){a.x + k * (b.x - before.x), a.y + k * (b.y - before.y)};
        c[3 * s + 2] = (PointF){b.x - k * (after.x - a.x), b.y - k * (after.y - a.y)};
        c[3 * s + 3] = b;
    }
#undef AT
    int status = closed ? gp_path_closed(p, c, total, PT_BEZIER) : gp_path_segment(p, c, total, PT_BEZIER);
    free(c);
    return status;
}
int WIN(GdipAddPathCurve3, 24)
GdipAddPathCurve3(Path *p, const PointF *points, int count, int offset, int segments, float tension) {
    return gp_path_curve(p, points, count, offset, segments, tension, 0);
}
int WIN(GdipAddPathCurve3I, 24)
GdipAddPathCurve3I(Path *p, const PointI *points, int count, int offset, int segments, float tension) {
    WITH_POINTS(gp_path_curve(p, f, count, offset, segments, tension, 0));
}
int WIN(GdipAddPathCurve2, 16) GdipAddPathCurve2(Path *p, const PointF *points, int count, float tension) {
    return gp_path_curve(p, points, count, 0, count - 1, tension, 0);
}
int WIN(GdipAddPathCurve2I, 16) GdipAddPathCurve2I(Path *p, const PointI *points, int count, float tension) {
    WITH_POINTS(gp_path_curve(p, f, count, 0, count - 1, tension, 0));
}
int WIN(GdipAddPathCurve, 12) GdipAddPathCurve(Path *p, const PointF *points, int count) { return GdipAddPathCurve2(p, points, count, .5f); }
int WIN(GdipAddPathCurveI, 12) GdipAddPathCurveI(Path *p, const PointI *points, int count) { return GdipAddPathCurve2I(p, points, count, .5f); }
int WIN(GdipAddPathClosedCurve2, 16) GdipAddPathClosedCurve2(Path *p, const PointF *points, int count, float tension) {
    return gp_path_curve(p, points, count, 0, count, tension, 1);
}
int WIN(GdipAddPathClosedCurve2I, 16) GdipAddPathClosedCurve2I(Path *p, const PointI *points, int count, float tension) {
    WITH_POINTS(gp_path_curve(p, f, count, 0, count, tension, 1));
}
int WIN(GdipAddPathClosedCurve, 12) GdipAddPathClosedCurve(Path *p, const PointF *points, int count) { return GdipAddPathClosedCurve2(p, points, count, .5f); }
int WIN(GdipAddPathClosedCurveI, 12) GdipAddPathClosedCurveI(Path *p, const PointI *points, int count) { return GdipAddPathClosedCurve2I(p, points, count, .5f); }
int WIN(GdipAddPathPath, 12) GdipAddPathPath(Path *p, const Path *more, int connect) {
    if (!p || !more) return GP_INVALID;
    int count = more->count, first = p->count, status = GP_OK; // `more` may be the same path
    int joins = connect && first && !p->fresh && !(p->types[first - 1] & PT_CLOSE);
    for (int i = 0; i < count && !status; ++i) {
        u8 type = more->types[i];
        if (!i) type = (u8)((type & ~PT_KIND) | (joins ? PT_LINE : PT_START));
        status = gp_path_add(p, more->points[i], type);
    }
    if (status) p->count = first;
    else if (count) p->fresh = !!(p->types[p->count - 1] & PT_CLOSE);
    return status;
}

int WIN(GdipTransformPath, 8) GdipTransformPath(Path *p, const Matrix *m) {
    if (!p) return GP_INVALID;
    if (m) gp_path_transform(p, m);
    return GP_OK;
}
int WIN(GdipFlattenPath, 12) GdipFlattenPath(Path *p, const Matrix *m, float tolerance) {
    if (!p) return GP_INVALID;
    Path flat;
    int status = gp_path_flatten(p, m, tolerance, &flat);
    if (status) return status;
    gp_path_free(p);
    *p = flat;
    return GP_OK;
}
static int widened(const Path *p, const Pen *pen, const Matrix *m, float tolerance, Path *out) {
    if (!p || !pen) return GP_INVALID;
    Matrix world = m ? *m : gp_identity();
    return gp_pen_outline(pen, p, &world, 1, tolerance, out);
}
int WIN(GdipWidenPath, 16) GdipWidenPath(Path *p, const Pen *pen, const Matrix *m, float tolerance) {
    Path out;
    int status = widened(p, pen, m, tolerance, &out);
    if (status) return status;
    gp_path_free(p);
    *p = out;
    return GP_OK;
}
int WIN(GdipWindingModeOutline, 12) GdipWindingModeOutline(Path *p, const Matrix *m, float tolerance) {
    int status = GdipFlattenPath(p, m, tolerance);
    if (!status) p->fill = FILL_WINDING;
    return status;
}
int WIN(GdipGetPathWorldBounds, 16)
GdipGetPathWorldBounds(const Path *p, RectF *out, const Matrix *m, const Pen *pen) {
    if (!p || !out) return GP_INVALID;
    *out = gp_path_bounds(p, m);
    if (!pen || !p->count) return GP_OK;
    Path wide;
    int status = widened(p, pen, m, .25f, &wide);
    if (status) return status;
    if (wide.count) *out = gp_path_bounds(&wide, NULL);
    gp_path_free(&wide);
    return GP_OK;
}
int WIN(GdipGetPathWorldBoundsI, 16)
GdipGetPathWorldBoundsI(const Path *p, int *out, const Matrix *m, const Pen *pen) {
    RectF r;
    int status = out ? GdipGetPathWorldBounds(p, &r, m, pen) : GP_INVALID;
    if (status) return status;
    out[0] = (int)gp_floor(r.x), out[1] = (int)gp_floor(r.y);
    out[2] = -(int)gp_floor(-r.x - r.w) - out[0], out[3] = -(int)gp_floor(-r.y - r.h) - out[1];
    return GP_OK;
}
// The graphics object would only scale the tolerance.
int WIN(GdipIsVisiblePathPoint, 20) GdipIsVisiblePathPoint(const Path *p, float x, float y, void *graphics, int *out) {
    (void)graphics;
    if (!p || !out) return GP_INVALID;
    Path flat;
    int status = gp_path_flatten(p, NULL, .1f, &flat);
    if (status) return status;
    *out = gp_path_contains(&flat, (PointF){x, y});
    gp_path_free(&flat);
    return GP_OK;
}
int WIN(GdipIsVisiblePathPointI, 20) GdipIsVisiblePathPointI(const Path *p, int x, int y, void *graphics, int *out) {
    return GdipIsVisiblePathPoint(p, (float)x, (float)y, graphics, out);
}
int WIN(GdipIsOutlineVisiblePathPoint, 24)
GdipIsOutlineVisiblePathPoint(const Path *p, float x, float y, const Pen *pen, void *graphics, int *out) {
    (void)graphics;
    Path wide;
    int status = out ? widened(p, pen, NULL, .1f, &wide) : GP_INVALID;
    if (status) return status;
    *out = gp_path_contains(&wide, (PointF){x, y});
    gp_path_free(&wide);
    return GP_OK;
}
int WIN(GdipIsOutlineVisiblePathPointI, 24)
GdipIsOutlineVisiblePathPointI(const Path *p, int x, int y, const Pen *pen, void *graphics, int *out) {
    return GdipIsOutlineVisiblePathPoint(p, (float)x, (float)y, pen, graphics, out);
}
