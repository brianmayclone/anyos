// SPDX-License-Identifier: MIT
#include "draw.h"
#include "surface.h"
#include "../d3d11/swapchain.h"

static int floor_of(float v) {
    if (!(v > -1e9f)) return -1000000000;
    if (v > 1e9f) return 1000000000;
    int n = (int)v;
    return n > v ? n - 1 : n;
}
typedef struct { int l, t, r, b; } Box;
static void intersect(Box *a, float l, float t, float r, float b) {
    // Pixel centers decide, as for every aliased Direct3D rectangle.
    int v[4] = {floor_of(l + .5f), floor_of(t + .5f), floor_of(r + .5f), floor_of(b + .5f)};
    if (v[0] > a->l) a->l = v[0];
    if (v[1] > a->t) a->t = v[1];
    if (v[2] < a->r) a->r = v[2];
    if (v[3] < a->b) a->b = v[3];
}
// The axis-aligned bounds of a transformed rectangle.
static void bound(Box *box, const Matrix32 *m, float l, float t, float r, float b) {
    float x[4] = {l, r, l, r}, y[4] = {t, t, b, b}, lo[2] = {0, 0}, hi[2] = {0, 0};
    for (int i = 0; i < 4; ++i) {
        float p[2] = {x[i] * m->m[0] + y[i] * m->m[2] + m->m[4],
                      x[i] * m->m[1] + y[i] * m->m[3] + m->m[5]};
        for (int k = 0; k < 2; ++k) {
            if (!i || p[k] < lo[k]) lo[k] = p[k];
            if (!i || p[k] > hi[k]) hi[k] = p[k];
        }
    }
    intersect(box, lo[0], lo[1], hi[0], hi[1]);
}
static uint32_t blend_over(uint32_t s, uint32_t d) {
    unsigned a = 255 - (s >> 24);
    if (!a) return s;
    if (a == 255 && !s) return d;
    uint32_t rb = (d & 0xff00ff) * a + 0x800080, ag = ((d >> 8) & 0xff00ff) * a + 0x800080;
    rb = ((rb + ((rb >> 8) & 0xff00ff)) >> 8) & 0xff00ff;
    ag = (ag + ((ag >> 8) & 0xff00ff)) & 0xff00ff00;
    // Premultiplied sources stay in range. Clamp the ones that do not.
    uint32_t x = (s & 0xff00ff) + rb, y = ((s >> 8) & 0xff00ff) + (ag >> 8);
    x |= 0x1000100 - ((x >> 8) & 0xff00ff);
    y |= 0x1000100 - ((y >> 8) & 0xff00ff);
    return (x & 0xff00ff) | ((y & 0xff00ff) << 8);
}
// Rounded clips on the way from the root to a visual.
typedef struct Round {
    const struct Round *up;
    Matrix32 back; // window to the space of the clip
    const float *clip;
    float scale;
} Round;
static int inverse(const Matrix32 *a, Matrix32 *out) {
    const float *m = a->m;
    float det = m[0] * m[3] - m[1] * m[2];
    if (!det) return 0;
    *out = (Matrix32){{m[3] / det, -m[1] / det, -m[2] / det, m[0] / det,
                       (m[5] * m[2] - m[4] * m[3]) / det, (m[4] * m[1] - m[5] * m[0]) / det}};
    return 1;
}
static float square_root(float v) {
    __asm__("sqrtss %0,%0" : "+x"(v));
    return v;
}
// How much of the pixel around a point lies inside all of them, 0 to 255.
static unsigned round_cover(const Round *r, float wx, float wy) {
    float cover = 1;
    for (; r; r = r->up) {
        const float *b = r->back.m, *c = r->clip;
        float x = wx * b[0] + wy * b[2] + b[4], y = wx * b[1] + wy * b[3] + b[5];
        for (int i = 0; i < 4; ++i) { // top left, top right, bottom left, bottom right
            float rx = c[4 + i * 2], ry = c[5 + i * 2];
            if (!(rx > 0) || !(ry > 0)) continue;
            float dx = (i & 1 ? x - (c[2] - rx) : c[0] + rx - x) / rx;
            float dy = (i & 2 ? y - (c[3] - ry) : c[1] + ry - y) / ry;
            if (dx <= 0 || dy <= 0) continue;
            float in = .5f - (square_root(dx * dx + dy * dy) - 1) * (rx < ry ? rx : ry) * r->scale;
            if (in <= 0) return 0;
            if (in < 1) cover *= in;
        }
    }
    return (unsigned)(cover * 255 + .5f);
}
static uint32_t faded(uint32_t p, unsigned by) {
    if (by == 255) return p;
    uint32_t rb = (p & 0xff00ff) * by + 0x800080, ag = ((p >> 8) & 0xff00ff) * by + 0x800080;
    rb = ((rb + ((rb >> 8) & 0xff00ff)) >> 8) & 0xff00ff;
    return rb | ((ag + ((ag >> 8) & 0xff00ff)) & 0xff00ff00);
}
static const CpuSurface *content_pixels(const Object *content, unsigned *opaque) {
    const CpuSurface *src;
    unsigned alpha;
    if (content->methods == pane_methods) {
        src = ((const CompSurface *)content)->pixels.front;
        alpha = ((const CompSurface *)content)->alpha;
    } else {
        src = ((const Swap *)content)->front;
        alpha = ((const Swap *)content)->alpha;
    }
    *opaque = src && alpha == ALPHA_PREMULTIPLIED && dx_linear_format(src->desc.format) != DX_BGRX8 ? 0 : 0xff000000u;
    return src;
}
static void draw_content(const Object *content, const Matrix32 *m, Box at, const Round *round, unsigned fade,
                         uint32_t *out, int w) {
    unsigned opaque;
    const CpuSurface *src = content_pixels(content, &opaque);
    Matrix32 back;
    if (!src || !inverse(m, &back)) return;
    bound(&at, m, 0, 0, src->desc.width, src->desc.height);
    int rgba = cpu_surface_rgba(src);
    int left = floor_of(m->m[4]), top = floor_of(m->m[5]);
    if (m->m[0] == 1 && !m->m[1] && !m->m[2] && m->m[3] == 1 && left == m->m[4] && top == m->m[5] && !round) {
        for (int y = at.t; y < at.b; ++y) {
            const uint32_t *line = (const uint32_t *)(src->pixels + (size_t)(y - top) * src->pitch) - left;
            uint32_t *row = out + (size_t)y * w;
            if (opaque && fade == 255) for (int x = at.l; x < at.r; ++x) row[x] = BGRA_PIXEL(rgba, line[x]) | opaque;
            else for (int x = at.l; x < at.r; ++x)
                row[x] = blend_over(faded(BGRA_PIXEL(rgba, line[x]) | opaque, fade), row[x]);
        }
        return;
    }
    for (int y = at.t; y < at.b; ++y) {
        uint32_t *row = out + (size_t)y * w;
        for (int x = at.l; x < at.r; ++x) {
            float px = x + .5f, py = y + .5f;
            int sx = floor_of(px * back.m[0] + py * back.m[2] + back.m[4]);
            int sy = floor_of(px * back.m[1] + py * back.m[3] + back.m[5]);
            if (sx < 0 || sy < 0 || (unsigned)sx >= src->desc.width || (unsigned)sy >= src->desc.height) continue;
            unsigned cover = round ? round_cover(round, px, py) : 255;
            const uint32_t *line = (const uint32_t *)(src->pixels + (size_t)sy * src->pitch);
            uint32_t p = faded(BGRA_PIXEL(rgba, line[sx]) | opaque, fade);
            row[x] = blend_over(faded(p, cover), row[x]);
        }
    }
}
static void draw_visual(const Visual *v, const Matrix32 *above, Box box, const Round *round, uint32_t *out,
                        int w, int h) {
    const VisualState *s = &v->live;
    if (s->hidden || !(s->opacity > 0)) return;
    // Offsets apply after the visual's own transform.
    Matrix32 move = matrix_identity, m;
    move.m[4] = s->x;
    move.m[5] = s->y;
    m = matrix_multiply(&s->matrix, &move);
    m = matrix_multiply(&m, above);
    Round own;
    if (s->clipped) {
        bound(&box, &m, s->clip[0], s->clip[1], s->clip[2], s->clip[3]);
        int curved = 0;
        for (int i = 4; i < 12; ++i) curved |= s->clip[i] > 0;
        if (curved && inverse(&m, &own.back)) {
            own.up = round;
            own.clip = s->clip;
            own.scale = square_root(m.m[0] * m.m[0] + m.m[1] * m.m[1]);
            round = &own;
        }
    }
    if (box.l < 0) box.l = 0;
    if (box.t < 0) box.t = 0;
    if (box.l >= box.r || box.t >= box.b) return;
    unsigned fade = s->opacity < 1 ? (unsigned)(s->opacity * 255 + .5f) : 255;
    // Children that overlap fade together, so they need a layer of their own.
    uint32_t *layer = fade < 255 && s->count ? HeapAlloc(GetProcessHeap(), 8, (size_t)w * h * 4) : NULL;
    uint32_t *to = layer ? layer : out;
    if (s->content) draw_content(s->content, &m, box, round, layer ? 255 : fade, to, w);
    for (unsigned i = 0; i < s->count; ++i) draw_visual(s->children[i], &m, box, round, to, w, h);
    if (!layer) return;
    for (int y = box.t; y < box.b; ++y)
        for (int x = box.l; x < box.r; ++x) {
            size_t at = (size_t)y * w + x;
            out[at] = blend_over(faded(layer[at], fade), out[at]);
        }
    HeapFree(GetProcessHeap(), 0, layer);
}
void draw_tree(const Visual *root, uint32_t *out, int w, int h) {
    draw_visual(root, &matrix_identity, (Box){0, 0, w, h}, NULL, out, w, h);
}
