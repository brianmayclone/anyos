// SPDX-License-Identifier: MIT
// What programs ask about images, and copies of images in other forms.
#include "image.h"

typedef struct { u8 b[16]; } Guid;
#define FORMAT_GUID(first) {{first, 0x3c, 0x6b, 0xb9, 0x28, 7, 0xd3, 0x11, 0x9d, 0x7b, 0, 0, 0xf8, 0x1e, 0xf3, 0x2e}}
static const Guid page = {{0xb5, 0xe4, 0x62, 0x74, 0x5e, 0x5e, 0x62, 0x42, 0x9f, 0xea, 0x5d, 0xad, 0x9a, 0xc3, 0xcd, 0x72}};
enum { RAW_MEMORY = 0, RAW_BMP = 0xab, RAW_JPEG = 0xae, RAW_PNG = 0xaf };

static u32 big(const u8 *p) { return (u32)p[0] << 24 | (u32)p[1] << 16 | (u32)p[2] << 8 | p[3]; }
static u32 little(const u8 *p) { return p[0] | (u32)p[1] << 8 | (u32)p[2] << 16 | (u32)p[3] << 24; }
void gp_image_about(const u8 *p, u32 size, Bitmap *about) {
    if (size >= 54 && p[0] == 'B' && p[1] == 'M') {
        about->raw = RAW_BMP;
        if (little(p + 14) >= 40) about->dpi_x = (float)little(p + 38) * .0254f, about->dpi_y = (float)little(p + 42) * .0254f;
    } else if (size >= 33 && p[0] == 0x89 && p[1] == 'P') {
        about->raw = RAW_PNG;
        for (u32 at = 8; size - at >= 21; ) {
            u32 length = big(p + at), kind = big(p + at + 4);
            if (kind == 0x49444154) break; // IDAT
            if (kind == 0x70485973 && length == 9 && p[at + 16] == 1) // pHYs in meters
                about->dpi_x = (float)big(p + at + 8) * .0254f, about->dpi_y = (float)big(p + at + 12) * .0254f;
            if (length > size - at - 12) break;
            at += length + 12;
        }
    }
    if (!(about->dpi_x >= 1 && about->dpi_x < 65536 && about->dpi_y >= 1 && about->dpi_y < 65536)) about->dpi_x = about->dpi_y = 0;
}
int WIN(GdipBitmapSetResolution, 12) GdipBitmapSetResolution(Bitmap *b, float x, float y) {
    if (!b || !(x > 0) || !(y > 0)) return GP_INVALID;
    b->dpi_x = x, b->dpi_y = y;
    return GP_OK;
}
int WIN(GdipGetImageHorizontalResolution, 8) GdipGetImageHorizontalResolution(const Bitmap *b, float *out) {
    if (!b || !out) return GP_INVALID;
    *out = b->dpi_x > 0 ? b->dpi_x : 96;
    return GP_OK;
}
int WIN(GdipGetImageVerticalResolution, 8) GdipGetImageVerticalResolution(const Bitmap *b, float *out) {
    if (!b || !out) return GP_INVALID;
    *out = b->dpi_y > 0 ? b->dpi_y : 96;
    return GP_OK;
}
int WIN(GdipGetImageFlags, 8) GdipGetImageFlags(const Bitmap *b, unsigned *out) {
    if (!b || !out) return GP_INVALID;
    *out = 0x10 | (b->rgb ? 0 : 2) | (b->raw ? 0x10000 | 0x2000 : 0) | (b->dpi_x > 0 ? 0x1000 : 0); // RGB, alpha, read from a file
    return GP_OK;
}
int WIN(GdipGetImageRawFormat, 8) GdipGetImageRawFormat(const Bitmap *b, Guid *out) {
    if (!b || !out) return GP_INVALID;
    *out = (Guid)FORMAT_GUID((u8)(b->raw ? b->raw : 0xaa));
    return GP_OK;
}
int WIN(GdipGetImageBounds, 12) GdipGetImageBounds(const Bitmap *b, RectF *r, int *unit) {
    if (!b || !r || !unit) return GP_INVALID;
    *r = (RectF){0, 0, (float)b->width, (float)b->height};
    *unit = 2;
    return GP_OK;
}
// Pixels are stored as colors, so no image has a palette.
int WIN(GdipGetImagePaletteSize, 8) GdipGetImagePaletteSize(const Bitmap *b, int *out) {
    if (!b || !out) return GP_INVALID;
    *out = 12;
    return GP_OK;
}
int WIN(GdipGetImagePalette, 12) GdipGetImagePalette(const Bitmap *b, u32 *palette, int size) {
    if (!b || !palette || size < 8) return GP_INVALID;
    palette[0] = palette[1] = 0;
    return GP_OK;
}
int WIN(GdipSetImagePalette, 8) GdipSetImagePalette(Bitmap *b, const u32 *palette) { return b && palette ? GP_OK : GP_INVALID; }
int WIN(GdipImageForceValidation, 4) GdipImageForceValidation(const Bitmap *b) { return b ? GP_OK : GP_INVALID; }

int WIN(GdipImageGetFrameDimensionsCount, 8) GdipImageGetFrameDimensionsCount(const Bitmap *b, unsigned *out) {
    if (!b || !out) return GP_INVALID;
    *out = 1;
    return GP_OK;
}
int WIN(GdipImageGetFrameDimensionsList, 12) GdipImageGetFrameDimensionsList(const Bitmap *b, Guid *out, unsigned count) {
    if (!b || !out || count != 1) return GP_INVALID;
    *out = page;
    return GP_OK;
}
int WIN(GdipImageGetFrameCount, 12) GdipImageGetFrameCount(const Bitmap *b, const Guid *dimension, unsigned *out) {
    (void)dimension;
    if (!b || !out) return GP_INVALID;
    *out = 1;
    return GP_OK;
}
int WIN(GdipImageSelectActiveFrame, 12) GdipImageSelectActiveFrame(Bitmap *b, const Guid *dimension, unsigned index) {
    return b && dimension && !index ? GP_OK : GP_INVALID;
}
// The decoders do not read any properties.
enum { PROPERTY_NOT_FOUND = 19, PROPERTY_NOT_SUPPORTED };
int WIN(GdipGetPropertyCount, 8) GdipGetPropertyCount(const Bitmap *b, unsigned *out) {
    if (!b || !out) return GP_INVALID;
    *out = 0;
    return GP_OK;
}
int WIN(GdipGetPropertyIdList, 12) GdipGetPropertyIdList(const Bitmap *b, unsigned count, unsigned *out) {
    return b && out && !count ? GP_OK : GP_INVALID;
}
int WIN(GdipGetPropertySize, 12) GdipGetPropertySize(const Bitmap *b, unsigned *size, unsigned *count) {
    if (!b || !size || !count) return GP_INVALID;
    *size = *count = 0;
    return GP_OK;
}
int WIN(GdipGetAllPropertyItems, 16) GdipGetAllPropertyItems(const Bitmap *b, unsigned size, unsigned count, void *out) {
    return b && out && !size && !count ? GP_OK : GP_INVALID;
}
int WIN(GdipGetPropertyItemSize, 12) GdipGetPropertyItemSize(const Bitmap *b, unsigned id, unsigned *out) {
    (void)id;
    if (!b || !out) return GP_INVALID;
    *out = 0;
    return PROPERTY_NOT_FOUND;
}
int WIN(GdipGetPropertyItem, 16) GdipGetPropertyItem(const Bitmap *b, unsigned id, unsigned size, void *out) {
    (void)id, (void)size;
    return b && out ? PROPERTY_NOT_FOUND : GP_INVALID;
}
int WIN(GdipRemovePropertyItem, 8) GdipRemovePropertyItem(Bitmap *b, unsigned id) {
    (void)id;
    return b ? PROPERTY_NOT_FOUND : GP_INVALID;
}
int WIN(GdipSetPropertyItem, 8) GdipSetPropertyItem(Bitmap *b, const void *item) { return b && item ? PROPERTY_NOT_SUPPORTED : GP_INVALID; }

// Copies
static u32 *at(const Bitmap *b, int x, int y) { return b->pixels + (ptrdiff_t)y * b->pitch + x; }
int WIN(GdipCloneBitmapAreaI, 28)
GdipCloneBitmapAreaI(int x, int y, int w, int h, int format, const Bitmap *b, Bitmap **out) {
    if (!b || !b->pixels || !out || x < 0 || y < 0 || w <= 0 || h <= 0 || x > b->width - w || y > b->height - h) return GP_INVALID;
    if (b->locked) return GP_BUSY;
    int status = GdipCreateBitmapFromScan0(w, h, 0, format ? format : b->rgb ? RGB32 : ARGB32, NULL, out);
    for (int k = 0; k < h && !status; ++k)
        for (int i = 0; i < w; ++i) *at(*out, i, k) = *at(b, x + i, y + k) | (b->rgb ? 0xff000000u : 0);
    if (!status) (*out)->dpi_x = b->dpi_x, (*out)->dpi_y = b->dpi_y;
    return status;
}
int WIN(GdipCloneBitmapArea, 28)
GdipCloneBitmapArea(float x, float y, float w, float h, int format, const Bitmap *b, Bitmap **out) {
    return GdipCloneBitmapAreaI(gp_round(x), gp_round(y), gp_round(w), gp_round(h), format, b, out);
}
// The two low bits count quarter turns, the next one mirrors left and right.
int WIN(GdipImageRotateFlip, 8) GdipImageRotateFlip(Bitmap *b, int kind) {
    if (!b || !b->pixels || kind < 0 || kind > 7) return GP_INVALID;
    if (b->busy) return GP_BUSY;
    int w = b->width, h = b->height, side = kind & 1;
    u32 *next = kind ? malloc((size_t)w * (size_t)h * 4) : NULL;
    if (!next) return kind ? GP_NO_MEMORY : GP_OK;
    int width = side ? h : w, height = side ? w : h;
    for (int y = 0; y < height; ++y)
        for (int x = 0; x < width; ++x) {
            int i = kind & 4 ? width - 1 - x : x, sx = i, sy = y; // the mirror comes after the turn
            if ((kind & 3) == 1) sx = y, sy = h - 1 - i;
            if ((kind & 3) == 2) sx = w - 1 - i, sy = h - 1 - y;
            if ((kind & 3) == 3) sx = w - 1 - y, sy = i;
            next[(size_t)y * (size_t)width + (size_t)x] = *at(b, sx, sy);
        }
    if (b->owns) free(b->pixels);
    b->pixels = next;
    b->owns = 1;
    b->width = b->pitch = width;
    b->height = height;
    if (side) {
        float swap = b->dpi_x;
        b->dpi_x = b->dpi_y, b->dpi_y = swap;
    }
    return GP_OK;
}
int WIN(GdipGetImageThumbnail, 24)
GdipGetImageThumbnail(const Bitmap *b, unsigned w, unsigned h, Bitmap **out, void *abort_fn, void *data) {
    (void)abort_fn, (void)data;
    if (!b || !out) return GP_INVALID;
    if (!w && !h) w = h = 120;
    if (!w) w = h * (unsigned)b->width / (unsigned)b->height;
    if (!h) h = w * (unsigned)b->height / (unsigned)b->width;
    int status = GdipCreateBitmapFromScan0(w ? (int)w : 1, h ? (int)h : 1, 0, ARGB32, NULL, out);
    if (status) return status;
    Graphics *g;
    status = GdipGetImageGraphicsContext(*out, &g);
    if (!status) {
        status = GdipDrawImageRectI(g, b, 0, 0, (*out)->width, (*out)->height);
        GdipDeleteGraphics(g);
    }
    if (status) {
        GdipDisposeImage(*out);
        *out = NULL;
    }
    return status;
}
// Color profiles are not applied.
int WIN(GdipLoadImageFromFileICM, 8) GdipLoadImageFromFileICM(const u16 *name, Bitmap **out) { return GdipLoadImageFromFile(name, out); }
int WIN(GdipLoadImageFromStreamICM, 8) GdipLoadImageFromStreamICM(void *stream, Bitmap **out) { return GdipLoadImageFromStream(stream, out); }
int WIN(GdipCreateBitmapFromFileICM, 8) GdipCreateBitmapFromFileICM(const u16 *name, Bitmap **out) { return GdipLoadImageFromFile(name, out); }
int WIN(GdipCreateBitmapFromStreamICM, 8) GdipCreateBitmapFromStreamICM(void *stream, Bitmap **out) { return GdipLoadImageFromStream(stream, out); }

int WIN(GdipCreateBitmapFromGraphics, 16) GdipCreateBitmapFromGraphics(int w, int h, const Graphics *g, Bitmap **out) {
    int status = gp_usable(g);
    if (!status) status = GdipCreateBitmapFromScan0(w, h, 0, 0xe200b, NULL, out); // PARGB32
    if (!status) {
        GdipGetDpiX(g, &(*out)->dpi_x);
        GdipGetDpiY(g, &(*out)->dpi_y);
    }
    return status;
}
// `info` is a BITMAPINFO, rows go from the bottom up unless the height is
// negative, and begin at a multiple of four bytes.
int WIN(GdipCreateBitmapFromGdiDib, 12) GdipCreateBitmapFromGdiDib(const u8 *info, const u8 *bits, Bitmap **out) {
    if (!info || !bits || !out || little(info) < 40) return GP_INVALID;
    int w = (int)little(info + 4), h = (int)little(info + 8), up = h > 0, depth = info[14] | info[15] << 8;
    u32 packing = little(info + 16), colors = little(info + 32), palette[256];
    if (!up) h = -h;
    int format = depth == 1 ? 0x30101 : depth == 4 ? 0x30402 : depth == 8 ? 0x30803 : depth == 16 ? 0x21005 : depth == 24 ? 0x21808 : depth == 32 ? RGB32 : 0;
    if (!format || w <= 0 || h <= 0 || w > MAX_SIDE || h > MAX_SIDE) return GP_INVALID;
    if (packing && packing != 3) return GP_UNSUPPORTED;
    const u8 *table = info + little(info);
    if (packing == 3 && depth == 16 && little(table + 4) == 0x7e0) format = 0x21006;
    if (!colors || colors > 256) colors = depth <= 8 ? 1u << depth : 0;
    for (u32 i = 0; i < 256; ++i) palette[i] = 0xff000000u | (i < colors && depth <= 8 ? little(table + 4 * i) : 0);
    int status = GdipCreateBitmapFromScan0(w, h, 0, RGB32, NULL, out);
    ptrdiff_t stride = ((ptrdiff_t)w * depth + 31) / 32 * 4;
    for (int y = 0; y < h && !status; ++y) gp_read_row(format, bits + (up ? h - 1 - y : y) * stride, 0, w, palette, at(*out, 0, y));
    return status;
}

// A cached bitmap is a copy that waits to be drawn.
int WIN(GdipCreateCachedBitmap, 12) GdipCreateCachedBitmap(const Bitmap *b, const Graphics *g, Bitmap **out) {
    return b && g && out ? GdipCloneImage(b, out) : GP_INVALID;
}
int WIN(GdipDeleteCachedBitmap, 4) GdipDeleteCachedBitmap(Bitmap *b) { return GdipDisposeImage(b); }
int WIN(GdipDrawCachedBitmap, 16) GdipDrawCachedBitmap(Graphics *g, const Bitmap *b, int x, int y) { return GdipDrawImageI(g, b, x, y); }
int WIN(GdipGetNearestColor, 8) GdipGetNearestColor(const Graphics *g, u32 *color) { return g && color ? GP_OK : GP_INVALID; }
int WIN(GdipCreateFromHDC2, 12) GdipCreateFromHDC2(uintptr_t dc, void *device, Graphics **out) {
    (void)device;
    return GdipCreateFromHDC(dc, out);
}
