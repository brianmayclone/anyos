// SPDX-License-Identifier: MIT
// msimg32.dll on PE32+: colour gradients and copies that leave out a colour.
// Both work on a sheet in memory that BitBlt puts on the device, so that
// clipping and the kind of the device need no attention here.
#include "calls64.h"

typedef struct { int x, y; u16 red, green, blue, alpha; } Vertex;
typedef struct { u32 size; int width, height; u16 planes, bits; u32 compression, bytes; int unused[4]; } BitmapHeader;
typedef struct { Handle dc, bitmap, before; u32 *pixels; int width, height; } Sheet;
enum { HORIZONTAL, VERTICAL, TRIANGLE, COPY = 0x00cc0020, KEEP_PIXELS = 3, LARGEST = 16384 };
Handle CreateCompatibleDC(Handle);
Handle CreateDIBSection(Handle, const void *, u32, void **, Handle, u32);
Handle SelectObject(Handle, Handle);
int DeleteObject(Handle);
int DeleteDC(Handle);
int BitBlt(Handle, int, int, int, int, Handle, int, int, u32);
int StretchBlt(Handle, int, int, int, int, Handle, int, int, int, int, u32);
int SetStretchBltMode(Handle, int);

static void sheet_close(Sheet *s) {
    if (s->before) SelectObject(s->dc, s->before);
    if (s->dc) DeleteDC(s->dc);
    if (s->bitmap) DeleteObject(s->bitmap);
}
static int sheet_open(Sheet *s, Handle like, int w, int h) {
    const BitmapHeader header = {sizeof header, w, -h, 1, 32, 0, 0, {0}};
    *s = (Sheet){.width = w, .height = h, .dc = CreateCompatibleDC(like)};
    s->bitmap = CreateDIBSection(like, &header, 0, (void **)&s->pixels, 0, 0);
    if (s->dc && s->bitmap && s->pixels && (s->before = SelectObject(s->dc, s->bitmap))) return 1;
    sheet_close(s);
    return fail_with(8);
}

static u32 pixel(const int64_t value[4], int64_t whole) {
    u32 out = 0;
    for (int i = 0; i < 4; ++i) out = out << 8 | (u32)(value[i] / whole >> 8 & 0xff);
    return out;
}
static void channels(const Vertex *v, int64_t out[4]) {
    out[0] = v->alpha, out[1] = v->red, out[2] = v->green, out[3] = v->blue;
}
static void rectangle(const Sheet *s, int left, int top, const Vertex *a, const Vertex *b, int vertical) {
    int64_t from[4], to[4], mixed[4];
    if (vertical ? a->y > b->y : a->x > b->x) { const Vertex *t = a; a = b, b = t; }
    channels(a, from), channels(b, to);
    const int x0 = (a->x < b->x ? a->x : b->x) - left, x1 = (a->x < b->x ? b->x : a->x) - left;
    const int y0 = (a->y < b->y ? a->y : b->y) - top, y1 = (a->y < b->y ? b->y : a->y) - top;
    const int steps = vertical ? y1 - y0 : x1 - x0;
    for (int i = 0; i < steps; ++i) {
        for (int k = 0; k < 4; ++k) mixed[k] = from[k] * (steps - i) + to[k] * i;
        const u32 color = pixel(mixed, steps);
        if (vertical) for (int x = x0; x < x1; ++x) s->pixels[(size_t)(y0 + i) * (size_t)s->width + (size_t)x] = color;
        else for (int y = y0; y < y1; ++y) s->pixels[(size_t)y * (size_t)s->width + (size_t)(x0 + i)] = color;
    }
}
static int64_t side(const Vertex *a, const Vertex *b, int x, int y) {
    return (int64_t)(b->x - a->x) * (y - a->y) - (int64_t)(b->y - a->y) * (x - a->x);
}
// Right and bottom edges belong to the neighbour, so that no pixel of two
// adjoining triangles is drawn twice or left out.
static int covers(int64_t distance, const Vertex *a, const Vertex *b) {
    return distance > 0 || (!distance && (b->y < a->y || (b->y == a->y && b->x > a->x)));
}
static void triangle(const Sheet *s, int left, int top, const Vertex *a, const Vertex *b, const Vertex *c) {
    int64_t whole = side(a, b, c->x, c->y), ca[4], cb[4], cc[4], mixed[4];
    if (!whole) return;
    if (whole < 0) { const Vertex *t = b; b = c, c = t; whole = -whole; }
    channels(a, ca), channels(b, cb), channels(c, cc);
    for (int y = 0; y < s->height; ++y)
        for (int x = 0; x < s->width; ++x) {
            const int64_t wa = side(b, c, x + left, y + top), wb = side(c, a, x + left, y + top), wc = side(a, b, x + left, y + top);
            if (!covers(wa, b, c) || !covers(wb, c, a) || !covers(wc, a, b)) continue;
            for (int k = 0; k < 4; ++k) mixed[k] = ca[k] * wa + cb[k] * wb + cc[k] * wc;
            s->pixels[(size_t)y * (size_t)s->width + (size_t)x] = pixel(mixed, whole);
        }
}
// The device is touched one mesh element at a time: later ones lie on top.
EXPORT int GradientFill(Handle dc, const Vertex *vertices, u32 count, const u32 *mesh, u32 meshes, u32 mode) {
    const u32 corners = mode == TRIANGLE ? 3 : 2;
    if (!vertices || !count || !mesh || !meshes || mode > TRIANGLE) return fail_with(87);
    for (u32 i = 0; i < meshes * corners; ++i) if (mesh[i] >= count) return fail_with(87);
    for (u32 i = 0; i < meshes; ++i, mesh += corners) {
        const Vertex *v[3] = {&vertices[mesh[0]], &vertices[mesh[1]], &vertices[mesh[corners - 1]]};
        int64_t left = v[0]->x, top = v[0]->y, right = left, bottom = top;
        for (u32 k = 1; k < corners; ++k) {
            if (v[k]->x < left) left = v[k]->x;
            if (v[k]->x > right) right = v[k]->x;
            if (v[k]->y < top) top = v[k]->y;
            if (v[k]->y > bottom) bottom = v[k]->y;
        }
        const int64_t w = right - left, h = bottom - top;
        if (!w || !h) continue;
        if (w > LARGEST || h > LARGEST) return fail_with(87);
        Sheet s;
        if (!sheet_open(&s, dc, (int)w, (int)h)) return 0;
        int ok = 1;
        if (mode == TRIANGLE) {
            ok = BitBlt(s.dc, 0, 0, s.width, s.height, dc, (int)left, (int)top, COPY);
            triangle(&s, (int)left, (int)top, v[0], v[1], v[2]);
        } else rectangle(&s, (int)left, (int)top, v[0], v[1], mode == VERTICAL);
        ok = ok && BitBlt(dc, (int)left, (int)top, s.width, s.height, s.dc, 0, 0, COPY);
        sheet_close(&s);
        if (!ok) return 0;
    }
    return 1;
}

EXPORT int TransparentBlt(Handle to, int x, int y, int w, int h, Handle from, int sx, int sy, int sw, int sh, u32 clear) {
    if (w <= 0 || h <= 0 || sw <= 0 || sh <= 0 || w > LARGEST || h > LARGEST) return fail_with(87);
    const u32 left_out = (clear & 0xff) << 16 | (clear & 0xff00) | (clear >> 16 & 0xff); // COLORREF to BGRX
    Sheet source, result;
    if (!sheet_open(&source, to, w, h)) return 0;
    int ok = sheet_open(&result, to, w, h);
    if (ok) {
        SetStretchBltMode(source.dc, KEEP_PIXELS); // mixed pixels would no longer match the colour
        ok = StretchBlt(source.dc, 0, 0, w, h, from, sx, sy, sw, sh, COPY) && BitBlt(result.dc, 0, 0, w, h, to, x, y, COPY);
        if (ok) {
            for (size_t i = 0; i < (size_t)w * (size_t)h; ++i)
                if ((source.pixels[i] & 0xffffff) != left_out) result.pixels[i] = source.pixels[i];
            ok = BitBlt(to, x, y, w, h, result.dc, 0, 0, COPY);
        }
        sheet_close(&result);
    }
    sheet_close(&source);
    return ok;
}
