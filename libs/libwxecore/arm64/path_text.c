// SPDX-License-Identifier: MIT
// The ARM64 GDI renderer supplies bitmap glyphs. Trace their exposed edges
// so path transforms and strokes operate on closed contours, including holes.
#include "gdiplus_font.h"
#include "gdiplus_text.h"

int GdipCreateBitmapFromScan0(int, int, int, int, u32 *, Bitmap **);
int GdipGetImageGraphicsContext(Bitmap *, Graphics **);
int GdipDisposeImage(Bitmap *);
int GdipDeleteGraphics(Graphics *);
int GdipMeasureString(Graphics *, const u16 *, int, const Font *, const RectF *, const StringFormat *, RectF *, int *, int *);
int GdipDrawString(Graphics *, const u16 *, int, const Font *, const RectF *, const StringFormat *, const Brush *);

static int ink(u32 p) { return (p & 128) != 0; }

static int trace(Path *p, const Bitmap *b, float left, float top) {
    int w = b->width, h = b->height, stride = w + 1;
    u8 *edges = malloc(stride * (h + 1));
    if (!edges) return NO_MEMORY;
    __builtin_memset(edges, 0, stride * (h + 1));
    // Clockwise around foreground pixels. Shared edges disappear.
    for (int y = 0; y < h; ++y)
        for (int x = 0; x < w; ++x) {
            const u32 *pixel = b->pixels + y*w + x;
            if (!ink(*pixel)) continue;
            u8 *v = edges + y*stride + x;
            if (!y || !ink(pixel[-w])) v[0] |= 1;
            if (x+1 == w || !ink(pixel[1])) v[1] |= 2;
            if (y+1 == h || !ink(pixel[w])) v[stride+1] |= 4;
            if (!x || !ink(pixel[-1])) v[stride] |= 8;
        }
    const int step[] = {1, stride, -1, -stride};
    int status = OK;
    for (int start = 0; start < stride*(h+1) && !status; ++start) {
        while (edges[start] && !status) {
            int v = start, d = 0;
            while (!(edges[v] & (1 << d))) ++d;
            status = gp_path_add(p, (PointF){left + v%stride, top + v/stride}, PT_START);
            while (!status) {
                edges[v] &= ~(1 << d);
                v += step[d];
                if (v == start) break;
                // At a diagonal contact turn right, keeping the same pixel inside.
                int next = (d + 1) & 3;
                if (!(edges[v] & (1 << next))) next = d;
                if (!(edges[v] & (1 << next))) next = (d + 3) & 3;
                if (!(edges[v] & (1 << next))) { status = FAILURE; break; }
                if (next != d) status = gp_path_add(p, (PointF){left + v%stride, top + v/stride}, PT_LINE);
                d = next;
            }
            if (!status) p->types[p->count-1] |= PT_CLOSE, p->fresh = 1;
        }
    }
    free(edges);
    return status;
}

int GdipAddPathString(Path *p, const u16 *s, int n, const FontFamily *family, int style,
                      float em, const RectF *area, const StringFormat *format) {
    if (!p || !s || !family || !area || !(em > 0 && em <= MAX_SIDE) || n < -1 ||
        !(area->w >= 0 && area->w <= MAX_SIDE && area->h >= 0 && area->h <= MAX_SIDE)) return INVALID;
    if (!n || !*s) return OK;
    Font font = {*family, em, style, PIXEL, 1};
    RectF local = {0, 0, area->w, area->h}, bounds;
    Bitmap metrics = {.dpi_x = 96, .dpi_y = 96};
    Graphics screen = {.target = &metrics};
    int status = GdipMeasureString(&screen, s, n, &font, &local, format, &bounds, NULL, NULL);
    if (status || !bounds.w || !bounds.h) return status;
    if (!local.w) local.w = bounds.w;
    if (!local.h) local.h = bounds.h;
    Bitmap *b = NULL;
    Graphics *g = NULL;
    status = GdipCreateBitmapFromScan0(gdip_round(local.w), gdip_round(local.h), 0, ARGB32, NULL, &b);
    if (status) return status;
    status = GdipGetImageGraphicsContext(b, &g);
    if (!status) {
        Brush white = {.kind = BRUSH_SOLID, .argb = 0xffffffff};
        status = GdipDrawString(g, s, n, &font, &local, format, &white);
        GdipDeleteGraphics(g);
    }
    if (!status) {
        int count = p->count, fresh = p->fresh;
        status = trace(p, b, area->x + (area->w ? 0 : bounds.x), area->y + (area->h ? 0 : bounds.y));
        if (status) p->count = count, p->fresh = fresh;
    }
    GdipDisposeImage(b);
    return status;
}

int GdipAddPathStringI(Path *p, const u16 *s, int n, const FontFamily *family, int style,
                       float em, const int *area, const StringFormat *format) {
    if (!area) return INVALID;
    RectF box = {area[0], area[1], area[2], area[3]};
    return GdipAddPathString(p, s, n, family, style, em, &box, format);
}
