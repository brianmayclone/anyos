// SPDX-License-Identifier: MIT
// PE32+: enhanced metafiles on a device context, and their records one by one.
// The file has its own mapping, from its logical units to pixels of its
// reference device. It is joined with the way from there into the rectangle
// of the caller and set as one world transformation.
#include "metafile.h"

void *memset(void *, int, size_t);
void *memcpy(void *, const void *, size_t);
int SaveDC(Handle);
int RestoreDC(Handle, int);
int SetGraphicsMode(Handle, int);
int SetMapMode(Handle, int);
int SetWindowOrgEx(Handle, int, int, Point *);
int SetViewportOrgEx(Handle, int, int, Point *);
int SetBrushOrgEx(Handle, int, int, Point *);
int SetWorldTransform(Handle, const void *);
int SetBkMode(Handle, int);
int SetPolyFillMode(Handle, int);
int SetROP2(Handle, int);
int SetStretchBltMode(Handle, int);
u32 SetTextAlign(Handle, u32);
u32 SetTextColor(Handle, u32);
u32 SetBkColor(Handle, u32);
int MoveToEx(Handle, int, int, Point *);
int LineTo(Handle, int, int);
u32 SetPixel(Handle, int, int, u32);
int Rectangle(Handle, int, int, int, int);
int Ellipse(Handle, int, int, int, int);
int RoundRect(Handle, int, int, int, int, int, int);
int Arc(Handle, int, int, int, int, int, int, int, int);
int Chord(Handle, int, int, int, int, int, int, int, int);
int Pie(Handle, int, int, int, int, int, int, int, int);
int Polyline(Handle, const Point *, int);
int PolyPolygon(Handle, const Point *, const int *, int);
int IntersectClipRect(Handle, int, int, int, int);
int ExcludeClipRect(Handle, int, int, int, int);
int ExtSelectClipRgn(Handle, Handle, int);
Handle CreateRectRgn(int, int, int, int);
int CombineRgn(Handle, Handle, Handle, int);
Handle CreatePen(int, int, u32);
Handle ExtCreatePen(u32, u32, const void *, u32, const u32 *);
Handle CreateBrushIndirect(const void *);
Handle CreateDIBPatternBrushPt(const void *, u32);
Handle CreateFontIndirectW(const void *);
int DeleteObject(Handle);
int PatBlt(Handle, int, int, int, int, u32);
int StretchDIBits(Handle, int, int, int, int, int, int, int, int, const void *, const void *, u32, u32);
int AlphaBlend(Handle, int, int, int, int, Handle, int, int, int, int, u32);
Handle CreateDIBSection(Handle, const void *, u32, void **, Handle, u32);
int ExtTextOutW(Handle, int, int, u32, const Rect *, const u16 *, u32, const int *);
int ExtTextOutA(Handle, int, int, u32, const Rect *, const char *, u32, const int *);

typedef struct { float xx, xy, yx, yy, dx, dy; } World;
typedef struct Mapping Mapping;
struct Mapping {
    World world;
    int mode;
    Point window, viewport;
    Size window_ext, viewport_ext;
    Mapping *below;
};
typedef struct Play Play;
struct Play { // one run through a file, found again by its handle table
    Handle *table;
    u32 count;
    World base; // from pixels of the file to pixels of the target
    Mapping now;
    const Header *file;
    Play *next;
};
static Play *plays;
static volatile int plays_lock;
static void lock(void) { while (__atomic_exchange_n(&plays_lock, 1, __ATOMIC_ACQUIRE)) __builtin_ia32_pause(); }
static void unlock(void) { __atomic_store_n(&plays_lock, 0, __ATOMIC_RELEASE); }

static World join(World a, World b) { // a first
    return (World){a.xx * b.xx + a.xy * b.yx, a.xx * b.xy + a.xy * b.yy, a.yx * b.xx + a.yy * b.yx, a.yx * b.xy + a.yy * b.yy,
                   a.dx * b.xx + a.dy * b.yx + b.dx, a.dx * b.xy + a.dy * b.yy + b.dy};
}
static int apply(Handle dc, const Play *p) {
    const Mapping *m = &p->now;
    World page = {1, 0, 0, 1, 0, 0};
    page.xx = (float)m->viewport_ext.width / (float)m->window_ext.width;
    page.yy = (float)m->viewport_ext.height / (float)m->window_ext.height;
    page.dx = (float)m->viewport.x - (float)m->window.x * page.xx;
    page.dy = (float)m->viewport.y - (float)m->window.y * page.yy;
    World all = join(join(m->world, page), p->base);
    return SetWorldTransform(dc, &all);
}
static void map_mode(Play *p, int mode) {
    static const int units[] = {0, 0, 254, 2540, 100, 1000, 1440, 254};
    Mapping *m = &p->now;
    if (mode < 1 || mode > 8) return;
    m->mode = mode;
    if (mode == 1) m->window_ext = m->viewport_ext = (Size){1, 1};
    else if (mode != 8) { // units per inch, y upwards
        const Header *h = p->file;
        m->window_ext = (Size){units[mode], units[mode]};
        m->viewport_ext = (Size){(int)((float)h->device.width * 25.4f / (float)h->millimeters.width + .5f), -(int)((float)h->device.height * 25.4f / (float)h->millimeters.height + .5f)};
    }
}
static int scale(int *v, int by, int over) {
    if (!by || !over) return 0;
    *v = (int)((long long)*v * by / over);
    if (!*v) *v = 1;
    return 1;
}

static int clip_region(Handle dc, const Play *p, const u32 *r, u32 words) {
    u32 bytes = r[0], mode = r[1];
    if (!bytes) return ExtSelectClipRgn(dc, 0, 5) != 0;
    if (bytes < 32 || bytes / 4 > words - 2 || r[4] > (bytes - 32) / 16) return 0;
    const Rect *parts = (const Rect *)(r + 10);
    Handle all = CreateRectRgn(0, 0, 0, 0);
    int ok = all != 0;
    for (u32 i = 0; ok && i < r[4]; ++i) {
        const World *b = &p->base;
        Handle one = CreateRectRgn((int)((float)parts[i].left * b->xx + b->dx), (int)((float)parts[i].top * b->yy + b->dy),
                                   (int)((float)parts[i].right * b->xx + b->dx + .5f), (int)((float)parts[i].bottom * b->yy + b->dy + .5f));
        ok = one && CombineRgn(all, all, one, 2);
        if (one) DeleteObject(one);
    }
    // The first copy of a file replaces no more than its own clip, but the
    // target has only one. What the caller had clipped is restored at the end.
    if (ok) ok = ExtSelectClipRgn(dc, all, (int)mode) != 0;
    if (all) DeleteObject(all);
    return ok;
}
static int text(Handle dc, const Record *r, int wide) {
    const u32 *d = r->data;
    u32 n = d[9], at = d[10], steps = d[16], pairs = d[11] & 0x2000 ? 2 : 1, unit = wide ? 2 : 1;
    if (r->bytes < 76 || n > 65536 || at > r->bytes || n * unit > r->bytes - at) return 0;
    const int *step = steps && !(steps & 3) && steps <= r->bytes && 4 * pairs * n <= r->bytes - steps ? (const int *)((const u8 *)r + steps) : 0;
    const Rect *box = d[11] & 6 ? (const Rect *)(d + 12) : 0;
    const void *s = (const u8 *)r + at;
    u32 flags = d[11] & 0x3016;
    return wide ? ExtTextOutW(dc, (int)d[7], (int)d[8], flags, box, s, n, step) : ExtTextOutA(dc, (int)d[7], (int)d[8], flags, box, s, n, step);
}
static int inside(const Record *r, u32 at, u32 bytes) { return bytes && at >= 8 && !(at & 3) && at <= r->bytes && bytes <= r->bytes - at; }
typedef struct { u32 size; int width, height; u16 planes, bits; u32 compression, bytes; int unused[4]; } Dib;
static const Dib *dib_in(const Record *r, u32 info, u32 info_bytes, u32 bits, u32 bytes) {
    if (!inside(r, info, info_bytes) || info_bytes < 40 || !inside(r, bits, bytes)) return 0;
    const Dib *h = (const Dib *)((const u8 *)r + info);
    if (h->width <= 0 || h->width > 32767 || !h->height || h->height > 32767 || h->height < -32767 || h->bits > 32) return 0;
    u32 rows = (u32)(h->height < 0 ? -h->height : h->height);
    if (!h->compression && ((u32)h->width * h->bits + 31) / 32 * 4 * rows > bytes) return 0;
    return h;
}
static int blit(Handle dc, const Record *r) {
    const u32 *d = r->data;
    int x = (int)d[4], y = (int)d[5], w = (int)d[6], h = (int)d[7], sx = (int)d[9], sy = (int)d[10];
    if (r->bytes < 100) return 0;
    if (!d[20]) return r->type == EMR_ALPHABLEND ? 0 : PatBlt(dc, x, y, w, h, d[8]);
    const Dib *dib = dib_in(r, d[19], d[20], d[21], d[22]);
    if (!dib) return 0;
    int sw = w, sh = h, height = dib->height < 0 ? -dib->height : dib->height;
    if (r->type != EMR_BITBLT) {
        if (r->bytes < 108) return 0;
        sw = (int)d[23], sh = (int)d[24];
    }
    const u8 *bits = (const u8 *)r + d[21];
    if (r->type != EMR_ALPHABLEND) return StretchDIBits(dc, x, y, w, h, sx, dib->height < 0 ? sy : height - sy - sh, sw, sh, bits, dib, d[18], d[8]) > 0;
    void *pixels = 0;
    int ok = 0;
    Handle memory = CreateCompatibleDC(dc), section = memory && dib->bits == 32 ? CreateDIBSection(memory, dib, 0, &pixels, 0, 0) : 0;
    if (section && pixels) {
        memcpy(pixels, bits, 4 * (size_t)dib->width * (size_t)height);
        Handle old = SelectObject(memory, section);
        ok = AlphaBlend(dc, x, y, w, h, memory, sx, sy, sw, sh, d[8]);
        SelectObject(memory, old);
    }
    if (section) DeleteObject(section);
    if (memory) DeleteDC(memory);
    return ok;
}
// Points of 16 or 32 bits. Curves become lines.
static int shape(Handle dc, const Record *r) {
    u32 type = r->type;
    int small = type >= EMR_POLYBEZIER16, many, curve, from_here, closed;
    if (small) type -= EMR_POLYBEZIER16 - EMR_POLYBEZIER;
    many = type == EMR_POLYPOLYLINE || type == EMR_POLYPOLYGON;
    closed = type == EMR_POLYGON || type == EMR_POLYPOLYGON;
    curve = type == EMR_POLYBEZIER || type == EMR_POLYBEZIERTO;
    from_here = type == EMR_POLYBEZIERTO || type == EMR_POLYLINETO;
    u32 words = (r->bytes - 8) / 4, groups = 1, total, head = many ? 6 : 5;
    if (words < head) return 0;
    if (many) groups = r->data[4], total = r->data[5];
    else total = r->data[4];
    if (groups < 1 || groups > words || (many && groups > words - 6)) return 0;
    if (many) head += groups;
    if (total > 1 << 20 || (small ? total : 2 * total) > words - head) return 0;
    Point *p = malloc(sizeof *p * ((size_t)(curve ? 8 : 1) * total + 2));
    const int one = (int)total, *counts = many ? (const int *)(r->data + 6) : &one;
    if (!p) return fail_with(8);
    u32 n = 0, sum = 0;
    int ok = 1;
    for (u32 i = 0; i < groups; ++i) {
        if (counts[i] < 0 || (u32)counts[i] > total - sum) return free(p), 0;
        sum += (u32)counts[i];
    }
    const short *s = (const short *)(r->data + head);
    const int *l = (const int *)(r->data + head);
    if (from_here) GetCurrentPositionEx(dc, &p[n++]);
    for (u32 i = 0; i < total; ++i) {
        Point q = small ? (Point){s[2 * i], s[2 * i + 1]} : (Point){l[2 * i], l[2 * i + 1]};
        u32 place = i + (from_here ? 1 : 0);
        if (!curve || !place) { p[n++] = q; continue; }
        if (place % 3) continue;
        Point c[2];
        for (u32 k = 0; k < 2; ++k) {
            u32 j = i - 2 + k;
            c[k] = small ? (Point){s[2 * j], s[2 * j + 1]} : (Point){l[2 * j], l[2 * j + 1]};
        }
        Point a = p[n - 1];
        for (int step = 1; step <= 16; ++step) {
            float t = (float)step / 16, u = 1 - t, f[4] = {u * u * u, 3 * u * u * t, 3 * u * t * t, t * t * t};
            float x = f[0] * (float)a.x + f[1] * (float)c[0].x + f[2] * (float)c[1].x + f[3] * (float)q.x;
            float y = f[0] * (float)a.y + f[1] * (float)c[0].y + f[2] * (float)c[1].y + f[3] * (float)q.y;
            p[n++] = (Point){(int)(x < 0 ? x - .5f : x + .5f), (int)(y < 0 ? y - .5f : y + .5f)};
        }
    }
    if (closed) ok = PolyPolygon(dc, p, counts, (int)groups);
    else if (many) {
        const Point *at = p;
        for (u32 i = 0; ok && i < groups; at += counts[i++]) ok = Polyline(dc, at, counts[i]);
    } else ok = Polyline(dc, p, (int)n);
    if (from_here && n) MoveToEx(dc, p[n - 1].x, p[n - 1].y, 0);
    free(p);
    return ok;
}
static Handle make(const Record *r) {
    const u32 *d = r->data;
    u32 bytes = r->bytes;
    if (r->type == EMR_CREATEPEN) return bytes >= 28 ? CreatePen((int)d[1], (int)d[2], d[4]) : 0;
    if (r->type == EMR_EXTCREATEFONTINDIRECTW) return bytes >= 104 ? CreateFontIndirectW(d + 1) : 0;
    struct { u32 style, color; Handle hatch; } brush = {0};
    if (r->type == EMR_CREATEBRUSHINDIRECT && bytes >= 24) {
        brush.style = d[1], brush.color = d[2], brush.hatch = d[3];
        return CreateBrushIndirect(&brush);
    }
    if (r->type == EMR_EXTCREATEPEN && bytes >= 52) {
        brush.style = d[7], brush.color = d[8], brush.hatch = d[9];
        u32 dashes = d[10] <= 16 && bytes >= 52 + 4 * d[10] ? d[10] : 0;
        return ExtCreatePen(d[5], d[6], &brush, dashes, dashes ? d + 11 : 0);
    }
    if ((r->type == EMR_CREATEDIBPATTERNBRUSHPT || r->type == EMR_CREATEMONOBRUSH) && bytes >= 32) {
        const Dib *dib = dib_in(r, d[2], d[3], d[4], d[5]);
        u8 *packed = dib ? malloc((size_t)d[3] + d[5]) : 0;
        if (!packed) return 0;
        memcpy(packed, dib, d[3]);
        memcpy(packed + d[3], (const u8 *)r + d[4], d[5]);
        Handle b = CreateDIBPatternBrushPt(packed, d[1]);
        free(packed);
        return b;
    }
    return 0;
}

static u32 least(u32 type) { // words after the type and the size
    switch (type) {
    case EMR_SETWINDOWEXTEX: case EMR_SETWINDOWORGEX: case EMR_SETVIEWPORTEXTEX: case EMR_SETVIEWPORTORGEX: case EMR_SETBRUSHORGEX:
    case EMR_MOVETOEX: case EMR_LINETO: case EMR_EXTSELECTCLIPRGN: return 2;
    case EMR_SETPIXELV: return 3;
    case EMR_EXCLUDECLIPRECT: case EMR_INTERSECTCLIPRECT: case EMR_SCALEVIEWPORTEXTEX: case EMR_SCALEWINDOWEXTEX:
    case EMR_ELLIPSE: case EMR_RECTANGLE: return 4;
    case EMR_ROUNDRECT: case EMR_SETWORLDTRANSFORM: return 6;
    case EMR_MODIFYWORLDTRANSFORM: return 7;
    case EMR_ARC: case EMR_CHORD: case EMR_PIE: return 8;
    case EMR_STRETCHDIBITS: return 18;
    case EMR_EXTTEXTOUTA: case EMR_EXTTEXTOUTW: return 17;
    case EMR_SAVEDC: case EMR_EOF: case EMR_SETMETARGN: case EMR_GDICOMMENT: case EMR_HEADER: return 0;
    default: return 1;
    }
}
static int restore(Handle dc, Play *p, int by) {
    if (by >= 0) return 0;
    for (int i = by; i; ++i) {
        Mapping *m = p->now.below;
        if (!m) return 0;
        p->now = *m;
        free(m);
    }
    return RestoreDC(dc, by);
}
static int run(Handle dc, Play *p, const Record *r) {
    const int *d = (const int *)r->data;
    Mapping *m = &p->now;
    u32 words = (r->bytes - 8) / 4;
    if (r->bytes < 8 || words < least(r->type)) return 0;
    switch (r->type) {
    case EMR_HEADER: case EMR_EOF: case EMR_GDICOMMENT: case EMR_SETMAPPERFLAGS: case EMR_SETMETARGN: case EMR_SETCOLORADJUSTMENT: return 1;
    case EMR_SETWINDOWORGEX: m->window = (Point){d[0], d[1]}; return apply(dc, p);
    case EMR_SETVIEWPORTORGEX: m->viewport = (Point){d[0], d[1]}; return apply(dc, p);
    case EMR_SETWINDOWEXTEX: if (m->mode < 7 || !d[0] || !d[1]) return 1; m->window_ext = (Size){d[0], d[1]}; return apply(dc, p);
    case EMR_SETVIEWPORTEXTEX: if (m->mode < 7 || !d[0] || !d[1]) return 1; m->viewport_ext = (Size){d[0], d[1]}; return apply(dc, p);
    case EMR_SCALEWINDOWEXTEX: return scale(&m->window_ext.width, d[0], d[1]) && scale(&m->window_ext.height, d[2], d[3]) && apply(dc, p);
    case EMR_SCALEVIEWPORTEXTEX: return scale(&m->viewport_ext.width, d[0], d[1]) && scale(&m->viewport_ext.height, d[2], d[3]) && apply(dc, p);
    case EMR_SETMAPMODE: map_mode(p, d[0]); return apply(dc, p);
    case EMR_SETWORLDTRANSFORM: memcpy(&m->world, d, sizeof m->world); return apply(dc, p);
    case EMR_MODIFYWORLDTRANSFORM: {
        World by;
        memcpy(&by, d, sizeof by);
        m->world = d[6] == 1 ? (World){1, 0, 0, 1, 0, 0} : d[6] == 2 ? join(by, m->world) : d[6] == 3 ? join(m->world, by) : by;
        return apply(dc, p);
    }
    case EMR_SETBRUSHORGEX: return SetBrushOrgEx(dc, d[0], d[1], 0);
    case EMR_SETBKMODE: return SetBkMode(dc, d[0]) != 0;
    case EMR_SETPOLYFILLMODE: return SetPolyFillMode(dc, d[0]) != 0;
    case EMR_SETROP2: return SetROP2(dc, d[0]) != 0;
    case EMR_SETSTRETCHBLTMODE: return SetStretchBltMode(dc, d[0]) != 0;
    case EMR_SETTEXTALIGN: return SetTextAlign(dc, (u32)d[0]) != 0xffffffffu;
    case EMR_SETTEXTCOLOR: return SetTextColor(dc, (u32)d[0]) != 0xffffffffu;
    case EMR_SETBKCOLOR: return SetBkColor(dc, (u32)d[0]) != 0xffffffffu;
    case EMR_MOVETOEX: return MoveToEx(dc, d[0], d[1], 0);
    case EMR_LINETO: return LineTo(dc, d[0], d[1]);
    case EMR_SETPIXELV: return SetPixel(dc, d[0], d[1], (u32)d[2]) != 0xffffffffu;
    case EMR_INTERSECTCLIPRECT: return IntersectClipRect(dc, d[0], d[1], d[2], d[3]) != 0;
    case EMR_EXCLUDECLIPRECT: return ExcludeClipRect(dc, d[0], d[1], d[2], d[3]) != 0;
    case EMR_EXTSELECTCLIPRGN: return clip_region(dc, p, r->data, words);
    case EMR_SAVEDC: {
        Mapping *copy = malloc(sizeof *copy);
        if (!copy) return fail_with(8);
        *copy = *m;
        if (!SaveDC(dc)) return free(copy), 0;
        m->below = copy;
        return 1;
    }
    case EMR_RESTOREDC: return restore(dc, p, d[0]);
    case EMR_SELECTOBJECT: {
        u32 i = (u32)d[0];
        Handle o = i & STOCK_OBJECT ? GetStockObject((int)(i & 0xff)) : i && i < p->count ? p->table[i] : 0;
        return o && SelectObject(dc, o);
    }
    case EMR_DELETEOBJECT: {
        u32 i = (u32)d[0];
        if (!i || i >= p->count || !p->table[i]) return 0;
        DeleteObject(p->table[i]);
        p->table[i] = 0;
        return 1;
    }
    case EMR_CREATEPEN: case EMR_CREATEBRUSHINDIRECT: case EMR_EXTCREATEFONTINDIRECTW: case EMR_EXTCREATEPEN:
    case EMR_CREATEDIBPATTERNBRUSHPT: case EMR_CREATEMONOBRUSH: {
        u32 i = (u32)d[0];
        if (!i || i >= p->count) return 0;
        if (p->table[i]) DeleteObject(p->table[i]);
        return (p->table[i] = make(r)) != 0;
    }
    // Shapes are stored with their last pixel, the functions exclude it.
    case EMR_RECTANGLE: return Rectangle(dc, d[0], d[1], d[2] + 1, d[3] + 1);
    case EMR_ELLIPSE: return Ellipse(dc, d[0], d[1], d[2] + 1, d[3] + 1);
    case EMR_ROUNDRECT: return RoundRect(dc, d[0], d[1], d[2] + 1, d[3] + 1, d[4], d[5]);
    case EMR_ARC: return Arc(dc, d[0], d[1], d[2] + 1, d[3] + 1, d[4], d[5], d[6], d[7]);
    case EMR_CHORD: return Chord(dc, d[0], d[1], d[2] + 1, d[3] + 1, d[4], d[5], d[6], d[7]);
    case EMR_PIE: return Pie(dc, d[0], d[1], d[2] + 1, d[3] + 1, d[4], d[5], d[6], d[7]);
    case EMR_BITBLT: case EMR_STRETCHBLT: case EMR_ALPHABLEND: return blit(dc, r);
    case EMR_STRETCHDIBITS: {
        const Dib *dib = dib_in(r, (u32)d[10], (u32)d[11], (u32)d[12], (u32)d[13]);
        return dib && StretchDIBits(dc, d[4], d[5], d[16], d[17], d[6], d[7], d[8], d[9], (const u8 *)r + d[12], dib, (u32)d[14], (u32)d[15]) > 0;
    }
    case EMR_EXTTEXTOUTA: return text(dc, r, 0);
    case EMR_EXTTEXTOUTW: return text(dc, r, 1);
    default:
        if ((r->type >= EMR_POLYBEZIER && r->type <= EMR_POLYPOLYGON) || (r->type >= EMR_POLYBEZIER16 && r->type <= EMR_POLYPOLYGON16)) return shape(dc, r);
        return fail_with(50);
    }
}
EXPORT int PlayEnhMetaFileRecord(Handle dc, Handle *table, const Record *r, u32 count) {
    (void)count;
    lock();
    Play *p = plays;
    while (p && p->table != table) p = p->next;
    unlock();
    return p && r ? run(dc, p, r) : fail_with(87);
}

typedef int (*Visit)(Handle, Handle *, const Record *, int, intptr_t);
EXPORT int EnumEnhMetaFile(Handle dc, Handle file, Visit visit, void *data, const Rect *to) {
    const Header *h = meta_find(file);
    if (!h || !visit || (dc && !to)) return fail_with(h ? 87 : 6);
    Play p = {.count = h->handles ? h->handles : 1, .base = {1, 0, 0, 1, 0, 0}};
    // A copy, because the caller may delete the file in between.
    u8 *copy = malloc(h->total);
    p.table = malloc(p.count * sizeof *p.table);
    if (!copy || !p.table) {
        if (copy) free(copy);
        if (p.table) free(p.table);
        return fail_with(8);
    }
    memcpy(copy, h, h->total);
    p.file = h = (const Header *)copy;
    memset(p.table, 0, p.count * sizeof *p.table);
    p.table[0] = file;
    p.now = (Mapping){.world = {1, 0, 0, 1, 0, 0}, .mode = 1, .window_ext = {1, 1}, .viewport_ext = {1, 1}};
    int level = 0, result = 1;
    if (dc) {
        Point r[2] = {{to->left, to->top}, {to->right, to->bottom}};
        float w = (float)(h->frame.right - h->frame.left) * (float)h->device.width / ((float)h->millimeters.width * 100);
        float t = (float)(h->frame.bottom - h->frame.top) * (float)h->device.height / ((float)h->millimeters.height * 100);
        LPtoDP(dc, r, 2);
        if (w > 0 && t > 0 && h->millimeters.width > 0 && h->millimeters.height > 0) {
            p.base.xx = (float)(r[1].x - r[0].x) / w;
            p.base.yy = (float)(r[1].y - r[0].y) / t;
            p.base.dx = (float)r[0].x - (float)h->frame.left * (float)h->device.width / ((float)h->millimeters.width * 100) * p.base.xx;
            p.base.dy = (float)r[0].y - (float)h->frame.top * (float)h->device.height / ((float)h->millimeters.height * 100) * p.base.yy;
        }
        level = SaveDC(dc);
        SetMapMode(dc, 1);
        SetWindowOrgEx(dc, 0, 0, 0);
        SetViewportOrgEx(dc, 0, 0, 0);
        SetGraphicsMode(dc, 2);
        SelectObject(dc, GetStockObject(0));
        SelectObject(dc, GetStockObject(7));
        SelectObject(dc, GetStockObject(13));
        SetTextAlign(dc, 0), SetTextColor(dc, 0), SetBkColor(dc, 0xffffff), SetBkMode(dc, 2), SetPolyFillMode(dc, 1), SetROP2(dc, 13);
        apply(dc, &p);
    }
    lock();
    p.next = plays;
    plays = &p;
    unlock();
    for (u32 at = 0; at < h->total && result;) {
        const Record *r = (const Record *)(copy + at);
        result = visit(dc, p.table, r, (int)p.count, (intptr_t)data);
        if (r->type == EMR_EOF) break;
        at += r->bytes;
    }
    lock();
    for (Play **at = &plays; *at; at = &(*at)->next) if (*at == &p) { *at = p.next; break; }
    unlock();
    if (level) RestoreDC(dc, level);
    while (p.now.below) {
        Mapping *m = p.now.below;
        p.now.below = m->below;
        free(m);
    }
    for (u32 i = 1; i < p.count; ++i) if (p.table[i]) DeleteObject(p.table[i]);
    free(p.table);
    free(copy);
    return result;
}
static int play(Handle dc, Handle *table, const Record *r, int count, intptr_t data) {
    // One record that does not work leaves the others alone, as on Windows.
    if (!PlayEnhMetaFileRecord(dc, table, r, (u32)count)) *(int *)data = 0;
    return 1;
}
EXPORT int PlayEnhMetaFile(Handle dc, Handle file, const Rect *to) {
    int all = 1;
    return dc && EnumEnhMetaFile(dc, file, play, &all, to) && all;
}
