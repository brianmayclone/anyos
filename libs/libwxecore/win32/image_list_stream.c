// SPDX-License-Identifier: MIT
// ImageList_Read and ImageList_Write: an image list in a stream, as forms of
// Delphi programs keep it. A header is followed by one bitmap with the images
// in rows of four, bottom row first, and by a mask of the same shape.
#include "control_kit.h"
uintptr_t __stdcall ImageList_Create(int, int, u32, int, int);
int __stdcall ImageList_Destroy(uintptr_t);
int __stdcall ImageList_Add(uintptr_t, uintptr_t, uintptr_t);
int __stdcall ImageList_GetImageCount(uintptr_t);
uintptr_t __stdcall ImageList_GetIcon(uintptr_t, int, u32);
u32 __stdcall ImageList_SetBkColor(uintptr_t, u32);
u32 __stdcall ImageList_GetBkColor(uintptr_t);
uintptr_t __stdcall CreateBitmap(int, int, u32, u32, const void *);
int __stdcall GetIconInfo(uintptr_t, void *);
int __stdcall DestroyIcon(uintptr_t);
const u32 *wxe_bitmap_pixels(uintptr_t, int *, int *, int *);

enum { MAGIC = 0x4c49, VERSION = 0x101, ROW = 4, MOST = 1024, WIDEST = 256, HAS_MASK = 1, HAS_ALPHA = 0x20 };
#pragma pack(push, 2)
typedef struct { u16 magic, version, count, room, grow, width, height; u32 back; u16 flags; int16_t overlay[4]; } ListHeader;
typedef struct {
    u16 type; u32 bytes, reserved, offset;
    u32 size; int width, height; u16 planes, bits; u32 compression, image_bytes; int dots[2]; u32 used, important;
} BitmapHeader; // BITMAPFILEHEADER and BITMAPINFOHEADER
#pragma pack(pop)
_Static_assert(sizeof(ListHeader) == 28 && sizeof(BitmapHeader) == 54, "stream layout");
typedef struct Stream { u32 (__stdcall *const *calls)(struct Stream *, void *, u32, u32 *); } Stream; // IStream, Read and Write
typedef struct { int width, height; u32 *pixels; } Picture; // from the top, 0xAARRGGBB

static int transfer(Stream *s, void *data, u32 bytes, int call) {
    for (u32 done; bytes; bytes -= done, data = (uint8_t *)data + done) {
        done = 0;
        if ((int)s->calls[call](s, data, bytes, &done) < 0 || !done || done > bytes) return 0;
    }
    return 1;
}
static int get(Stream *s, void *data, u32 bytes) { return transfer(s, data, bytes, 3); }
static int put(Stream *s, void *data, u32 bytes) { return transfer(s, data, bytes, 4); }
static u32 row_bytes(int width, int bits) { return ((u32)width * (u32)bits + 31) / 32 * 4; }

static int read_sheet(Stream *s, Picture *out) {
    BitmapHeader h;
    u32 palette[256] = {0};
    if (!get(s, &h, sizeof h) || h.type != 0x4d42 || h.size != 40 || h.compression) return 0;
    const int bits = h.bits, height = h.height < 0 ? -h.height : h.height;
    if (h.width < 1 || h.width > ROW * WIDEST || height < 1 || height > MOST / ROW * WIDEST ||
        (bits != 1 && bits != 4 && bits != 8 && bits != 16 && bits != 24 && bits != 32)) return 0;
    const u32 colors = bits > 8 ? 0 : h.used ? h.used : 1u << bits, row = row_bytes(h.width, bits);
    if ((uint64_t)h.width * (u32)height > 1 << 24 || colors > 256 || (colors && !get(s, palette, 4 * colors))) return 0;
    uint8_t *line = allocate(row);
    u32 *pixels = allocate((size_t)h.width * (u32)height * 4);
    int ok = line && pixels;
    for (int i = 0; ok && i < height; ++i) {
        u32 *to = pixels + (size_t)(h.height < 0 ? i : height - 1 - i) * (u32)h.width;
        if (!(ok = get(s, line, row))) break;
        for (int x = 0; x < h.width; ++x) {
            const uint8_t *p = line + (size_t)x * (u32)bits / 8;
            if (bits <= 8) to[x] = palette[*p >> (8 - bits - x * bits % 8) & ((1 << bits) - 1)] & 0xffffff;
            else if (bits == 16) {
                const u32 v = p[0] | p[1] << 8, r = v >> 10 & 31, g = v >> 5 & 31, b = v & 31;
                to[x] = (r << 3 | r >> 2) << 16 | (g << 3 | g >> 2) << 8 | (b << 3 | b >> 2);
            } else to[x] = p[0] | p[1] << 8 | (u32)p[2] << 16 | (bits == 32 ? (u32)p[3] << 24 : 0);
        }
    }
    release(line);
    if (!ok) release(pixels), pixels = NULL;
    *out = (Picture){h.width, height, pixels};
    return ok;
}
// Adds one image. Its own alpha goes before the mask, as in version 6.
static int add_image(uintptr_t list, const Picture *color, const Picture *mask, int left, int top, int w, int h, u32 *scratch) {
    u32 any = 0;
    u32 *const picture = scratch, *const hidden = scratch + w * h;
    for (int y = 0; y < h; ++y) for (int x = 0; x < w; ++x) {
        const size_t at = (size_t)(top + y) * (u32)color->width + (u32)(left + x);
        any |= (picture[y * w + x] = color->pixels[at]) >> 24;
        hidden[y * w + x] = mask->pixels ? mask->pixels[at] : 0;
    }
    const uintptr_t bitmap = CreateBitmap(w, h, 1, 32, picture), cover = any || !mask->pixels ? 0 : CreateBitmap(w, h, 1, 32, hidden);
    const int added = bitmap && (cover || any || !mask->pixels) && ImageList_Add(list, bitmap, cover) >= 0;
    if (bitmap) DeleteObject(bitmap);
    if (cover) DeleteObject(cover);
    return added;
}
uintptr_t WIN(ImageList_Read, 4) ImageList_Read(Stream *s) {
    ListHeader h;
    Picture color = {0}, mask = {0};
    uintptr_t list = 0;
    if (!s || !get(s, &h, sizeof h) || h.magic != MAGIC || h.version != VERSION || !h.width || !h.height || h.width > WIDEST ||
        h.height > WIDEST || h.count > MOST) {
        SetLastError(s ? 13 : 87); // ERROR_INVALID_DATA
        return 0;
    }
    int ok = read_sheet(s, &color) && (!(h.flags & HAS_MASK) || read_sheet(s, &mask));
    const int across = color.width / h.width;
    ok = ok && across && color.height / h.height * across >= h.count &&
         (!mask.pixels || (mask.width == color.width && mask.height == color.height));
    u32 *scratch = ok ? allocate((size_t)h.width * h.height * 8) : NULL;
    if (scratch && (list = ImageList_Create(h.width, h.height, h.flags, 0, h.grow))) {
        for (int i = 0; ok && i < h.count; ++i)
            ok = add_image(list, &color, &mask, i % across * h.width, i / across * h.height, h.width, h.height, scratch);
        if (ok) ImageList_SetBkColor(list, h.back);
        else ImageList_Destroy(list), list = 0;
    }
    release(scratch), release(color.pixels), release(mask.pixels);
    if (!list) SetLastError(13);
    return list;
}

typedef struct { int icon; u32 x, y; uintptr_t mask, color; } IconInfo;
static int take_image(uintptr_t list, int index, Picture *to, int left, int top, int w, int h) {
    IconInfo info;
    const uintptr_t icon = ImageList_GetIcon(list, index, 1);
    if (!icon || !GetIconInfo(icon, &info)) return 0;
    int width, height, stride, mask_width, mask_height, mask_stride;
    const u32 *color = wxe_bitmap_pixels(info.color, &width, &height, &stride);
    const u32 *mask = wxe_bitmap_pixels(info.mask, &mask_width, &mask_height, &mask_stride);
    const int ok = color && mask && width == w && height == h && mask_width == w && mask_height >= h;
    for (int y = 0; ok && y < h; ++y) for (int x = 0; x < w; ++x) {
        const u32 p = color[y * stride + x], clear = mask[y * mask_stride + x] & 0xffffff;
        to->pixels[(size_t)(top + y) * (u32)to->width + (u32)(left + x)] = p >> 24 ? p : clear ? 0 : p | 0xff000000;
    }
    DeleteObject(info.color), DeleteObject(info.mask), DestroyIcon(icon);
    return ok;
}
static int write_sheet(Stream *s, const Picture *sheet, int bits) {
    const u32 row = row_bytes(sheet->width, bits), palette[2] = {0, 0xffffff};
    BitmapHeader h = {.type = 0x4d42, .size = 40, .width = sheet->width, .height = sheet->height, .planes = 1, .bits = (u16)bits,
                      .image_bytes = row * (u32)sheet->height, .offset = sizeof h + (bits == 1 ? sizeof palette : 0)};
    h.bytes = h.offset + h.image_bytes;
    uint8_t *line = allocate(row);
    int ok = line && put(s, &h, sizeof h) && (bits != 1 || put(s, (void *)palette, sizeof palette));
    for (int y = sheet->height; ok && y--;) {
        const u32 *from = sheet->pixels + (size_t)y * (u32)sheet->width;
        for (u32 i = 0; i < row; ++i) line[i] = 0;
        for (int x = 0; x < sheet->width; ++x) {
            if (bits == 1) line[x / 8] |= (uint8_t)((from[x] >> 24 ? 0 : 0x80) >> x % 8);
            else for (int k = 0; k < 4; ++k) line[4 * x + k] = (uint8_t)(from[x] >> 8 * k);
        }
        ok = put(s, line, row);
    }
    release(line);
    return ok;
}
int WIN(ImageList_Write, 8) ImageList_Write(uintptr_t list, Stream *s) {
    int w, h;
    if (!s || !ImageList_GetIconSize(list, &w, &h)) {
        SetLastError(87);
        return 0;
    }
    const int count = ImageList_GetImageCount(list), rows = count ? (count + ROW - 1) / ROW : 1;
    ListHeader head = {MAGIC, VERSION, (u16)count, (u16)(rows * ROW), ROW, (u16)w, (u16)h, ImageList_GetBkColor(list),
                       HAS_MASK | HAS_ALPHA, {-1, -1, -1, -1}};
    Picture sheet = {ROW * w, rows * h, allocate((size_t)ROW * (u32)w * (u32)rows * (u32)h * 4)};
    int ok = sheet.pixels != NULL;
    for (int i = 0; ok && i < count; ++i) ok = take_image(list, i, &sheet, i % ROW * w, i / ROW * h, w, h);
    ok = ok && put(s, &head, sizeof head) && write_sheet(s, &sheet, 32) && write_sheet(s, &sheet, 1);
    release(sheet.pixels);
    return ok;
}

// Version 6 adds a form that only it can read. ILP_DOWNLEVEL is the one here,
// which every version reads.
u32 WIN(ImageList_ReadEx, 16) ImageList_ReadEx(u32 flags, Stream *s, const void *iid, void **out) {
    if (!out) return 0x80004003u;
    *out = NULL;
    if (flags > 1 || !s || !iid) return 0x80070057u;
    const uintptr_t list = ImageList_Read(s);
    if (!list) return 0x8007000du;
    // A handle is the address of an object with IImageList.
    typedef u32 (__stdcall *Query)(uintptr_t, const void *, void **);
    const u32 hr = (**(Query **)list)(list, iid, out);
    ImageList_Destroy(list); // the reference of the creation
    return hr;
}
u32 WIN(ImageList_WriteEx, 12) ImageList_WriteEx(uintptr_t list, u32 flags, Stream *s) {
    if (flags > 1 || !s) return 0x80070057u;
    return ImageList_Write(list, s) ? 0 : 0x80004005u;
}
