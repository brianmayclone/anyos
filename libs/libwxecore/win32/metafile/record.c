// SPDX-License-Identifier: MIT
// PE32+: what a device context of a metafile writes instead of drawing.
#include "metafile.h"

void *memcpy(void *, const void *, size_t);
int GetDIBits(Handle, Handle, u32, u32, void *, void *, u32);
int GetTextExtentPoint32W(Handle, const u16 *, int, Point *);
int GetGraphicsMode(Handle);
int GetTextAlign(Handle);
u32 GetBkColor(Handle);
u32 GetDCBrushColor(Handle);
u32 GetDCPenColor(Handle);
u32 GetRegionData(Handle, u32, void *);
int wxe_brush_hatch(Handle brush); // -1 for any other brush

typedef struct { u32 size; int width, height; u16 planes, bits; u32 compression, bytes; int unused[4]; } Dib;

static int open_count; // recorders in the list below
static Recorder *open_list;
static volatile int open_lock;
static void lock(void) { while (__atomic_exchange_n(&open_lock, 1, __ATOMIC_ACQUIRE)) __builtin_ia32_pause(); }
static void unlock(void) { __atomic_store_n(&open_lock, 0, __ATOMIC_RELEASE); }

static int new_object(Recorder *m, Handle object) {
    if (!m->object_count) m->object_count = 1;
    for (u32 i = 1; i < m->object_count; ++i) if (!m->objects[i]) return m->objects[i] = object, (int)i;
    if (m->object_count >= m->object_room) {
        u32 room = 2 * m->object_room + 16;
        Handle *objects = room <= 0xffff ? malloc(room * sizeof *objects) : 0;
        if (!objects) return m->failed = 1, 0;
        if (m->objects) memcpy(objects, m->objects, m->object_count * sizeof *objects), free(m->objects);
        else objects[0] = 0;
        m->objects = objects;
        m->object_room = room;
    }
    if (m->object_count == 1) { // the first one: deletions have to be told from now on
        lock();
        m->next = open_list;
        open_list = m;
        ++open_count;
        unlock();
    }
    m->objects[m->object_count] = object;
    return (int)m->object_count++;
}
void meta_unlist(Recorder *m) {
    lock();
    for (Recorder **at = &open_list; *at; at = &(*at)->next) if (*at == m) { *at = m->next, --open_count; break; }
    unlock();
}
void wxe_meta_forget(Handle object) {
    if (!__atomic_load_n(&open_count, __ATOMIC_ACQUIRE)) return;
    lock();
    for (Recorder *m = open_list; m; m = m->next)
        for (u32 i = 1; i < m->object_count; ++i) {
            if (m->objects[i] != object) continue;
            u32 *r = meta_add(m, EMR_DELETEOBJECT, 4);
            if (r) *r = i;
            m->objects[i] = 0;
        }
    unlock();
}

int wxe_meta_state(Recorder *m, u32 type, const void *data, u32 bytes) {
    void *r = meta_add(m, type, bytes);
    if (r && bytes) memcpy(r, data, bytes);
    return r != 0;
}
void meta_cover(Recorder *m, Handle dc, const int *box) {
    Point p[2] = {{box[0], box[1]}, {box[2], box[3]}};
    if (!LPtoDP(dc, p, 2)) return;
    for (int i = 0; i < 2; ++i) {
        int x = p[i].x, y = p[i].y;
        if (!m->drawn) m->bounds = (Rect){x, y, x + 1, y + 1}, m->drawn = 1;
        if (x < m->bounds.left) m->bounds.left = x;
        if (y < m->bounds.top) m->bounds.top = y;
        if (x > m->bounds.right) m->bounds.right = x;
        if (y > m->bounds.bottom) m->bounds.bottom = y;
    }
}
void wxe_meta_extend(Handle dc, const int box[4]) { // in pixels
    Recorder *m = wxe_dc_recorder(dc);
    if (!m || box[0] >= box[2] || box[1] >= box[3]) return;
    Rect r = {box[0], box[1], box[2], box[3]};
    if (m->drawn) {
        if (m->bounds.left < r.left) r.left = m->bounds.left;
        if (m->bounds.top < r.top) r.top = m->bounds.top;
        if (m->bounds.right > r.right) r.right = m->bounds.right;
        if (m->bounds.bottom > r.bottom) r.bottom = m->bounds.bottom;
    }
    m->bounds = r, m->drawn = 1;
}
static void device_box(Handle dc, const int *box, Rect *out) {
    *out = (Rect){box[0], box[1], box[2], box[3]};
    LPtoDP(dc, (Point *)out, 2);
    --out->right, --out->bottom;
}
int wxe_meta_shape(Recorder *m, Handle dc, u32 type, const int *values, u32 count, const int *box) {
    meta_cover(m, dc, box);
    return wxe_meta_state(m, type, values, 4 * count);
}
static void box_of(const int *p, int count, int box[4]) {
    box[0] = box[2] = p[0], box[1] = box[3] = p[1];
    for (int i = 1; i < count; ++i) {
        if (p[2 * i] < box[0]) box[0] = p[2 * i];
        if (p[2 * i] > box[2]) box[2] = p[2 * i];
        if (p[2 * i + 1] < box[1]) box[1] = p[2 * i + 1];
        if (p[2 * i + 1] > box[3]) box[3] = p[2 * i + 1];
    }
    ++box[2], ++box[3];
}
int wxe_meta_polyline(Recorder *m, Handle dc, const int *points, int count) {
    if (!points || count < 2 || count > 1 << 20) return fail_with(87);
    int box[4];
    box_of(points, count, box);
    meta_cover(m, dc, box);
    u32 *r = meta_add(m, EMR_POLYLINE, 20 + 8 * (u32)count);
    if (!r) return 0;
    device_box(dc, box, (Rect *)r);
    r[4] = (u32)count;
    memcpy(r + 5, points, 8 * (size_t)count);
    return 1;
}
int wxe_meta_polygons(Recorder *m, Handle dc, const int *points, const int *counts, int polygons) {
    u32 total = 0;
    if (!points || !counts || polygons < 1 || polygons > 1 << 20) return fail_with(87);
    for (int i = 0; i < polygons; ++i) {
        if (counts[i] < 2 || counts[i] > 1 << 20 || (total += (u32)counts[i]) > 1 << 20) return fail_with(87);
    }
    int box[4], many = polygons > 1;
    box_of(points, (int)total, box);
    meta_cover(m, dc, box);
    u32 *r = meta_add(m, many ? EMR_POLYPOLYGON : EMR_POLYGON, 20 + (many ? 4 + 4 * (u32)polygons : 0) + 8 * total);
    if (!r) return 0;
    device_box(dc, box, (Rect *)r);
    r += 4;
    if (many) *r++ = (u32)polygons;
    *r++ = total;
    if (many) memcpy(r, counts, 4 * (size_t)polygons), r += polygons;
    memcpy(r, points, 8 * (size_t)total);
    return 1;
}

int wxe_meta_text(Recorder *m, Handle dc, int x, int y, u32 flags, const int *rect, const u16 *text, u32 count, const int *advances) {
    enum { OPAQUE = 2, CLIPPED = 4, PDY = 0x2000, FIXED = 17 };
    u32 pairs = flags & PDY && advances ? 2 : 1, chars = 2 * count, padded = (chars + 3) & ~3u;
    if ((flags & (OPAQUE | CLIPPED) && !rect) || (count && !text) || count > 1 << 20) return fail_with(87);
    Point extent = {0, 0}, at = {x, y};
    u32 align = (u32)GetTextAlign(dc);
    if (count && !GetTextExtentPoint32W(dc, text, (int)count, &extent)) return 0;
    u32 *r = meta_add(m, EMR_EXTTEXTOUTW, 4 * FIXED + padded + 4 * pairs * count);
    if (!r) return 0;
    // Bounds, the graphics mode, 0.01 mm for each pixel, then the text itself
    r[4] = (u32)GetGraphicsMode(dc);
    float scale[2] = {(float)m->millimeters.width * 100 / (float)m->device.width, (float)m->millimeters.height * 100 / (float)m->device.height};
    memcpy(r + 5, scale, 8);
    r[7] = (u32)x, r[8] = (u32)y, r[9] = count;
    r[10] = 8 + 4 * FIXED;
    r[11] = flags;
    if (rect) memcpy(r + 12, rect, 16);
    else r[14] = r[15] = 0xffffffffu;
    r[16] = r[10] + padded;
    if (chars) memcpy(r + FIXED, text, chars);
    int *step = (int *)(r + FIXED + padded / 4), width = 0;
    if (advances) memcpy(step, advances, 4 * (size_t)pairs * count);
    // Readers rely on advances. Long runs are measured in parts.
    else for (u32 i = 0, start = 0, before = 0; i < count; ++i) {
        Point p;
        if (i - start == 256) start = i, before = 0;
        if (!GetTextExtentPoint32W(dc, text + start, (int)(i + 1 - start), &p)) p.x = (int)before;
        step[i] = p.x - (int)before;
        before = (u32)p.x;
    }
    for (u32 i = 0; i < count; ++i) width += step[pairs * i];
    if (align & 1) GetCurrentPositionEx(dc, &at);
    if ((align & 6) == 6) at.x -= width / 2;
    else if (align & 2) at.x -= width;
    if ((align & 24) == 24) at.y -= extent.y * 4 / 5;
    else if (align & 8) at.y -= extent.y;
    int box[4] = {at.x, at.y, at.x + width, at.y + extent.y};
    if (count) meta_cover(m, dc, box);
    if (rect && flags & OPAQUE) meta_cover(m, dc, rect);
    device_box(dc, count || !rect ? box : rect, (Rect *)r);
    return 1;
}

static u32 colors_of(const Dib *h) {
    if (h->size < 40) return 0;
    u32 used = (u32)h->unused[2], most = h->bits <= 8 ? 1u << h->bits : 0;
    if (h->bits <= 8) return 4 * (used && used < most ? used : most);
    return h->compression == 3 && h->size == 40 ? 12 : 0;
}
static u32 row_bytes(int width, u32 bits) { return ((u32)width * bits + 31) / 32 * 4; }

int wxe_meta_dib(Recorder *m, Handle dc, const int to[4], const int from[4], const void *bits, const void *header, u32 usage, u32 op) {
    const Dib *h = header;
    int box[4] = {to[0], to[1], to[0] + to[2], to[1] + to[3]};
    u32 info = 0, data = 0;
    if (bits && h) {
        if (h->size < 40 || h->width <= 0 || h->width > 32767 || !h->height || h->height > 32767 || h->height < -32767 || h->bits > 32) return fail_with(87);
        info = h->size + (usage ? colors_of(h) / 2 : colors_of(h));
        data = h->compression && h->compression != 3 ? h->bytes : row_bytes(h->width, h->bits) * (u32)(h->height < 0 ? -h->height : h->height);
    }
    meta_cover(m, dc, box);
    u32 *r = meta_add(m, EMR_STRETCHDIBITS, 72 + ((info + 3) & ~3u) + data);
    if (!r) return 0;
    u32 at = 80;
    device_box(dc, box, (Rect *)r);
    u32 values[14] = {(u32)to[0], (u32)to[1], (u32)from[0], (u32)from[1], (u32)from[2], (u32)from[3], info ? at : 0, info,
                      data ? at + ((info + 3) & ~3u) : 0, data, usage, op, (u32)to[2], (u32)to[3]};
    memcpy(r + 4, values, sizeof values);
    if (info) memcpy((u8 *)r - 8 + at, h, info);
    if (data) memcpy((u8 *)r - 8 + values[8], bits, data);
    return from[3] > 0 ? from[3] : -from[3];
}

// Only the pixels that are used go into the file, as 32-bit rows.
int wxe_meta_blit(Recorder *m, Handle dc, int blend, const int to[4], Handle source, const int from[4], u32 op) {
    int box[4] = {to[0], to[1], to[0] + to[2], to[1] + to[3]}, w = 0, h = 0, height = 0, first = 0, x = 0, y = 0;
    Handle bitmap = 0;
    Dib all = {40, 0, 0, 1, 32, 0, 0, {0}};
    if (source) {
        struct { int type, width, height, stride; u16 planes, depth; void *bits; } about;
        Point p[2] = {{from[0], from[1]}, {from[0] + from[2], from[1] + from[3]}};
        bitmap = GetCurrentObject(source, 7);
        if (!bitmap || GetObjectW(bitmap, sizeof about, &about) < (int)sizeof about || !LPtoDP(source, p, 2)) return fail_with(6);
        if (p[0].x >= p[1].x || p[0].y >= p[1].y) return fail_with(50); // mirrored
        x = p[0].x < 0 ? 0 : p[0].x, y = p[0].y < 0 ? 0 : p[0].y;
        w = (p[1].x < about.width ? p[1].x : about.width) - x, h = (p[1].y < about.height ? p[1].y : about.height) - y;
        if (w <= 0 || h <= 0) return 1;
        all.width = about.width, all.height = height = about.height;
        first = height - y - h; // rows count from the bottom
    }
    u32 fixed = blend || (source && (to[2] != from[2] || to[3] != from[3])) ? 100 : 92, info = source ? 40 : 0, data = 4 * (u32)w * (u32)h;
    u32 *rows = 0;
    if (source) {
        rows = malloc(4 * (size_t)all.width * (size_t)h);
        if (!rows) return fail_with(8);
        if (GetDIBits(source, bitmap, (u32)first, (u32)h, rows, &all, 0) != h) return free(rows), fail_with(87);
    }
    meta_cover(m, dc, box);
    u32 *r = meta_add(m, blend ? EMR_ALPHABLEND : fixed == 100 ? EMR_STRETCHBLT : EMR_BITBLT, fixed + info + data);
    if (r) {
        device_box(dc, box, (Rect *)r);
        float unit = 1;
        r[4] = (u32)to[0], r[5] = (u32)to[1], r[6] = (u32)to[2], r[7] = (u32)to[3], r[8] = op;
        memcpy(r + 11, &unit, 4), memcpy(r + 14, &unit, 4); // the transformation of the source
        r[17] = source ? GetBkColor(source) : 0;
        if (source) {
            Dib part = {40, w, h, 1, 32, 0, data, {0}};
            r[19] = 8 + fixed, r[20] = info, r[21] = 8 + fixed + info, r[22] = data;
            if (fixed == 100) r[23] = (u32)w, r[24] = (u32)h;
            memcpy((u8 *)r + fixed, &part, 40);
            for (int i = 0; i < h; ++i) memcpy((u8 *)r + fixed + 40 + 4 * (size_t)w * (size_t)i, rows + (size_t)all.width * (size_t)i + x, 4 * (size_t)w);
        }
    }
    if (rows) free(rows);
    return r != 0;
}
int wxe_meta_fill(Recorder *m, Handle dc, const int *rect, Handle brush) {
    Handle old = brush ? SelectObject(dc, brush) : 0;
    int to[4] = {rect[0], rect[1], rect[2] - rect[0], rect[3] - rect[1]}, ok = wxe_meta_blit(m, dc, 0, to, 0, to, brush ? 0xf00021 : 0x550009);
    if (old) SelectObject(dc, old);
    return ok;
}

static u32 pattern(Recorder *m, Handle dc, Handle bitmap, u32 number) {
    struct { int type, width, height, stride; u16 planes, depth; void *bits; } about;
    if (GetObjectW(bitmap, sizeof about, &about) < (int)sizeof about || about.width <= 0 || about.height <= 0) return 0;
    Dib h = {40, about.width, about.height, 1, 32, 0, 4 * (u32)about.width * (u32)about.height, {0}};
    u32 *r = meta_add(m, EMR_CREATEDIBPATTERNBRUSHPT, 24 + 40 + h.bytes);
    if (!r) return 0;
    r[0] = number, r[2] = 32, r[3] = 40, r[4] = 72, r[5] = h.bytes;
    memcpy(r + 6, &h, 40);
    return GetDIBits(dc, bitmap, 0, (u32)h.height, r + 16, &h, 0) == h.height;
}
// Writes the object at its first use and returns its number in the file.
static u32 number_of(Recorder *m, Handle dc, Handle object, u32 kind) {
    for (int i = 0; i < 20; ++i) if (i != 9 && i != 18 && i != 19 && GetStockObject(i) == object) return STOCK_OBJECT | (u32)i;
    int temporary = object == GetStockObject(18) || object == GetStockObject(19); // Their color belongs to the context.
    if (!temporary) for (u32 i = 1; i < m->object_count; ++i) if (m->objects[i] == object) return i;
    u32 number = (u32)new_object(m, object), *r = 0;
    if (!number) return 0;
    if (kind == 1) {
        struct { u32 style; int x, y; u32 color; } pen = {0};
        GetObjectW(object, sizeof pen, &pen);
        if (temporary) pen.color = GetDCPenColor(dc);
        if ((r = meta_add(m, EMR_CREATEPEN, 20))) r[0] = number, memcpy(r + 1, &pen, 16);
    } else if (kind == 2) {
        struct { u32 style, color; Handle hatch; } brush = {0};
        int hatch = wxe_brush_hatch(object);
        GetObjectW(object, sizeof brush, &brush);
        if (temporary) brush.color = GetDCBrushColor(dc);
        if (hatch >= 0) brush.style = 2;
        if (brush.style == 3 && pattern(m, dc, brush.hatch, number)) return number;
        if (brush.style == 3) brush.style = 0;
        if ((r = meta_add(m, EMR_CREATEBRUSHINDIRECT, 16))) r[0] = number, r[1] = brush.style, r[2] = brush.color, r[3] = hatch >= 0 ? (u32)hatch : 0;
    } else {
        if ((r = meta_add(m, EMR_EXTCREATEFONTINDIRECTW, 4 + 320))) r[0] = number, GetObjectW(object, 92, r + 1);
    }
    return r ? number : 0;
}
int wxe_meta_select(Recorder *m, Handle dc, Handle object) {
    u32 kind = object == GetCurrentObject(dc, 1) ? 1 : object == GetCurrentObject(dc, 2) ? 2 : object == GetCurrentObject(dc, 6) ? 6 : 0;
    if (!kind) return 0;
    u32 number = number_of(m, dc, object, kind);
    return number ? wxe_meta_state(m, EMR_SELECTOBJECT, &number, 4) : 0;
}
int wxe_meta_region(Recorder *m, Handle region, int mode) {
    u32 bytes = region ? GetRegionData(region, 0, 0) : 0, *r;
    if (region && !bytes) return 0;
    if (!(r = meta_add(m, EMR_EXTSELECTCLIPRGN, 8 + bytes))) return 0;
    r[0] = bytes, r[1] = (u32)mode;
    return !bytes || GetRegionData(region, bytes, r + 2) == bytes;
}

EXPORT int GdiComment(Handle dc, u32 bytes, const u8 *data) {
    Recorder *m = wxe_dc_recorder(dc);
    if (!m || (bytes && !data) || bytes > 0x1fffffff) return fail_with(m ? 87 : 6);
    u32 *r = meta_add(m, EMR_GDICOMMENT, 4 + bytes);
    if (!r) return 0;
    *r = bytes;
    if (bytes) memcpy(r + 1, data, bytes);
    return 1;
}
