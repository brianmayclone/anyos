// SPDX-License-Identifier: MIT
// PE32+: records of GDI+ in the comments of an enhanced metafile, and next to
// them, when a program asks for it, records of GDI for other readers.
#include "emfplus.h"

int GdiComment(uintptr_t dc, u32 bytes, const u8 *data);
void wxe_meta_extend(uintptr_t dc, const int box[4]);
uintptr_t CloseEnhMetaFile(uintptr_t dc);
u32 GetEnhMetaFileBits(uintptr_t file, u32 bytes, u8 *out);
int DeleteEnhMetaFile(uintptr_t file);
int PolyPolygon(uintptr_t dc, const PointI *p, const int *counts, int n);
int SetPolyFillMode(uintptr_t dc, int mode);
int SetStretchBltMode(uintptr_t dc, int mode);
int StretchDIBits(uintptr_t, int, int, int, int, int, int, int, int, const void *, const void *, u32, u32);
uintptr_t SelectObject(uintptr_t dc, uintptr_t object);
uintptr_t CreateSolidBrush(u32 color);
uintptr_t GetStockObject(int);
int DeleteObject(uintptr_t);
int ExtSelectClipRgn(uintptr_t dc, uintptr_t region, int mode);
int gp_region_handle(const Region *r, const Matrix *m, uintptr_t *out);

static int record(const Metafile *m, int type, u32 flags, const void *data, u32 bytes) {
    if (m->type == EMF_ONLY) return GP_OK;
    u32 padded = (bytes + 3) & ~3u;
    u8 *out = malloc(16 + (size_t)padded);
    if (!out) return GP_NO_MEMORY;
    u32 head[4] = {0x2b464d45, (u32)type | flags << 16, 12 + padded, padded}; // "EMF+"
    __builtin_memcpy(out, head, 16);
    if (bytes) __builtin_memcpy(out + 16, data, bytes);
    for (u32 i = bytes; i < padded; ++i) out[16 + i] = 0;
    int ok = GdiComment(m->dc, 16 + padded, out);
    free(out);
    return ok ? GP_OK : GP_NO_MEMORY;
}
int gp_meta_state(Graphics *g, int type, int flags, const void *data, u32 bytes) {
    return record(GP_META(g), type, (u32)flags, data, bytes);
}
// Equal objects stay under their number. Otherwise the one that has not been
// used for the longest time makes room. Takes over the blob.
static int object(Metafile *m, int kind, Blob *b, u32 *number) {
    u32 oldest = 0;
    blob_u32(b, (u32)kind); // kinds with the same bytes differ
    int status = b->failed ? GP_NO_MEMORY : GP_OK;
    for (u32 i = 0; i < PLUS_OBJECTS && !status; ++i) {
        if (m->kept[i].bytes == b->used && !__builtin_memcmp(m->kept[i].data, b->data, b->used)) {
            free(b->data);
            m->kept[i].used = ++m->clock;
            *number = i;
            return GP_OK;
        }
        if (m->kept[i].used < m->kept[oldest].used) oldest = i;
    }
    if (!status) status = record(m, PLUS_OBJECT, (u32)kind << 8 | oldest, b->data, b->used - 4);
    if (status) {
        if (b->data) free(b->data);
        return status;
    }
    if (m->kept[oldest].data) free(m->kept[oldest].data);
    m->kept[oldest].data = b->data;
    m->kept[oldest].bytes = b->used;
    m->kept[oldest].used = ++m->clock;
    *number = oldest;
    return GP_OK;
}
int gp_meta_world(Graphics *g) { return gp_meta_state(g, PLUS_SET_WORLD, 0, &g->state.world, 24); }
int gp_meta_page(Graphics *g) { return gp_meta_state(g, PLUS_PAGE, g->state.page_unit, &g->state.page_scale, 4); }
int gp_meta_clip(Graphics *g, const Region *region, int mode) {
    Blob b = {0};
    u32 number;
    gp_store_region(&b, region);
    int status = object(GP_META(g), OBJECT_REGION, &b, &number);
    return status ? status : gp_meta_state(g, PLUS_CLIP_REGION, mode << 8 | (int)number, NULL, 0);
}

static int rounded(float v) { return v < -1e8f ? -100000000 : v > 1e8f ? 100000000 : gp_round(v); }
static void cover(const Metafile *m, const Path *path, const Matrix *to, float around) {
    RectF r = gp_path_bounds(path, to);
    int box[4] = {(int)gp_floor(r.x - around), (int)gp_floor(r.y - around), -(int)gp_floor(-(r.x + r.w + around)), -(int)gp_floor(-(r.y + r.h + around))};
    if (r.x > -1e8f && r.y > -1e8f && r.x + r.w < 1e8f && r.y + r.h < 1e8f) wxe_meta_extend(m->dc, box);
}
static u32 main_color(const Brush *b) {
    if (b->kind == BRUSH_LINE && b->preset.count) return *(const u32 *)b->preset.values;
    if (b->kind == BRUSH_TEXTURE) return b->pixels[0];
    return b->kind == BRUSH_HATCH && !(b->argb >> 24) ? b->back : b->argb;
}
static int plain_clip(Graphics *g) {
    uintptr_t clip = 0;
    if (g->state.clip.kind == REGION_INFINITE) return ExtSelectClipRgn(GP_META(g)->dc, 0, 5), GP_OK;
    int status = gp_region_handle(&g->state.clip, NULL, &clip);
    if (!status) ExtSelectClipRgn(GP_META(g)->dc, clip, 5), DeleteObject(clip);
    return status;
}
// GDI has neither transparency nor gradients. It gets one opaque color.
static int plain_fill(Graphics *g, const Path *path, const Matrix *to, const Brush *brush) {
    uintptr_t dc = GP_META(g)->dc;
    u32 c = main_color(brush);
    Path flat;
    if (c >> 24 < 32) return GP_OK;
    int status = gp_path_flatten(path, to, .25f, &flat), figures = 0, n = 0;
    PointI *p = status ? NULL : malloc(((size_t)flat.count + 1) * 12);
    int *counts = p ? (int *)(p + flat.count + 1) : NULL;
    for (int i = 0; p && i < flat.count; ++i) {
        if ((flat.types[i] & PT_KIND) == PT_START) {
            if (figures && counts[figures - 1] < 3) n -= counts[--figures];
            counts[figures++] = 0;
        }
        p[n++] = (PointI){rounded(flat.points[i].x), rounded(flat.points[i].y)};
        if (figures) ++counts[figures - 1];
    }
    if (figures && counts[figures - 1] < 3) --figures;
    if (figures && !(status = plain_clip(g))) {
        uintptr_t solid = CreateSolidBrush((c & 0xff) << 16 | (c & 0xff00) | (c >> 16 & 0xff));
        uintptr_t old = SelectObject(dc, solid), pen = SelectObject(dc, GetStockObject(8));
        SetPolyFillMode(dc, flat.fill == FILL_WINDING ? 2 : 1);
        if (!PolyPolygon(dc, p, counts, figures)) status = GP_FAILURE;
        SelectObject(dc, old), SelectObject(dc, pen);
        DeleteObject(solid);
    }
    if (p) free(p);
    else if (!status) status = GP_NO_MEMORY;
    gp_path_free(&flat);
    return status;
}
int gp_meta_fill(Graphics *g, const Path *path, const Brush *brush) {
    Metafile *m = GP_META(g);
    Matrix to = gp_to_device(g);
    Blob b = {0};
    u32 shape, value = brush->argb;
    int solid = brush->kind == BRUSH_SOLID;
    if (!path->count) return GP_OK;
    gp_store_path(&b, path);
    int status = object(m, OBJECT_PATH, &b, &shape);
    if (!status && !solid) {
        b = (Blob){0};
        gp_store_brush(&b, brush);
        status = object(m, OBJECT_BRUSH, &b, &value);
    }
    if (!status) status = record(m, PLUS_FILL_PATH, shape | (solid ? PLUS_SOLID : 0), &value, 4);
    cover(m, path, &to, 0);
    return status || m->type == EMF_PLUS_ONLY ? status : plain_fill(g, path, &to, brush);
}
int gp_meta_draw(Graphics *g, const Path *path, const Pen *pen) {
    Metafile *m = GP_META(g);
    Matrix to = gp_to_device(g);
    Blob b = {0};
    u32 shape, tool;
    if (!path->count) return GP_OK;
    float unit = gp_unit_scale(g, pen->unit), width = pen->width * (pen->unit ? unit : gp_scale_of(&to));
    gp_store_path(&b, path);
    int status = object(m, OBJECT_PATH, &b, &shape);
    b = (Blob){0};
    if (!status) gp_store_pen(&b, pen), status = object(m, OBJECT_PEN, &b, &tool);
    if (!status) status = record(m, PLUS_DRAW_PATH, shape, &tool, 4);
    cover(m, path, &to, width / 2);
    if (status || m->type == EMF_PLUS_ONLY) return status;
    Path outline;
    Matrix same = gp_identity();
    status = gp_pen_outline(pen, path, &to, unit, .25f, &outline);
    if (!status) status = plain_fill(g, &outline, &same, pen->brush);
    gp_path_free(&outline);
    return status;
}
static int plain_image(Graphics *g, const Bitmap *s, const PointF *to, RectF from, const Matrix *place) {
    uintptr_t dc = GP_META(g)->dc;
    if (s->meta || !s->pixels) return GP_OK;
    PointF a = gp_apply(place, to[0]), b = gp_apply(place, (PointF){to[1].x + to[2].x - to[0].x, to[1].y + to[2].y - to[0].y});
    int w = (int)from.w, h = (int)from.h, x = (int)from.x, y = (int)from.y;
    if (x < 0 || y < 0 || w <= 0 || h <= 0 || x > s->width - w || y > s->height - h) return GP_OK;
    int status = plain_clip(g);
    u32 *rows = status ? NULL : malloc((size_t)w * (size_t)h * 4), head[10] = {40, (u32)w, (u32)-h, 0x200001};
    if (!rows) return status ? status : GP_NO_MEMORY;
    for (int j = 0; j < h; ++j) // over white, as there is no transparency
        for (int i = 0; i < w; ++i) {
            u32 c = s->pixels[(ptrdiff_t)(y + j) * s->pitch + x + i];
            rows[(size_t)j * (size_t)w + (size_t)i] = gp_over(c | (s->rgb ? 0xff000000u : 0), 0xffffffffu, 0) & 0xffffff;
        }
    int l = rounded(a.x), t = rounded(a.y);
    SetStretchBltMode(dc, 3);
    StretchDIBits(dc, l, t, rounded(b.x) - l, rounded(b.y) - t, 0, 0, w, h, rows, head, 0, 0xcc0020);
    free(rows);
    return GP_OK;
}
int gp_meta_image(Graphics *g, const Bitmap *image, const PointF *to, RectF from, const ImageAttributes *a) {
    Metafile *m = GP_META(g);
    Matrix place = gp_to_device(g);
    Blob b = {0};
    u32 number, attributes = 0xffffffffu;
    if (image->meta ? !image->meta->file : !image->pixels) return GP_INVALID;
    gp_store_image(&b, image, gp_adjustment(a));
    int status = object(m, OBJECT_IMAGE, &b, &number);
    if (!status && a && a->wrap != WRAP_CLAMP) {
        b = (Blob){0};
        u32 values[6] = {PLUS_VERSION, 0, (u32)a->wrap, a->outside, (u32)a->clamp, 0};
        blob_bytes(&b, values, 24);
        status = object(m, OBJECT_ATTRIBUTES, &b, &attributes);
    }
    b = (Blob){0};
    blob_u32(&b, attributes), blob_u32(&b, 2); // the source is in pixels
    blob_bytes(&b, &from, 16);
    blob_u32(&b, 3), blob_bytes(&b, to, 24);
    if (!status) status = b.failed ? GP_NO_MEMORY : record(m, PLUS_DRAW_IMAGE_POINTS, number, b.data, b.used);
    if (b.data) free(b.data);
    Path box;
    gp_path_init(&box, FILL_ALTERNATE);
    PointF corners[4] = {to[0], to[1], {to[1].x + to[2].x - to[0].x, to[1].y + to[2].y - to[0].y}, to[2]};
    if (!gp_path_closed(&box, corners, 4, PT_LINE)) cover(m, &box, &place, 0);
    gp_path_free(&box);
    return status || m->type == EMF_PLUS_ONLY ? status : plain_image(g, image, to, from, &place);
}

int gp_meta_begin(Metafile *m) {
    u32 data[4] = {PLUS_VERSION, 1, (u32)m->dpi_x, (u32)m->dpi_y};
    return record(m, PLUS_HEADER, m->type == EMF_PLUS_DUAL, data, 16);
}
int gp_meta_finish(Graphics *g) {
    Metafile *m = GP_META(g);
    int status = record(m, PLUS_END, 0, NULL, 0);
    m->file = CloseEnhMetaFile(m->dc);
    m->dc = 0;
    for (int i = 0; i < PLUS_OBJECTS; ++i) if (m->kept[i].data) free(m->kept[i].data), m->kept[i].data = NULL, m->kept[i].bytes = 0;
    if (!m->file) return status ? status : GP_NO_MEMORY;
    if (m->stream) {
        u32 bytes = GetEnhMetaFileBits(m->file, 0, 0), wrote = 0;
        u8 *data = malloc(bytes);
        const uintptr_t *vt = *(const uintptr_t **)m->stream;
        if (!data || !GetEnhMetaFileBits(m->file, bytes, data) ||
            ((int (*)(void *, const void *, u32, u32 *))vt[4])(m->stream, data, bytes, &wrote) < 0 || wrote != bytes)
            status = GP_FAILURE;
        if (data) free(data);
        ((u32 (*)(void *))vt[2])(m->stream);
        m->stream = NULL;
    }
    return status;
}
void gp_meta_free(Metafile *m) {
    if (m->dc) {
        uintptr_t left = CloseEnhMetaFile(m->dc);
        if (left) DeleteEnhMetaFile(left);
    }
    if (m->file) DeleteEnhMetaFile(m->file);
    if (m->stream) ((u32 (*)(void *))(*(const uintptr_t **)m->stream)[2])(m->stream);
    for (int i = 0; i < PLUS_OBJECTS; ++i) if (m->kept[i].data) free(m->kept[i].data);
    free(m);
}
