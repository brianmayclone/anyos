// SPDX-License-Identifier: MIT
// PE32+: metafiles as images. They are created for recording or from the
// bytes of a file, tell about themselves, and hand out their records.
#include "emfplus.h"

typedef struct { int left, top, right, bottom; } Rect;
typedef struct {
    u32 type, bytes;
    Rect bounds, frame;
    u32 signature, version, total, records;
    u16 handles, reserved;
    u32 title, title_at, palette;
    int width, height, mm_width, mm_height;
} EmfHeader;
_Static_assert(sizeof(EmfHeader) == 88, "ENHMETAHEADER3");
typedef struct {
    int type;
    u32 size, version, flags;
    float dpi_x, dpi_y;
    int x, y, w, h;
    EmfHeader emf;
    int plus_size, logical_x, logical_y;
} MetafileHeader;
_Static_assert(sizeof(MetafileHeader) == 140, "MetafileHeader");
typedef struct { u32 type, bytes; u32 data[]; } EmfRecord;

uintptr_t CreateEnhMetaFileW(uintptr_t dc, const u16 *name, const Rect *frame, const u16 *title);
uintptr_t SetEnhMetaFileBits(u32 bytes, const u8 *data);
uintptr_t CopyEnhMetaFileW(uintptr_t file, const u16 *name);
uintptr_t GetEnhMetaFileW(const u16 *name);
u32 GetEnhMetaFileBits(uintptr_t file, u32 bytes, u8 *out);
u32 GetEnhMetaFileHeader(uintptr_t file, u32 bytes, void *out);
int GetDeviceCaps(uintptr_t dc, int cap);
int wxe_read_image(void *, u8 **, u32 *);
int gp_meta_begin(Metafile *m);

static int new_image(Bitmap **out) {
    if (!out) return GP_INVALID;
    *out = NULL;
    if (!gdip_active()) return UNINITIALIZED;
    Bitmap *b = malloc(sizeof *b);
    Metafile *m = b ? malloc(sizeof *m) : NULL;
    if (!m) {
        if (b) free(b);
        return GP_NO_MEMORY;
    }
    *m = (Metafile){.dpi_x = 96, .dpi_y = 96};
    *b = (Bitmap){.width = 1, .height = 1, .pitch = 1, .meta = m};
    *out = b;
    return GP_OK;
}
static void drop(Bitmap **b) {
    gp_meta_free((*b)->meta);
    free(*b);
    *b = NULL;
}
static int extent(int hundredths, int pixels, int mm) {
    long long v = mm > 0 ? ((long long)hundredths * pixels + mm * 50) / (mm * 100) : 0;
    return v < 1 ? 1 : v > 1 << 24 ? 1 << 24 : (int)v;
}
static void size_from(Bitmap *b) {
    EmfHeader h;
    if (!GetEnhMetaFileHeader(b->meta->file, sizeof h, &h)) return;
    b->width = extent(h.frame.right - h.frame.left, h.width, h.mm_width);
    b->height = extent(h.frame.bottom - h.frame.top, h.height, h.mm_height);
}
int gp_meta_size(const Bitmap *b, float *w, float *h) {
    EmfHeader e;
    if (!b->meta->file || !GetEnhMetaFileHeader(b->meta->file, sizeof e, &e)) return GP_INVALID;
    *w = (float)(e.frame.right - e.frame.left), *h = (float)(e.frame.bottom - e.frame.top);
    return GP_OK;
}

static int start(uintptr_t dc, int type, const RectF *frame, int unit, const u16 *name, void *stream, const u16 *title, Bitmap **out) {
    if (!out || !dc || type < EMF_ONLY || type > EMF_PLUS_DUAL || (frame && (unit < 2 || unit > 7))) return GP_INVALID;
    int width = GetDeviceCaps(dc, 8), height = GetDeviceCaps(dc, 10), mm_width = GetDeviceCaps(dc, 4), mm_height = GetDeviceCaps(dc, 6);
    int dpi_x = GetDeviceCaps(dc, 88), dpi_y = GetDeviceCaps(dc, 90);
    if (width <= 0 || height <= 0 || mm_width <= 0 || mm_height <= 0) return GP_INVALID;
    static const float per_unit[] = {0, 0, 0, 2540 / 72.f, 2540, 2540 / 300.f, 100, 1}; // 0.01 mm
    float x = unit == 2 ? (float)mm_width * 100 / (float)width : per_unit[unit & 7], y = unit == 2 ? (float)mm_height * 100 / (float)height : x;
    Rect box = {0, 0, 0, 0};
    if (frame) box = (Rect){gp_round(frame->x * x), gp_round(frame->y * y), gp_round((frame->x + frame->w) * x), gp_round((frame->y + frame->h) * y)};
    if (frame && (box.right <= box.left || box.bottom <= box.top)) return GP_INVALID;
    int status = new_image(out);
    if (status) return status;
    Bitmap *b = *out;
    Metafile *m = b->meta;
    m->type = type;
    if (dpi_x > 0 && dpi_y > 0) m->dpi_x = (float)dpi_x, m->dpi_y = (float)dpi_y;
    // Until the end the frame, or the whole device, is the size.
    b->width = frame ? extent(box.right - box.left, width, mm_width) : width;
    b->height = frame ? extent(box.bottom - box.top, height, mm_height) : height;
    m->dc = CreateEnhMetaFileW(dc, name, frame ? &box : NULL, title);
    status = m->dc ? gp_meta_begin(m) : GP_NO_MEMORY;
    if (status) {
        drop(out);
        return status;
    }
    m->ready = 1;
    if (stream) {
        ((u32 (*)(void *))(*(const uintptr_t **)stream)[1])(stream);
        m->stream = stream;
    }
    return GP_OK;
}
static const RectF *floats(const int *r, RectF *out) {
    if (!r) return NULL;
    *out = (RectF){(float)r[0], (float)r[1], (float)r[2], (float)r[3]};
    return out;
}
int WIN(GdipRecordMetafile, 24)
GdipRecordMetafile(uintptr_t dc, int type, const RectF *frame, int unit, const u16 *title, Bitmap **out) {
    return start(dc, type, frame, unit, NULL, NULL, title, out);
}
int WIN(GdipRecordMetafileI, 24)
GdipRecordMetafileI(uintptr_t dc, int type, const int *frame, int unit, const u16 *title, Bitmap **out) {
    RectF r;
    return start(dc, type, floats(frame, &r), unit, NULL, NULL, title, out);
}
int WIN(GdipRecordMetafileFileName, 28)
GdipRecordMetafileFileName(const u16 *name, uintptr_t dc, int type, const RectF *frame, int unit, const u16 *title, Bitmap **out) {
    return name ? start(dc, type, frame, unit, name, NULL, title, out) : GP_INVALID;
}
int WIN(GdipRecordMetafileFileNameI, 28)
GdipRecordMetafileFileNameI(const u16 *name, uintptr_t dc, int type, const int *frame, int unit, const u16 *title, Bitmap **out) {
    RectF r;
    return GdipRecordMetafileFileName(name, dc, type, floats(frame, &r), unit, title, out);
}
int WIN(GdipRecordMetafileStream, 28)
GdipRecordMetafileStream(void *stream, uintptr_t dc, int type, const RectF *frame, int unit, const u16 *title, Bitmap **out) {
    return stream ? start(dc, type, frame, unit, NULL, stream, title, out) : GP_INVALID;
}
int WIN(GdipRecordMetafileStreamI, 28)
GdipRecordMetafileStreamI(void *stream, uintptr_t dc, int type, const int *frame, int unit, const u16 *title, Bitmap **out) {
    RectF r;
    return GdipRecordMetafileStream(stream, dc, type, floats(frame, &r), unit, title, out);
}

// Takes over the file.
static int from_file(uintptr_t file, Bitmap **out) {
    if (!file) return GP_INVALID;
    int status = new_image(out);
    if (status) return status;
    (*out)->meta->file = file;
    size_from(*out);
    return GP_OK;
}
int WIN(GdipCreateMetafileFromEmf, 12) GdipCreateMetafileFromEmf(uintptr_t file, int owns, Bitmap **out) {
    if (!file || !out) return GP_INVALID;
    return from_file(owns ? file : CopyEnhMetaFileW(file, NULL), out);
}
int WIN(GdipCreateMetafileFromFile, 8) GdipCreateMetafileFromFile(const u16 *name, Bitmap **out) {
    return name && out ? from_file(GetEnhMetaFileW(name), out) : GP_INVALID;
}
int WIN(GdipCreateMetafileFromStream, 8) GdipCreateMetafileFromStream(void *stream, Bitmap **out) {
    u8 *data = NULL;
    u32 bytes = 0;
    if (!stream || !out) return GP_INVALID;
    int status = wxe_read_image(stream, &data, &bytes);
    if (status) return status;
    uintptr_t file = SetEnhMetaFileBits(bytes, data);
    free(data);
    return from_file(file, out);
}
int gp_meta_clone(const Bitmap *b, Bitmap **out) {
    return b->meta->file ? GdipCreateMetafileFromEmf(b->meta->file, 0, out) : GP_BUSY;
}
// The program owns the handle afterwards, and the image has nothing left.
int WIN(GdipGetHemfFromMetafile, 8) GdipGetHemfFromMetafile(Bitmap *b, uintptr_t *out) {
    if (!b || !out || !b->meta || !b->meta->file) return GP_INVALID;
    *out = b->meta->file;
    b->meta->file = 0;
    return GP_OK;
}

static const u32 *plus_part(const EmfRecord *r, u32 *bytes) {
    if (r->type != 70 || r->bytes < 28 || r->data[1] != 0x2b464d45 || r->data[0] > r->bytes - 12 || r->data[0] < 16) return NULL;
    *bytes = r->data[0] - 4;
    return r->data + 2;
}
static int about(const u8 *data, MetafileHeader *out) {
    const EmfHeader *h = (const EmfHeader *)data;
    *out = (MetafileHeader){.type = EMF_ONLY, .size = h->total, .version = h->version, .dpi_x = 96, .dpi_y = 96, .emf = *h};
    if (h->mm_width > 0 && h->mm_height > 0) {
        out->dpi_x = (float)h->width * 25.4f / (float)h->mm_width, out->dpi_y = (float)h->height * 25.4f / (float)h->mm_height;
        out->x = gp_round((float)h->frame.left * out->dpi_x / 2540), out->y = gp_round((float)h->frame.top * out->dpi_y / 2540);
        out->w = extent(h->frame.right - h->frame.left, h->width, h->mm_width), out->h = extent(h->frame.bottom - h->frame.top, h->height, h->mm_height);
    }
    // The header of GDI+ comes first among its records.
    for (u32 at = h->bytes; at < h->total; at += ((const EmfRecord *)(data + at))->bytes) {
        const EmfRecord *r = (const EmfRecord *)(data + at);
        u32 bytes;
        const u32 *p = plus_part(r, &bytes);
        if (r->type == 14) break;
        if (!p) continue;
        if ((p[0] & 0xffff) != PLUS_HEADER || bytes < 28) break;
        out->type = p[0] >> 16 & 1 ? EMF_PLUS_DUAL : EMF_PLUS_ONLY;
        out->version = p[3], out->flags = p[4], out->plus_size = (int)p[1];
        out->logical_x = (int)p[5], out->logical_y = (int)p[6];
        break;
    }
    return GP_OK;
}
static int bytes_of(uintptr_t file, u8 **out) {
    u32 bytes = GetEnhMetaFileBits(file, 0, NULL);
    if (!bytes) return GP_INVALID;
    if (!(*out = malloc(bytes))) return GP_NO_MEMORY;
    GetEnhMetaFileBits(file, bytes, *out);
    return GP_OK;
}
int WIN(GdipGetMetafileHeaderFromEmf, 8) GdipGetMetafileHeaderFromEmf(uintptr_t file, MetafileHeader *out) {
    u8 *data;
    int status = out ? bytes_of(file, &data) : GP_INVALID;
    if (status) return status;
    about(data, out);
    free(data);
    return GP_OK;
}
int WIN(GdipGetMetafileHeaderFromMetafile, 8) GdipGetMetafileHeaderFromMetafile(const Bitmap *b, MetafileHeader *out) {
    if (!b || !out || !b->meta) return GP_INVALID;
    if (b->meta->file) return GdipGetMetafileHeaderFromEmf(b->meta->file, out);
    *out = (MetafileHeader){.type = b->meta->type, .version = PLUS_VERSION, .flags = 1, .dpi_x = b->meta->dpi_x, .dpi_y = b->meta->dpi_y, .w = b->width, .h = b->height};
    return b->meta->dc ? GP_OK : GP_INVALID;
}
int WIN(GdipGetMetafileHeaderFromFile, 8) GdipGetMetafileHeaderFromFile(const u16 *name, MetafileHeader *out) {
    Bitmap *b;
    int status = out ? GdipCreateMetafileFromFile(name, &b) : GP_INVALID;
    if (status) return status;
    status = GdipGetMetafileHeaderFromMetafile(b, out);
    GdipDisposeImage(b);
    return status;
}
int WIN(GdipGetMetafileHeaderFromStream, 8) GdipGetMetafileHeaderFromStream(void *stream, MetafileHeader *out) {
    Bitmap *b;
    int status = out ? GdipCreateMetafileFromStream(stream, &b) : GP_INVALID;
    if (status) return status;
    status = GdipGetMetafileHeaderFromMetafile(b, out);
    GdipDisposeImage(b);
    return status;
}
int WIN(GdipSetMetafileDownLevelRasterizationLimit, 8) GdipSetMetafileDownLevelRasterizationLimit(Bitmap *b, u32 dpi) {
    return b && b->meta && (!dpi || dpi >= 10) ? GP_OK : GP_INVALID; // Records for GDI hold no gradients that need it.
}
int WIN(GdipGetMetafileDownLevelRasterizationLimit, 8) GdipGetMetafileDownLevelRasterizationLimit(const Bitmap *b, u32 *out) {
    if (!b || !b->meta || !out) return GP_INVALID;
    *out = 96;
    return GP_OK;
}

// Every record goes to the program once. Those of GDI in a file with records
// of GDI+ count only between a GetDC and the next record of GDI+.
typedef int (__stdcall *Visit)(int type, u32 flags, u32 bytes, const u8 *data, void *context);
static int enumerate(const Graphics *g, const Bitmap *b, Visit visit, void *context) {
    u8 *data;
    MetafileHeader h;
    int status = b && b->meta && visit ? gp_usable(g) : GP_INVALID, lent = 0, more = 1;
    if (!status) status = bytes_of(b->meta->file, &data);
    if (status) return status;
    about(data, &h);
    for (u32 at = 0; more && at < h.size;) {
        const EmfRecord *r = (const EmfRecord *)(data + at);
        u32 bytes;
        const u32 *p = plus_part(r, &bytes);
        at += r->bytes;
        if (p) {
            while (more && bytes >= 12) {
                if (p[1] < 12 || p[1] & 3 || p[1] > bytes || p[2] > p[1] - 12) {
                    status = GP_INVALID;
                    more = 0;
                    break;
                }
                int type = p[0] & 0xffff;
                lent = type == PLUS_GET_DC;
                more = visit(type, p[0] >> 16, p[2], p[2] ? (const u8 *)(p + 3) : NULL, context);
                bytes -= p[1], p += p[1] / 4;
            }
        } else if (h.type != EMF_PLUS_DUAL || lent || r->type == 1 || r->type == 14)
            more = visit((int)r->type, 0, r->bytes - 8, r->bytes > 8 ? (const u8 *)r->data : NULL, context);
        if (r->type == 14) break;
    }
    free(data);
    return status ? status : more ? GP_OK : 9; // Aborted
}
// Only the program draws, with the places it asked for in mind.
#define ENUMERATE(Name, words, ...) \
    int WIN(GdipEnumerateMetafile##Name, words) \
    GdipEnumerateMetafile##Name(const Graphics *g, const Bitmap *b, __VA_ARGS__, Visit visit, void *context, const ImageAttributes *a) { \
        (void)a; \
        return enumerate(g, b, visit, context); \
    }
#pragma clang diagnostic ignored "-Wunused-parameter"
ENUMERATE(DestPoint, 24, const PointF *to)
ENUMERATE(DestPointI, 24, const PointI *to)
ENUMERATE(DestRect, 24, const RectF *to)
ENUMERATE(DestRectI, 24, const int *to)
ENUMERATE(DestPoints, 28, const PointF *to, int count)
ENUMERATE(DestPointsI, 28, const PointI *to, int count)
ENUMERATE(SrcRectDestPoint, 32, const PointF *to, const RectF *from, int unit)
ENUMERATE(SrcRectDestPointI, 32, const PointI *to, const int *from, int unit)
ENUMERATE(SrcRectDestRect, 32, const RectF *to, const RectF *from, int unit)
ENUMERATE(SrcRectDestRectI, 32, const int *to, const int *from, int unit)
ENUMERATE(SrcRectDestPoints, 36, const PointF *to, int count, const RectF *from, int unit)
ENUMERATE(SrcRectDestPointsI, 36, const PointI *to, int count, const int *from, int unit)
