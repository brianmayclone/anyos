// SPDX-License-Identifier: MIT
// Paths as GDI+ keeps them: points with a type each, curves as cubic splines.
#include "shapes.h"

enum { MOST_POINTS = 1 << 22 };

void gp_path_init(Path *p, int fill) { *p = (Path){NULL, NULL, 0, 0, fill, 1}; }
void gp_path_free(Path *p) {
    if (p->points) free(p->points);
    if (p->types) free(p->types);
    gp_path_init(p, p->fill);
}
static int reserve(Path *p, int more) {
    if (more <= p->room - p->count) return GP_OK;
    if (more > MOST_POINTS - p->count) return GP_NO_MEMORY;
    int room = p->room ? p->room * 2 : 16;
    while (room < p->count + more) room *= 2;
    PointF *points = malloc((size_t)room * sizeof *points);
    u8 *types = malloc((size_t)room);
    if (!points || !types) {
        if (points) free(points);
        if (types) free(types);
        return GP_NO_MEMORY;
    }
    for (int i = 0; i < p->count; ++i) {
        points[i] = p->points[i];
        types[i] = p->types[i];
    }
    if (p->points) free(p->points);
    if (p->types) free(p->types);
    p->points = points;
    p->types = types;
    p->room = room;
    return GP_OK;
}
int gp_path_add(Path *p, PointF at, u8 type) {
    int status = reserve(p, 1);
    if (status) return status;
    p->points[p->count] = at;
    p->types[p->count++] = type;
    return GP_OK;
}
int gp_path_copy(const Path *from, Path *to) {
    gp_path_init(to, from->fill);
    int status = from->count ? reserve(to, from->count) : GP_OK;
    if (status) return status;
    for (int i = 0; i < from->count; ++i) {
        to->points[i] = from->points[i];
        to->types[i] = from->types[i];
    }
    to->count = from->count;
    to->fresh = from->fresh;
    return GP_OK;
}
static int is_open(const Path *p) { return p->count && !p->fresh && !(p->types[p->count - 1] & PT_CLOSE); }
// The first point joins an open figure with a line, unless it is its end.
int gp_path_segment(Path *p, const PointF *points, int count, u8 kind) {
    int status = reserve(p, count);
    if (status) return status;
    PointF last = p->count ? p->points[p->count - 1] : points[0];
    if (!is_open(p)) gp_path_add(p, points[0], PT_START);
    else if (last.x != points[0].x || last.y != points[0].y) gp_path_add(p, points[0], PT_LINE);
    for (int i = 1; i < count; ++i) gp_path_add(p, points[i], kind);
    p->fresh = 0;
    return GP_OK;
}
int gp_path_closed(Path *p, const PointF *points, int count, u8 kind) {
    int status = reserve(p, count);
    if (status) return status;
    p->fresh = 1;
    status = gp_path_segment(p, points, count, kind);
    if (!status) p->types[p->count - 1] |= PT_CLOSE;
    p->fresh = 1;
    return status;
}
int gp_path_rect(Path *p, RectF r) {
    PointF at[4] = {{r.x, r.y}, {r.x + r.w, r.y}, {r.x + r.w, r.y + r.h}, {r.x, r.y + r.h}};
    return gp_path_closed(p, at, 4, PT_LINE);
}
// Angles belong to points on the outline. Seen from the unit circle that the
// ellipse was made of, they are different ones.
static double circle_angle(double degrees, double rx, double ry) {
    const double pi = 3.14159265358979323846;
    double turns = 0;
    while (degrees >= 180) degrees -= 360, turns += 2 * pi;
    while (degrees < -180) degrees += 360, turns -= 2 * pi;
    double a = degrees * pi / 180;
    if (degrees == -180) return turns - pi;
    return turns + atan2(sin(a) * rx, cos(a) * ry);
}
int gp_path_arc(Path *p, RectF r, float start, float sweep, int closed) {
    double rx = r.w / 2, ry = r.h / 2, cx = r.x + rx, cy = r.y + ry;
    if (sweep > 360) sweep = 360;
    if (sweep < -360) sweep = -360;
    if (!(start > -1e6f && start < 1e6f) || !(rx > 0) || !(ry > 0)) return GP_INVALID;
    int full = sweep == 360 || sweep == -360;
    double from = circle_angle(start, rx, ry);
    double to = full ? from + sweep * (3.14159265358979323846 / 180) : circle_angle((double)start + sweep, rx, ry);
    int parts = 1;
    while (parts < 4 && ((to - from) / parts > 1.571 || (to - from) / parts < -1.571)) ++parts;
    double step = (to - from) / parts, k = step ? 4. / 3 * (1 - cos(step / 2)) / sin(step / 2) : 0;
    PointF at[13];
    for (int i = 0; i <= parts; ++i) {
        double a = from + i * step, c = cos(a), s = sin(a);
        at[3 * i] = (PointF){(float)(cx + rx * c), (float)(cy + ry * s)};
        if (i < parts) at[3 * i + 1] = (PointF){(float)(cx + rx * (c - k * s)), (float)(cy + ry * (s + k * c))};
        if (i) at[3 * i - 1] = (PointF){(float)(cx + rx * (c + k * s)), (float)(cy + ry * (s - k * c))};
    }
    if (full) at[12] = at[0];
    return closed ? gp_path_closed(p, at, 3 * parts + 1, PT_BEZIER) : gp_path_segment(p, at, 3 * parts + 1, PT_BEZIER);
}
void gp_path_transform(Path *p, const Matrix *m) {
    for (int i = 0; i < p->count; ++i) p->points[i] = gp_apply(m, p->points[i]);
}
RectF gp_path_bounds(const Path *p, const Matrix *m) {
    RectF r = {0, 0, 0, 0};
    for (int i = 0; i < p->count; ++i) {
        PointF q = m ? gp_apply(m, p->points[i]) : p->points[i];
        if (!i) r = (RectF){q.x, q.y, q.x, q.y};
        if (q.x < r.x) r.x = q.x;
        if (q.y < r.y) r.y = q.y;
        if (q.x > r.w) r.w = q.x;
        if (q.y > r.h) r.h = q.y;
    }
    r.w -= r.x;
    r.h -= r.y;
    return r;
}
static float size_of(float v) { return v < 0 ? -v : v; }
static PointF middle(PointF a, PointF b) { return (PointF){(a.x + b.x) / 2, (a.y + b.y) / 2}; }
static int curve(Path *out, const PointF *c, float tolerance, int depth) {
    float x = size_of(c[0].x - 2 * c[1].x + c[2].x) + size_of(c[1].x - 2 * c[2].x + c[3].x);
    float y = size_of(c[0].y - 2 * c[1].y + c[2].y) + size_of(c[1].y - 2 * c[2].y + c[3].y);
    if (depth == 10 || !(x + y > tolerance)) return gp_path_add(out, c[3], PT_LINE);
    PointF ab = middle(c[0], c[1]), bc = middle(c[1], c[2]), cd = middle(c[2], c[3]);
    PointF l = middle(ab, bc), r = middle(bc, cd), mid = middle(l, r);
    PointF left[4] = {c[0], ab, l, mid}, right[4] = {mid, r, cd, c[3]};
    int status = curve(out, left, tolerance, depth + 1);
    return status ? status : curve(out, right, tolerance, depth + 1);
}
int gp_path_flatten(const Path *p, const Matrix *m, float tolerance, Path *out) {
    gp_path_init(out, p->fill);
    int status = p->count ? reserve(out, p->count) : GP_OK;
    if (!(tolerance > 0.01f)) tolerance = 0.01f;
    for (int i = 0; i < p->count && !status; ++i) {
        PointF at = m ? gp_apply(m, p->points[i]) : p->points[i];
        if ((p->types[i] & PT_KIND) != PT_BEZIER || !i || i + 2 >= p->count) {
            status = gp_path_add(out, at, p->types[i]);
            continue;
        }
        PointF c[4] = {out->points[out->count - 1], at};
        for (int k = 1; k < 3; ++k) c[k + 1] = m ? gp_apply(m, p->points[i + k]) : p->points[i + k];
        i += 2;
        status = curve(out, c, tolerance, 0);
        if (!status) out->types[out->count - 1] |= p->types[i] & ~PT_KIND;
    }
    out->fresh = p->fresh;
    if (status) gp_path_free(out);
    return status;
}
