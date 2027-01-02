// SPDX-License-Identifier: MIT
// Clipping, polygons, curves, scrolling and frame controls for PE32. The clip
// of a DC is one rectangle in device pixels, as in the PE32+ implementation.
#pragma once
#include "../gdi_curves.h"

int __stdcall GetClientRect(u32, void *);
int WIN(GetClipBox, 8) GetClipBox(u32 dc, Rect *out) {
    Context *d = context(dc);
    if (!d || !out) return 0;
    Rect box = screen_rect();
    if (d->bitmap || d->local_pixels) box = (Rect){0, 0, (int)d->width, (int)d->height};
    else if (d->owner && !GetClientRect(d->owner, &box)) return 0;
    if (d->painting) box = overlap(box, d->paint_area);
    if (d->clipped) box = overlap(box, d->clip);
    if (box.left >= box.right || box.top >= box.bottom) {
        *out = (Rect){0};
        return 1; // NULLREGION
    }
    int dx = d->window_org.x - d->viewport_org.x, dy = d->window_org.y - d->viewport_org.y;
    *out = (Rect){box.left + dx, box.top + dy, box.right + dx, box.bottom + dy};
    return 2; // SIMPLEREGION
}
static int clip_kind(u32 dc) {
    Rect box;
    return GetClipBox(dc, &box);
}
int WIN(SelectClipRgn, 8) SelectClipRgn(u32 dc, u32 region) {
    Context *d = context(dc);
    Rect box = {0};
    if (!d || (region && !GetRgnBox(region, &box))) return 0;
    d->clipped = region != 0;
    d->clip = box;
    d->hole.set = 0;
    return clip_kind(dc);
}
int WIN(GetClipRgn, 8) GetClipRgn(u32 dc, u32 region) {
    Context *d = context(dc);
    if (!d) return -1;
    if (!d->clipped) return 0;
    return SetRectRgn(region, d->clip.left, d->clip.top, d->clip.right, d->clip.bottom) ? 1 : -1;
}
typedef u32 Handle;
#define SHAPE(name, bytes) WIN(name, bytes) name
#define REGION_TAKES(id, list, n) (lookup_region(id)->parts = (list), lookup_region(id)->count = (n))
#include "../region_shapes.h"
int WIN(IntersectClipRect, 20) IntersectClipRect(u32 dc, int l, int t, int r, int b) {
    Context *d = context(dc);
    if (!d) return 0;
    if (!region_coord(l) || !region_coord(t) || !region_coord(r) || !region_coord(b)) {
        SetLastError(87);
        return 0;
    }
    int dx = d->viewport_org.x - d->window_org.x, dy = d->viewport_org.y - d->window_org.y;
    Rect next = {min_i(l, r) + dx, min_i(t, b) + dy, max_i(l, r) + dx, max_i(t, b) + dy};
    if (d->clipped) next = overlap(next, d->clip);
    d->clip = next.left < next.right && next.top < next.bottom ? next : (Rect){0};
    d->clipped = 1;
    return clip_kind(dc);
}
// An exclusion that cuts a full side makes the clip smaller. Another one is a
// hole, which fills leave out. One at a time, the first one stays.
int WIN(ExcludeClipRect, 20) ExcludeClipRect(u32 dc, int l, int t, int r, int b) {
    Rect clip;
    int kind = GetClipBox(dc, &clip);
    if (kind != 2) return kind;
    Rect cut = overlap((Rect){min_i(l, r), min_i(t, b), max_i(l, r), max_i(t, b)}, clip);
    if (cut.left >= cut.right || cut.top >= cut.bottom) return kind;
    int wide = cut.left <= clip.left && cut.right >= clip.right, high = cut.top <= clip.top && cut.bottom >= clip.bottom;
    if (wide && cut.top <= clip.top) clip.top = cut.bottom;
    else if (wide && cut.bottom >= clip.bottom) clip.bottom = cut.top;
    else if (high && cut.left <= clip.left) clip.left = cut.right;
    else if (high && cut.right >= clip.right) clip.right = cut.left;
    else {
        Context *d = context(dc);
        if (d && !d->hole.set && device_point(d, &cut.left, &cut.top) && device_point(d, &cut.right, &cut.bottom))
            d->hole = (ClipHole){cut, 1};
        return 3; // COMPLEXREGION
    }
    return IntersectClipRect(dc, clip.left, clip.top, clip.right, clip.bottom);
}
int WIN(RectVisible, 8) RectVisible(u32 dc, const Rect *rect) {
    Rect clip;
    if (!rect || GetClipBox(dc, &clip) != 2) return 0;
    clip = overlap(*rect, clip);
    Context *d = context(dc);
    if (!d || is_empty(clip) || !device_point(d, &clip.left, &clip.top) ||
        !device_point(d, &clip.right, &clip.bottom)) return 0;
    return clip_visible(clip, &d->hole, paint_parts[d - contexts], d->painting ? d->paint_count : 0);
}
int WIN(PtVisible, 12) PtVisible(u32 dc, int x, int y) {
    Rect clip;
    if (!GetClipBox(dc, &clip)) return -1;
    Context *d = context(dc);
    if (!d || !point_in_parts(&clip, 1, x, y) || !device_point(d, &x, &y)) return 0;
    return clip_visible((Rect){x, y, x + 1, y + 1}, &d->hole, paint_parts[d - contexts],
                        d->painting ? d->paint_count : 0);
}

int WIN(SetROP2, 8) SetROP2(u32 dc, int mode) {
    Context *d = context(dc);
    if (!d || (mode != 13 && mode != 6 && mode != 7)) return 0;
    int old = d->rop;
    d->rop = mode;
    return old;
}
int WIN(GetROP2, 4) GetROP2(u32 dc) {
    Context *d = context(dc);
    return d ? d->rop : 0;
}
int WIN(GetPolyFillMode, 4) GetPolyFillMode(u32 dc) {
    Context *d = context(dc);
    return d ? d->fill_mode : 0;
}
int WIN(SetPolyFillMode, 8) SetPolyFillMode(u32 dc, int mode) {
    Context *d = context(dc);
    if (!d || (mode != 1 && mode != 2)) return 0;
    int old = d->fill_mode;
    d->fill_mode = mode;
    return old;
}
int WIN(GetCurrentPositionEx, 8) GetCurrentPositionEx(u32 dc, Point *out) {
    Context *d = context(dc);
    if (!d || !out) return 0;
    *out = d->position;
    return 1;
}
u32 WIN(CreatePenIndirect, 4) CreatePenIndirect(const Pen *p) {
    return p ? CreatePen(p->style, p->width, p->color) : 0;
}

typedef struct { Context *d; Image im; Rect clip; int ok; } Canvas32;
static int open_canvas(Canvas32 *c, u32 dc) {
    int w, h;
    c->d = context(dc);
    u32 *pixels = c->d ? wxe_dc_pixels(dc, &w, &h) : NULL;
    if (!pixels) return 0;
    c->im = (Image){pixels, w, h, 0};
    c->clip = dc_bounds(c->d, w, h);
    return c->ok = 1;
}
static void close_canvas(Canvas32 *c) {
    wxe_dc_dirty(c->d->handle);
}
static void fill_span(void *to, int l, int r, int y) {
    Canvas32 *c = to;
    if (!brush_rect(c->d, &c->im, overlap((Rect){l, y, r, y + 1}, c->clip), c->d->brush, PATCOPY)) c->ok = 0;
}
static void polygon_span(void *to, int l, int r, int y) {
    Canvas32 *c = to;
    Rect area = overlap((Rect){l, y, r, y + 1}, c->clip);
    if (is_empty(area)) return;
    unsigned at = 0;
    int start, end;
    while (copy_span(c->d, y, area.left, area.right, 0, &at, &start, &end))
        fill_span(c, start, end, y);
}
static int fill_points(Canvas32 *c, const Point *p, const int *counts, int n) {
    if (c->d->brush == STOCK + 5) return 1;
    if (!scan_polygons(p, counts, n, c->d->fill_mode == 2, c->clip,
                       c->d->hole.set ? &c->d->hole.cut : NULL, polygon_span, c)) SetLastError(8), c->ok = 0;
    return c->ok;
}
static void stroke_points(Canvas32 *c, const Point *p, int n, int closed) {
    const Pen *pen = pen_object(c->d->pen);
    if (!pen || pen->style == 5) return;
    u32 color = opaque_color(c->d, c->d->pen == STOCK + 19 ? c->d->dc_pen : pen->color);
    for (int i = 0; i + !closed < n; ++i)
        stroke_clipped(&c->im, c->clip, &c->d->hole, p[i], p[(i + 1) % n], pen->style == 6 ? 0 : pen->style,
                       max_i(pen->width, 1), color, c->d->rop, paint_parts[c->d - contexts],
                       c->d->painting ? c->d->paint_count : 0);
}
static int paint_shape(Canvas32 *c, const Point *p, int n) {
    if (!fill_points(c, p, &n, 1)) return 0;
    stroke_points(c, p, n, 1);
    close_canvas(c);
    return 1;
}
// Copy logical points to device space. The caller frees the result.
static Point *device_points(Context *d, const Point *in, int n) {
    if (!in || n < 1 || n > 1 << 20) {
        SetLastError(87);
        return NULL;
    }
    Point *p = malloc(n * sizeof *p);
    if (!p) SetLastError(8);
    for (int i = 0; p && i < n; ++i) {
        p[i] = in[i];
        if (device_point(d, &p[i].x, &p[i].y)) continue;
        free(p);
        SetLastError(87);
        return NULL;
    }
    return p;
}
int WIN(PolyPolygon, 16) PolyPolygon(u32 dc, const Point *in, const int *counts, int n) {
    Canvas32 c;
    int64_t total = 0;
    for (int i = 0; counts && i < n; ++i) total += counts[i] < 2 ? 1 << 21 : counts[i];
    if (!open_canvas(&c, dc)) return 0;
    Point *p = counts && n > 0 && total <= 1 << 20 ? device_points(c.d, in, (int)total) : NULL;
    if (!p) return 0;
    int ok = fill_points(&c, p, counts, n);
    const Point *part = p;
    for (int i = 0; ok && i < n; part += counts[i++]) stroke_points(&c, part, counts[i], 1);
    free(p);
    close_canvas(&c);
    return ok;
}
int WIN(Polygon, 12) Polygon(u32 dc, const Point *in, int n) { return PolyPolygon(dc, in, &n, 1); }
int WIN(Polyline, 12) Polyline(u32 dc, const Point *in, int n) {
    Canvas32 c;
    Point *p = n >= 2 && open_canvas(&c, dc) ? device_points(c.d, in, n) : NULL;
    if (!p) return 0;
    stroke_points(&c, p, n, 0);
    free(p);
    close_canvas(&c);
    return 1;
}
static int shape_bounds(const Context *d, Rect *r) {
    if (!device_point(d, &r->left, &r->top) || !device_point(d, &r->right, &r->bottom)) return 0;
    *r = (Rect){min_i(r->left, r->right), min_i(r->top, r->bottom), max_i(r->left, r->right) - 1, max_i(r->top, r->bottom) - 1};
    return r->left < r->right && r->top < r->bottom;
}
int WIN(RoundRect, 28) RoundRect(u32 dc, int l, int t, int r, int b, int w, int h) {
    Canvas32 c;
    Rect box = {l, t, r, b};
    Point p[CIRCLE + 4];
    return open_canvas(&c, dc) && shape_bounds(c.d, &box) && paint_shape(&c, p, rounded_points(box, w, h, p));
}
int WIN(Ellipse, 20) Ellipse(u32 dc, int l, int t, int r, int b) { return RoundRect(dc, l, t, r, b, 1 << 20, 1 << 20); }
// kind 0 is an open arc, 1 a chord and 2 a pie.
static int draw_arc(u32 dc, Rect box, Point from, Point to, int kind) {
    Canvas32 c;
    Point p[CIRCLE + 2];
    if (!open_canvas(&c, dc) || !shape_bounds(c.d, &box) || !device_point(c.d, &from.x, &from.y) ||
        !device_point(c.d, &to.x, &to.y)) return 0;
    int n = arc_points(box, from, to, kind == 2, p);
    if (kind) return paint_shape(&c, p, n);
    stroke_points(&c, p, n, 0);
    close_canvas(&c);
    return 1;
}
#define ARC(name, kind) \
    int WIN(name, 36) name(u32 dc, int l, int t, int r, int b, int x1, int y1, int x2, int y2) { \
        return draw_arc(dc, (Rect){l, t, r, b}, (Point){x1, y1}, (Point){x2, y2}, kind); \
    }
ARC(Arc, 0)
ARC(Chord, 1)
ARC(Pie, 2)
#undef ARC

// Bresenham without the last pixel. The callback may draw.
int WIN(LineDDA, 24) LineDDA(int x, int y, int x2, int y2, void(__stdcall *step)(int, int, u32), u32 data) {
    if (!step) return 0;
    int64_t dx = (int64_t)x2 - x, dy = (int64_t)y2 - y;
    int sx = dx < 0 ? -1 : 1, sy = dy < 0 ? -1 : 1;
    dx *= sx;
    dy *= -sy;
    int64_t error = dx + dy;
    while (x != x2 || y != y2) {
        step(x, y, data);
        int64_t e = 2 * error;
        if (e >= dy) error += dy, x += sx;
        if (e <= dx) error += dx, y += sy;
    }
    return 1;
}
static void flood_mask_rect(u8 *seen, Rect clip, Rect area, int blocked) {
    Rect part = overlap(clip, area);
    if (is_empty(part)) return;
    int stride = clip.right - clip.left;
    for (int j = part.top; j < part.bottom; ++j)
        __builtin_memset(seen + (j - clip.top) * stride + (part.left - clip.left), blocked, part.right - part.left);
}

// Fill from one point: up to a border colour, or over one surface colour.
int WIN(ExtFloodFill, 20) ExtFloodFill(u32 dc, int x, int y, u32 color, u32 type) {
    Canvas32 c;
    if (type > 1 || !open_canvas(&c, dc) || !device_point(c.d, &x, &y) || x < c.clip.left || x >= c.clip.right ||
        y < c.clip.top || y >= c.clip.bottom) return 0;
    int w = c.clip.right - c.clip.left, h = c.clip.bottom - c.clip.top;
    u32 wanted = swap_rb(color) & 0xffffff;
    u8 *seen = malloc(w * h);
    Point *stack = malloc((w * h + 1) * sizeof *stack);
    int depth = 0, painted = 0;
    if (seen && stack) {
        // Block gaps before walking. Clipping only the final spans would
        // still let the fill reach disconnected pieces of the update.
        unsigned n = c.d->painting ? c.d->paint_count : 0;
        __builtin_memset(seen, n ? 1 : 0, w * h);
        for (unsigned i = 0; i < n; ++i)
            flood_mask_rect(seen, c.clip, paint_parts[c.d - contexts][i], 0);
        // Apply the exclusion last so no update rectangle can reopen it.
        if (c.d->hole.set) flood_mask_rect(seen, c.clip, c.d->hole.cut, 1);
        u8 *seed = seen + (y - c.clip.top) * w + (x - c.clip.left);
        if (!*seed) {
            *seed = 1;
            stack[depth++] = (Point){x, y};
        }
        while (depth) {
            Point p = stack[--depth];
            u8 *mark = seen + (p.y - c.clip.top) * w + (p.x - c.clip.left);
            int same = (row(&c.im, p.y)[p.x] & 0xffffff) == wanted;
            if (*mark == 2 || same != (int)type) continue;
            *mark = 2;
            painted = 1;
            const Point next[] = {{p.x - 1, p.y}, {p.x + 1, p.y}, {p.x, p.y - 1}, {p.x, p.y + 1}};
            for (int i = 0; i < 4; ++i) {
                Point q = next[i];
                if (q.x < c.clip.left || q.x >= c.clip.right || q.y < c.clip.top || q.y >= c.clip.bottom) continue;
                u8 *m = seen + (q.y - c.clip.top) * w + (q.x - c.clip.left);
                if (*m) continue;
                *m = 1; // queued once, so the stack never exceeds the area
                stack[depth++] = q;
            }
        }
        for (int j = 0; painted && j < h; ++j)
            for (int i = 0; i < w; ++i) {
                int start = i;
                while (i < w && seen[j * w + i] == 2) ++i;
                if (i > start) fill_span(&c, c.clip.left + start, c.clip.left + i, c.clip.top + j);
            }
        if (painted) close_canvas(&c);
    } else {
        SetLastError(8);
    }
    free(seen);
    free(stack);
    return painted;
}
int WIN(FloodFill, 16) FloodFill(u32 dc, int x, int y, u32 color) { return ExtFloodFill(dc, x, y, color, 0); }

const u32 *wxe_pixels_of(u32 bitmap, int *w, int *h);
DibMirror *wxe_bitmap_mirror(u32);
int WIN(GetBitmapBits, 12) GetBitmapBits(u32 bitmap, int count, void *out) {
    int w, h;
    const u32 *pixels = wxe_pixels_of(bitmap, &w, &h);
    if (!pixels || count < 0) return 0;
    int bytes = w * h * 4;
    if (!out) return bytes;
    bytes = min_i(bytes, count);
    __builtin_memcpy(out, pixels, bytes);
    return bytes;
}

int WIN(SetBitmapBits, 12) SetBitmapBits(u32 bitmap, u32 count, const void *bits) {
    int w, h;
    u32 *pixels = (u32 *)wxe_pixels_of(bitmap, &w, &h);
    if (!pixels || !bits) return 0;
    u32 bytes = (u32)w * (u32)h * 4;
    if (bytes > count) bytes = count;
    __builtin_memcpy(pixels, bits, bytes);
    wxe_dib_store(wxe_bitmap_mirror(bitmap));
    return (int)bytes;
}

int WIN(FrameRect, 12) FrameRect(u32 dc, const Rect *r, u32 brush) {
    if (!r || r->left >= r->right || r->top >= r->bottom) return 0;
    return FillRect(dc, &(Rect){r->left, r->top, r->right, r->top + 1}, brush) &&
           FillRect(dc, &(Rect){r->left, r->bottom - 1, r->right, r->bottom}, brush) &&
           FillRect(dc, &(Rect){r->left, r->top, r->left + 1, r->bottom}, brush) &&
           FillRect(dc, &(Rect){r->right - 1, r->top, r->right, r->bottom}, brush);
}
int WIN(InvertRect, 8) InvertRect(u32 dc, const Rect *r) {
    return r && PatBlt(dc, r->left, r->top, r->right - r->left, r->bottom - r->top, DSTINVERT);
}
#define Handle u32
#include "../gdi_frames.h"
#undef Handle
int WIN(DrawEdge, 16) DrawEdge(u32 dc, Rect *r, u32 edge, u32 flags) { return draw_edge(dc, r, edge, flags); }
int WIN(DrawFrameControl, 16) DrawFrameControl(u32 dc, Rect *r, u32 type, u32 state) {
    return draw_frame_control(dc, r, type, state);
}

// ---- Scrolling. The exposed area is what the moved pixels do not cover.
static u32 scroll_pixels(u32 dc, int dx, int dy, const Rect *scroll, const Rect *clip, Rect *exposed) {
    Rect box;
    *exposed = (Rect){0};
    if (GetClipBox(dc, &box) < 2) return CreateRectRgn(0, 0, 0, 0);
    if (clip) box = overlap(box, *clip);
    Rect from = overlap(scroll ? *scroll : box, box);
    Rect to = overlap((Rect){from.left + dx, from.top + dy, from.right + dx, from.bottom + dy}, box);
    int moved = to.left < to.right && to.top < to.bottom;
    if (moved) BitBlt(dc, to.left, to.top, to.right - to.left, to.bottom - to.top, dc, to.left - dx, to.top - dy, 0xcc0020);
    u32 all = CreateRectRgnIndirect(&from), kept = moved ? CreateRectRgnIndirect(&to) : 0;
    if (all && kept) CombineRgn(all, all, kept, 4); // RGN_DIFF
    if (kept) DeleteObject(kept);
    if (all) GetRgnBox(all, exposed);
    return all;
}
int WIN(ScrollDC, 28) ScrollDC(u32 dc, int dx, int dy, const Rect *scroll, const Rect *clip, u32 region, Rect *update) {
    Rect exposed;
    u32 all = context(dc) ? scroll_pixels(dc, dx, dy, scroll, clip, &exposed) : 0;
    if (!all) return 0;
    if (region) CombineRgn(region, all, 0, 5);
    if (update) *update = exposed;
    DeleteObject(all);
    return 1;
}
int __stdcall InvalidateRect(u32, const void *, int);
int __stdcall ClientToScreen(u32, void *);
u32 __stdcall GetWindow(u32, u32);
int __stdcall SetWindowPos(u32, u32, int, int, int, int, u32);
int __stdcall GetUpdateRect(u32, void *, int);
int WIN(ScrollWindowEx, 32)
ScrollWindowEx(u32 window, int dx, int dy, const Rect *scroll, const Rect *clip, u32 region, Rect *update, u32 flags) {
    Rect exposed, pending;
    u32 dc = GetDC(window);
    if (!dc) return 0;
    // A pending update moves along with the pixels it belongs to.
    int stale = GetUpdateRect(window, &pending, 0);
    u32 all = scroll_pixels(dc, dx, dy, scroll, clip, &exposed);
    ReleaseDC(window, dc);
    if (!all) return 0;
    if (flags & 1) { // SW_SCROLLCHILDREN
        Point at = {0, 0};
        ClientToScreen(window, &at);
        for (u32 child = GetWindow(window, 5), next; child; child = next) {
            Rect r;
            next = GetWindow(child, 2);
            if (!GetWindowRect(child, &r)) continue;
            r = (Rect){r.left - at.x, r.top - at.y, r.right - at.x, r.bottom - at.y};
            if (scroll) {
                Rect hit = overlap(r, *scroll);
                if (hit.left >= hit.right || hit.top >= hit.bottom) continue;
            }
            SetWindowPos(child, 0, r.left + dx, r.top + dy, 0, 0, 0x15); // no size, z-order or activation
        }
    }
    if (region) CombineRgn(region, all, 0, 5);
    if (update) *update = exposed;
    int kind = GetRgnBox(all, &exposed);
    if ((flags & 2) && kind > 1) { // SW_INVALIDATE
        InvalidateRect(window, &exposed, !!(flags & 4));
        if (stale) {
            pending = (Rect){pending.left + dx, pending.top + dy, pending.right + dx, pending.bottom + dy};
            InvalidateRect(window, &pending, 0);
        }
    }
    DeleteObject(all);
    return kind;
}
int WIN(ScrollWindow, 20) ScrollWindow(u32 window, int dx, int dy, const Rect *scroll, const Rect *clip) {
    return ScrollWindowEx(window, dx, dy, scroll, clip, 0, NULL, 2 | 4 | (scroll ? 0 : 1)) != 0;
}

// The one physical family, as LOGFONT and TEXTMETRIC. The A variant converts.
typedef int(__stdcall *FontVisitor)(const void *, const void *, u32, u32);
static int list_fonts(u32 dc, const u16 *face, u8 charset, FontVisitor visit, u32 data, int wide, int extended) {
    static const u8 charsets[] = {0, 238, 204, 161, 162, 186, 163};
    static const char *const scripts[] = {"Western", "Central European", "Cyrillic", "Greek", "Turkish", "Baltic", "Vietnamese"};
    static const u16 family[] = u"Inter";
    if (!visit || !context(dc)) return 0;
    int named = face && face[0], result = 1;
    for (int i = 0; named; ++i) {
        u16 a = face[i], b = family[i];
        if ((a >= 'A' && a <= 'Z' ? a + 32 : a) != (b >= 'A' && b <= 'Z' ? b + 32 : b)) return 1;
        if (!a) break;
    }
    // ENUMLOGFONTEX: LOGFONT, full name, style and script.
    struct { FontAttributes attr; u16 text[32 + 64 + 32 + 32]; } w;
    struct { FontAttributes attr; char text[32 + 64 + 32 + 32]; } a;
    for (unsigned k = 0; k < sizeof charsets; ++k) {
        if (charset != 1 && charset != charsets[k]) continue;
        __builtin_memset(&w, 0, sizeof w);
        w.attr.height = 16;
        w.attr.weight = 400;
        w.attr.pitch = 0x22;
        w.attr.charset = charsets[k];
        __builtin_memcpy(w.text, family, sizeof family);
        __builtin_memcpy(w.text + 32, family, sizeof family);
        for (int i = 0; "Regular"[i]; ++i) w.text[96 + i] = "Regular"[i];
        for (int i = 0; scripts[k][i]; ++i) w.text[128 + i] = scripts[k][i];
        u32 metric[24] = {0}; // NEWTEXTMETRICEX, zero beyond the text metrics
        if (wide) {
            TextMetrics m;
            if (!GetTextMetricsW(dc, &m)) return 0;
            m.charset = charsets[k];
            __builtin_memcpy(metric, &m, sizeof m);
        } else {
            TextMetricsA m;
            if (!GetTextMetricsA(dc, &m)) return 0;
            m.charset = charsets[k];
            __builtin_memcpy(metric, &m, sizeof m);
            a.attr = w.attr;
            for (unsigned i = 0; i < sizeof a.text; ++i) a.text[i] = (char)w.text[i];
        }
        result = visit(wide ? (void *)&w : (void *)&a, metric, 4, data);
        if (!result || !named || !extended) break;
    }
    return result;
}
static const u16 *face_units(const char *face, u16 *out) {
    if (!face) return NULL;
    if (!MultiByteToWideChar(0, 0, face, -1, out, 32)) out[0] = 1; // no such family
    return out;
}
int WIN(EnumFontFamiliesExW, 20) EnumFontFamiliesExW(u32 dc, const LogicalFont *f, void *visit, u32 data, u32 flags) {
    return !flags && f ? list_fonts(dc, f->face, f->attr.charset, visit, data, 1, 1) : 0;
}
int WIN(EnumFontFamiliesExA, 20) EnumFontFamiliesExA(u32 dc, const void *font, void *visit, u32 data, u32 flags) {
    u16 name[32];
    const FontAttributes *f = font;
    return !flags && f ? list_fonts(dc, face_units((const char *)(f + 1), name), f->charset, visit, data, 0, 1) : 0;
}
#define ENUM_FONTS(name) \
    int WIN(name##W, 16) name##W(u32 dc, const u16 *face, void *visit, u32 data) { \
        return list_fonts(dc, face, 1, visit, data, 1, 0); \
    } \
    int WIN(name##A, 16) name##A(u32 dc, const char *face, void *visit, u32 data) { \
        u16 wide[32]; \
        return list_fonts(dc, face_units(face, wide), 1, visit, data, 0, 0); \
    }
ENUM_FONTS(EnumFonts)
ENUM_FONTS(EnumFontFamilies)
#undef ENUM_FONTS
