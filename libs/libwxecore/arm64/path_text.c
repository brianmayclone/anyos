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

typedef struct { int begin, end, dots; float width; } TextLine;

static int prefix(const u16 *s, int start, int end, const void *face, float scale,
                  float limit, int word, float *width) {
    int i = start, split = start;
    float used = 0, at_split = 0;
    while (i < end) {
        int before = i;
        u32 ch = codepoint(s, &i, end);
        if (ch == ' ' && before > start) split = before, at_split = used;
        float next = used + scale*wxe_advance(face, ch);
        if (limit >= 0 && next > limit) {
            if (word && split > start) { *width = at_split; return split; }
            *width = used;
            return before;
        }
        used = next;
    }
    *width = used;
    return i;
}

// DrawString, MeasureString and AddPathString use the same UTF-16 breaks.
int gp_private_text(Path *p, const FontFamily *family, const u16 *s, int n, float em,
                    const RectF *area, const StringFormat *format, RectF *bounds, int *fit, int *lines) {
    if (n < 0) for (n = 0; s[n]; ++n) {}
    if (!(em > 0 && em <= MAX_SIDE) || n > 1<<20) return INVALID;
    if (!format) format = &gdip_default_format;
    float scale = em / family->em, width = 0, step = family->spacing*scale;
    float limit = area->w > 0 ? area->w : -1;
    TextLine *rows = malloc(((size_t)n+1)*sizeof *rows);
    if (!rows) return NO_MEMORY;
    int pos = 0, used = 0, stop = 0;
    while (pos < n && (!(area->h > 0) || (used+1)*step <= area->h)) {
        if (stop <= pos) {
            stop = pos;
            while (stop < n && s[stop] != '\r' && s[stop] != '\n') ++stop;
        }
        TextLine *r = rows + used;
        *r = (TextLine){.begin = pos};
        int last = (format->flags & NO_WRAP) || (area->h > 0 && (used+2)*step > area->h);
        int word = format->trimming == 2 || format->trimming == 4;
        r->end = prefix(s, pos, stop, family->face, scale, limit, !last || word, &r->width);
        int full = r->end < stop;
        if (last && format->trimming >= 3 && (full || stop < n)) {
            float dot = scale*wxe_advance(family->face, '.');
            while (r->dots < 3 && (limit < 0 || (r->dots+1)*dot <= limit)) ++r->dots;
            float room = limit < 0 ? -1 : limit-r->dots*dot;
            r->end = prefix(s, pos, stop, family->face, scale, room, word, &r->width);
            r->width += r->dots*dot;
        }
        if (r->end == pos && full && !r->dots) break;
        if (r->width > width) width = r->width;
        ++used;
        pos = r->end;
        if (last) break;
        if (pos == stop) {
            if (pos < n && s[pos] == '\r') ++pos;
            if (pos < n && s[pos] == '\n') ++pos;
        } else while (pos < stop && s[pos] == ' ') ++pos;
    }
    if (fit) *fit = pos;
    if (lines) *lines = used;
    float height = used*step;
    float y = area->y + format->line_align*(area->h-height)/2;
    if (bounds) *bounds = (RectF){area->x + format->align*(area->w-width)/2,y,width,height};
    int count = p ? p->count : 0, status = OK;
    for (int j = 0; p && j < used && !status; ++j) {
        TextLine r = rows[j];
        float x = area->x + format->align*(area->w-r.width)/2;
        int i = r.begin;
        while (i < r.end || r.dots > 0) {
            u32 ch;
            if (i < r.end) ch = codepoint(s,&i,r.end);
            else { ch = '.'; --r.dots; }
            status = wxe_outline(family->face, ch, x, y + j*step + family->ascent*scale, scale, p, emit_point);
            if (status) break;
            x += scale*wxe_advance(family->face, ch);
        }
    }
    free(rows);
    if (status) p->count = count;
    else if (p && p->count > count) p->fresh = 1;
    return status;
}

int GdipAddPathString(Path *p, const u16 *s, int n, const FontFamily *family, int style,
                      float em, const RectF *area, const StringFormat *format) {
    if (!p || !s || !family || !area || !(em > 0 && em <= MAX_SIDE) || n < -1 ||
        !(area->w >= 0 && area->w <= MAX_SIDE && area->h >= 0 && area->h <= MAX_SIDE)) return INVALID;
    if (!n || !*s) return OK;
    if (family->face) return gp_private_text(p, family, s, n, em, area, format, NULL, NULL, NULL);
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
