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

u32 wxe_advance(const void *, u32);
int wxe_outline(const void *, u32, float, float, float, Path *, int (*)(Path *, float, float, u8));
static int emit_point(Path *p, float x, float y, u8 kind) {
    return gp_path_add(p, (PointF){x,y}, kind);
}
static u32 codepoint(const u16 *s, int *i, int n) {
    u32 ch = s[(*i)++];
    if (ch >= 0xd800 && ch <= 0xdbff && *i < n && s[*i] >= 0xdc00 && s[*i] <= 0xdfff)
        ch = 0x10000 + (ch - 0xd800)*1024 + s[(*i)++] - 0xdc00;
    return ch;
}

// Basic unshaped text. The same advance and baseline drive paths and drawing.
int gp_private_text(Path *p, const FontFamily *family, const u16 *s, int n, float em,
                    const RectF *area, const StringFormat *format, RectF *bounds) {
    if (n < 0) for (n = 0; s[n]; ++n) {}
    float scale = em / family->em, width = 0, height = family->spacing*scale;
    for (int i = 0; i < n;) width += scale*wxe_advance(family->face, codepoint(s,&i,n));
    float x = area->x + (format ? format->align*(area->w-width)/2 : 0);
    float y = area->y + (format ? format->line_align*(area->h-height)/2 : 0);
    if (bounds) *bounds = (RectF){x,y,width,n ? height : 0};
    if (!p) return OK;
    int count = p->count;
    for (int i = 0; i < n;) {
        u32 ch = codepoint(s,&i,n);
        int status = wxe_outline(family->face, ch, x, y + family->ascent*scale, scale, p, emit_point);
        if (status) { p->count = count; return status; }
        x += scale*wxe_advance(family->face, ch);
    }
    if (p->count > count) p->fresh = 1;
    return OK;
}

int GdipAddPathString(Path *p, const u16 *s, int n, const FontFamily *family, int style,
                      float em, const RectF *area, const StringFormat *format) {
    if (!p || !s || !family || !area || !(em > 0 && em <= MAX_SIDE) || n < -1 ||
        !(area->w >= 0 && area->w <= MAX_SIDE && area->h >= 0 && area->h <= MAX_SIDE)) return INVALID;
    if (!n || !*s) return OK;
    if (family->face) return gp_private_text(p, family, s, n, em, area, format, NULL);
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
