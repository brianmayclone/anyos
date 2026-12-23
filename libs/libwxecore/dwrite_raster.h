// SPDX-License-Identifier: MIT
// IDWriteGlyphRunAnalysis: coverage of a glyph run for programs that blend
// text on their own. Outlines are flattened once and keep no face alive.
typedef struct { float x0, y0, x1, y1; } DwEdge;
typedef struct {
    Object base;
    unsigned mode, gray, count;
    float left, top, right, bottom;
    DwEdge edges[];
} DwAnalysis;
typedef struct {
    Object base;
    DwEdge *edges;
    unsigned count, room, failed;
    Matrix map;
    Point start, at;
} DwCollector;
enum { DW_ALIASED = 1, DW_TEXTURE_ALIASED = 0, DW_TEXTURE_CLEARTYPE = 1 };

static int dw_floor(float v) { int i = (int)v; return i - (v < (float)i); }
static int dw_ceil(float v) { return -dw_floor(-v); }
static Point dw_mapped(const Matrix *m, Point p) {
    return (Point){p.x*m->a + p.y*m->c + m->x, p.x*m->b + p.y*m->d + m->y};
}
static void dw_edge(DwCollector *c, Point to) {
    if (c->count == c->room && !c->failed) {
        unsigned room = c->room ? 2*c->room : 256;
        DwEdge *more = room > 1u << 22 ? NULL : HeapAlloc(GetProcessHeap(), 0, room * sizeof *more);
        if (more) {
            if (c->count) __builtin_memcpy(more, c->edges, c->count * sizeof *more);
            if (c->edges) HeapFree(GetProcessHeap(), 0, c->edges);
            c->edges = more;
            c->room = room;
        } else c->failed = 1;
    }
    // Horizontal edges do not change the coverage.
    if (!c->failed && c->at.y != to.y) c->edges[c->count++] = (DwEdge){c->at.x, c->at.y, to.x, to.y};
    c->at = to;
}
static void dw_collect_mode(Object *o, unsigned mode) { (void)o; (void)mode; }
static void dw_collect_begin(Object *o, Point p, unsigned kind) {
    DwCollector *c = (DwCollector *)o;
    (void)kind;
    c->start = c->at = dw_mapped(&c->map, p);
}
static void dw_collect_lines(Object *o, const Point *p, unsigned n) {
    DwCollector *c = (DwCollector *)o;
    while (n--) dw_edge(c, dw_mapped(&c->map, *p++));
}
static void dw_collect_curves(Object *o, const Point *p, unsigned n) {
    DwCollector *c = (DwCollector *)o;
    for (; n--; p += 3) {
        Point q[4] = {c->at, dw_mapped(&c->map, p[0]), dw_mapped(&c->map, p[1]), dw_mapped(&c->map, p[2])};
        // The second differences bound the distance from the chord.
        float bend = 0;
        for (unsigned i = 0; i < 2; i++) {
            float dx = q[i].x - 2*q[i+1].x + q[i+2].x, dy = q[i].y - 2*q[i+1].y + q[i+2].y;
            float d = dx*dx + dy*dy;
            if (d > bend) bend = d;
        }
        unsigned steps = 1;
        while (steps < 64 && bend > .02f * (float)(steps*steps) * (float)(steps*steps)) steps++;
        for (unsigned i = 1; i <= steps; i++) {
            float t = (float)i / (float)steps, u = 1 - t;
            float w[4] = {u*u*u, 3*u*u*t, 3*u*t*t, t*t*t};
            Point to = {0, 0};
            for (unsigned k = 0; k < 4; k++) to.x += w[k]*q[k].x, to.y += w[k]*q[k].y;
            dw_edge(c, i == steps ? q[3] : to);
        }
    }
}
static void dw_collect_end(Object *o, unsigned end) {
    DwCollector *c = (DwCollector *)o;
    (void)end;
    dw_edge(c, c->start);
}
static const void *const dw_collector[] = {
    NULL, NULL, NULL, dw_collect_mode, NULL, dw_collect_begin, dw_collect_lines, dw_collect_curves,
    dw_collect_end, NULL
};

static const Guid dw_analysis_id = {0x7d97dbf7,0xe085,0x42d4,{0x81,0xe3,0x6a,0x88,0x3b,0xde,0xd1,0x18}};
static Hr dw_analysis_query(Object *o, const Guid *iid, void **out) {
    if (!out) return POINTER;
    *out = NULL;
    if (!iid) return BAD_ARG;
    return same(iid, &unknown) || same(iid, &dw_analysis_id) ? dw_return_object(o, out) : NO_INTERFACE;
}
// Bi-level and grayscale runs have one byte per pixel, others three.
static int dw_analysis_holds(const DwAnalysis *a, unsigned type) {
    return (type == DW_TEXTURE_ALIASED) == (a->mode == DW_ALIASED || a->gray);
}
static Hr dw_analysis_bounds(DwAnalysis *a, unsigned type, Rect *out) {
    if (!out) return POINTER;
    *out = (Rect){0};
    if (type > 1) return BAD_ARG;
    if (!dw_analysis_holds(a, type) || !a->count) return 0;
    // The filter reaches a third of a pixel to both sides.
    float reach = type == DW_TEXTURE_CLEARTYPE ? 1.f/3 : 0;
    *out = (Rect){dw_floor(a->left - reach), dw_floor(a->top), dw_ceil(a->right + reach), dw_ceil(a->bottom)};
    return 0;
}
// Add the signed area an edge piece within one row covers in every cell and
// to the right of it. Positions are in cells.
static void dw_accumulate(float *row, float x0, float x1, float height) {
    if (x0 > x1) { float t = x0; x0 = x1; x1 = t; }
    int first = (int)x0, last = dw_ceil(x1);
    if (last <= first + 1) {
        float right = (x0 + x1) * .5f - (float)first;
        row[first] += height * (1 - right);
        row[first + 1] += height * right;
        return;
    }
    float slope = height / (x1 - x0), before = 0;
    for (int i = first; i < last; i++) {
        // Height reached at the right border of cell i, and the area left of it.
        float from = i == first ? x0 : (float)i, to = i + 1 == last ? x1 : (float)(i + 1);
        float part = slope * (to - from), right = (from + to) * .5f - (float)i;
        row[i] += part * (1 - right);
        row[i + 1] += part * right;
        before += part;
    }
    row[last] += height - before;
}
static Hr dw_analysis_texture(DwAnalysis *a, unsigned type, const Rect *want, uint8_t *out, unsigned size) {
    if (type > 1 || !want || !out || want->r < want->l || want->b < want->t) return BAD_ARG;
    unsigned bytes = type == DW_TEXTURE_CLEARTYPE ? 3 : 1;
    uint64_t width = (uint64_t)((int64_t)want->r - want->l), rows = (uint64_t)((int64_t)want->b - want->t);
    if (width > size || (rows && width * bytes > size / (unsigned)rows)) return DW_BUFFER;
    __builtin_memset(out, 0, width * rows * bytes);
    if (!dw_analysis_holds(a, type)) return 0x88985009; // DWRITE_E_UNSUPPORTEDOPERATION
    Rect own;
    dw_analysis_bounds(a, type, &own);
    int top = want->t > own.t ? want->t : own.t;
    int bottom = want->b < own.b ? want->b : own.b;
    if (!a->count || top >= bottom) return 0;
    int cells = (own.r - own.l) * (int)bytes;
    float *row = HeapAlloc(GetProcessHeap(), 0, ((size_t)cells + 4) * sizeof *row);
    if (!row) return NO_MEMORY;
    for (int y = top; y < bottom; y++) {
        __builtin_memset(row, 0, ((size_t)cells + 4) * sizeof *row);
        for (unsigned i = 0; i < a->count; i++) {
            DwEdge e = a->edges[i];
            float sign = 1;
            if (e.y0 > e.y1) { e = (DwEdge){e.x1, e.y1, e.x0, e.y0}; sign = -1; }
            float from = e.y0 > (float)y ? e.y0 : (float)y, to = e.y1 < (float)(y + 1) ? e.y1 : (float)(y + 1);
            if (from >= to) continue;
            float slope = (e.x1 - e.x0) / (e.y1 - e.y0), limit = (float)cells;
            float x0 = (e.x0 + slope * (from - e.y0) - (float)own.l) * (float)bytes;
            float x1 = (e.x0 + slope * (to - e.y0) - (float)own.l) * (float)bytes;
            // Only rounding can leave the bounds.
            x0 = x0 < 0 ? 0 : x0 > limit ? limit : x0;
            x1 = x1 < 0 ? 0 : x1 > limit ? limit : x1;
            dw_accumulate(row, x0, x1, sign * (to - from));
        }
        float sum = 0;
        for (int i = 0; i < cells; i++) {
            sum += row[i];
            float cover = sum < 0 ? -sum : sum;
            row[i] = cover > 1 ? 1 : cover;
        }
        uint8_t *line = out + (size_t)(y - want->t) * width * bytes;
        int left = want->l > own.l ? want->l : own.l;
        int right = want->r < own.r ? want->r : own.r;
        for (int x = left; x < right; x++)
            for (int k = 0; k < (int)bytes; k++) {
                int i = (x - own.l) * (int)bytes + k;
                float v = row[i];
                if (bytes == 3) v = (v + (i ? row[i - 1] : 0) + (i + 1 < cells ? row[i + 1] : 0)) / 3;
                else if (a->mode == DW_ALIASED) v = v >= .5f;
                line[(size_t)(x - want->l) * bytes + (size_t)k] = (uint8_t)(v * 255 + .5f);
            }
    }
    HeapFree(GetProcessHeap(), 0, row);
    return 0;
}
static Hr dw_analysis_blend(DwAnalysis *a, Object *params, float *gamma, float *contrast, float *level) {
    (void)a;
    if (!params || !gamma || !contrast || !level) return BAD_ARG;
    typedef float (*Get)(Object *);
    *gamma = ((Get)params->methods[3])(params);
    *contrast = ((Get)params->methods[4])(params);
    *level = ((Get)params->methods[5])(params);
    return 0;
}
static const void *const dw_analysis[] = {
    dw_analysis_query, retain, release, dw_analysis_bounds, dw_analysis_texture, dw_analysis_blend
};
static Hr dw_analyze_run(const DwGlyphRun *run, float scale, const Matrix *world, unsigned mode, unsigned modes,
                         unsigned measuring, unsigned gray, float x, float y, void **out) {
    if (!out) return POINTER;
    *out = NULL;
    // The default mode and the outline mode name no way to rasterise.
    if (!run || !run->face || !(scale > 0) || !__builtin_isfinite(scale) || !__builtin_isfinite(x) ||
        !__builtin_isfinite(y) || !mode || mode == 6 || mode > modes || measuring > 2 || gray > 1) return BAD_ARG;
    DwCollector c = {.base = {dw_collector, 1, NULL}};
    Matrix one = {1, 0, 0, 1, 0, 0};
    if (!world) world = &one;
    Point origin = dw_mapped(world, (Point){x * scale, y * scale});
    c.map = (Matrix){world->a*scale, world->b*scale, world->c*scale, world->d*scale, origin.x, origin.y};
    Hr hr = dw_outline(run->face, run->size, run->ids, run->advances, run->offsets, run->count,
                       run->sideways, run->level & 1, &c.base);
    if (!hr && c.failed) hr = NO_MEMORY;
    DwAnalysis *a = hr ? NULL : create(NULL, dw_analysis, sizeof *a + c.count * sizeof *c.edges);
    if (!hr && !a) hr = NO_MEMORY;
    if (a) {
        a->mode = mode;
        a->gray = gray;
        a->count = c.count;
        for (unsigned i = 0; i < c.count; i++) {
            DwEdge e = a->edges[i] = c.edges[i];
            float l = e.x0 < e.x1 ? e.x0 : e.x1, r = e.x0 < e.x1 ? e.x1 : e.x0;
            float t = e.y0 < e.y1 ? e.y0 : e.y1, b = e.y0 < e.y1 ? e.y1 : e.y0;
            if (!i || l < a->left) a->left = l;
            if (!i || r > a->right) a->right = r;
            if (!i || t < a->top) a->top = t;
            if (!i || b > a->bottom) a->bottom = b;
        }
        const float far = 1 << 24;
        if (a->count && !(a->left > -far && a->right < far && a->top > -far && a->bottom < far)) {
            release(&a->base);
            a = NULL;
            hr = BAD_ARG;
        }
    }
    if (c.edges) HeapFree(GetProcessHeap(), 0, c.edges);
    *out = a;
    return hr;
}
static Hr dw_glyph_analysis(Object *factory, const DwGlyphRun *run, float scale, const Matrix *world,
                            unsigned mode, unsigned measuring, float x, float y, void **out) {
    (void)factory;
    return dw_analyze_run(run, scale, world, mode, 6, measuring, 0, x, y, out);
}
static Hr dw_glyph_analysis2(Object *factory, const DwGlyphRun *run, const Matrix *world, unsigned mode,
                             unsigned measuring, unsigned grid_fit, unsigned gray, float x, float y, void **out) {
    (void)factory;
    if (out) *out = NULL;
    return grid_fit > 2 ? BAD_ARG : dw_analyze_run(run, 1, world, mode, 7, measuring, gray, x, y, out);
}
