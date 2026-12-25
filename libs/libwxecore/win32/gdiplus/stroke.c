// SPDX-License-Identifier: MIT
// The outline of a pen: one box for each segment, and pieces for the joins and
// the ends. All pieces turn the same way, so they merge under FILL_WINDING.
#include "shapes.h"

typedef struct {
    const Stroke *pen;
    Path *out;
    float half;
    int status;
} Pen;

static void piece(Pen *s, const PointF *p, int n) {
    if (s->status) return;
    double area = 0;
    for (int i = 0, j = n - 1; i < n; j = i++) area += (double)p[j].x * p[i].y - (double)p[i].x * p[j].y;
    PointF at[36];
    for (int i = 0; i < n; ++i) at[i] = area < 0 ? p[n - 1 - i] : p[i];
    s->status = gp_path_closed(s->out, at, n, PT_LINE);
}
static void disc(Pen *s, PointF c, float radius) {
    PointF p[32];
    for (int i = 0; i < 32; ++i) {
        double a = i * (3.14159265358979323846 / 16);
        p[i] = (PointF){c.x + (float)(radius * cos(a)), c.y + (float)(radius * sin(a))};
    }
    piece(s, p, 32);
}
static PointF direction(PointF a, PointF b) {
    double x = (double)b.x - a.x, y = (double)b.y - a.y, length = sqrt(x * x + y * y);
    return length > 0 ? (PointF){(float)(x / length), (float)(y / length)} : (PointF){0, 0};
}
static PointF along(PointF p, PointF d, float ahead, float aside) {
    return (PointF){p.x + d.x * ahead - d.y * aside, p.y + d.y * ahead + d.x * aside};
}
static void box(Pen *s, PointF a, PointF b, PointF d, float half) {
    PointF p[4] = {along(a, d, 0, half), along(b, d, 0, half), along(b, d, 0, -half), along(a, d, 0, -half)};
    piece(s, p, 4);
}
static void join(Pen *s, PointF at, PointF d, PointF e) {
    double cross = (double)d.x * e.y - (double)d.y * e.x, dot = (double)d.x * e.x + (double)d.y * e.y;
    if (cross > -1e-6 && cross < 1e-6 && dot > 0) return;
    if (s->pen->join == JOIN_ROUND) {
        disc(s, at, s->half);
        return;
    }
    float side = cross > 0 ? -s->half : s->half; // the outer side of the turn
    PointF p[4] = {at, along(at, d, 0, side), along(at, e, 0, side)};
    double limit = s->pen->miter > 1 ? s->pen->miter : 1;
    if (s->pen->join != JOIN_BEVEL && 1 + dot > 2 / (limit * limit)) {
        double k = 1 / (1 + dot);
        p[3] = p[2];
        p[2] = (PointF){(float)(at.x + (p[1].x - at.x + p[3].x - at.x) * k), (float)(at.y + (p[1].y - at.y + p[3].y - at.y) * k)};
        piece(s, p, 4);
    } else piece(s, p, 3);
}
// `d` leads away from the line.
static void cap(Pen *s, PointF at, PointF d, int kind) {
    float h = s->half, w = 2 * h;
    if (kind == CAP_ROUND) disc(s, at, h);
    else if (kind == CAP_SQUARE) box(s, at, along(at, d, h, 0), d, h);
    else if (kind == CAP_TRIANGLE) piece(s, (PointF[]){along(at, d, 0, h), along(at, d, h, 0), along(at, d, 0, -h)}, 3);
    else if (kind == CAP_ROUND_ANCHOR) disc(s, at, w);
    else if (kind == CAP_SQUARE_ANCHOR) box(s, along(at, d, -w * .7071f, 0), along(at, d, w * .7071f, 0), d, w * .7071f);
    else if (kind == CAP_DIAMOND_ANCHOR)
        piece(s, (PointF[]){along(at, d, w, 0), along(at, d, 0, w), along(at, d, -w, 0), along(at, d, 0, -w)}, 4);
    else if (kind == CAP_ARROW_ANCHOR) piece(s, (PointF[]){at, along(at, d, -1.7321f * w, w), along(at, d, -1.7321f * w, -w)}, 3);
}
static void line(Pen *s, const PointF *p, int n, int closed, int start, int end) {
    if (n < 2) return;
    PointF first = direction(p[0], p[1]), before = first;
    for (int i = 0; i < n - 1 + closed; ++i) {
        PointF a = p[i], b = p[(i + 1) % n], d = direction(a, b);
        box(s, a, b, d, s->half);
        if (i) join(s, a, before, d);
        before = d;
    }
    if (closed) join(s, p[0], before, first);
    else {
        cap(s, p[0], (PointF){-first.x, -first.y}, start);
        cap(s, p[n - 1], before, end);
    }
}
static void dashed(Pen *s, const PointF *p, int n, int closed, PointF *part) {
    const Stroke *pen = s->pen;
    double unit = pen->width, total = 0;
    for (int i = 0; i < pen->dash_count; ++i) total += pen->dashes[i];
    if (!(total > 0) || !(unit > 0)) {
        line(s, p, n, closed, pen->start, pen->end);
        return;
    }
    int k = 0, on = 1, used = 0, begun = 1;
    double skip = pen->dash_offset;
    while (skip < 0) skip += 2 * total;
    if (skip > 2e6 * total) skip = 0;
    while (skip >= pen->dashes[k]) {
        skip -= pen->dashes[k];
        k = (k + 1) % pen->dash_count;
        on = !on;
    }
    double left = (pen->dashes[k] - skip) * unit;
    if (on) part[used++] = p[0];
    for (int i = 0; i < n - 1 + closed && !s->status; ++i) {
        PointF a = p[i], b = p[(i + 1) % n], d = direction(a, b);
        double x = (double)b.x - a.x, y = (double)b.y - a.y, length = sqrt(x * x + y * y), at = 0;
        if (length / (total * unit) > 100000) return;
        while (length - at > left) {
            at += left;
            PointF here = {(float)(a.x + d.x * at), (float)(a.y + d.y * at)};
            if (on) {
                part[used++] = here;
                line(s, part, used, 0, begun ? pen->start : pen->dash_cap, pen->dash_cap);
            }
            used = begun = 0;
            on = !on;
            if (on) part[used++] = here;
            k = (k + 1) % pen->dash_count;
            left = pen->dashes[k] * unit;
            if (!(left > 0)) left = 1e-3 * unit;
        }
        left -= length - at;
        if (on) part[used++] = b;
    }
    if (on) line(s, part, used, 0, begun ? pen->start : pen->dash_cap, pen->end);
}
int gp_stroke(const Path *flat, const Stroke *pen, Path *out) {
    gp_path_init(out, FILL_WINDING);
    if (!(pen->width > 0) || !flat->count) return GP_OK;
    PointF *work = malloc(2 * ((size_t)flat->count + 3) * sizeof *work);
    if (!work) return GP_NO_MEMORY;
    Pen s = {pen, out, pen->width / 2, GP_OK};
    for (int i = 0; i < flat->count && !s.status;) {
        int n = 0, closed = 0;
        do {
            PointF at = flat->points[i];
            closed = !!(flat->types[i++] & PT_CLOSE);
            if (!n || at.x != work[n - 1].x || at.y != work[n - 1].y) work[n++] = at;
        } while (i < flat->count && (flat->types[i] & PT_KIND) != PT_START);
        if (closed && n > 1 && work[0].x == work[n - 1].x && work[0].y == work[n - 1].y) --n;
        closed = closed && n > 1;
        if (pen->dash_count) dashed(&s, work, n, closed, work + flat->count + 1);
        else line(&s, work, n, closed, pen->start, pen->end);
    }
    free(work);
    if (s.status) gp_path_free(out);
    return s.status;
}
