// SPDX-License-Identifier: MIT
// The file formats GDI+ writes. A format is listed only when it can be written.
#include "../dispatcher.h"
#ifndef _M_IX86
typedef uint8_t u8;
#endif
#include "../gdiplus_types.h"
typedef struct Stream Stream;
void *malloc(size_t);
void free(void *);
u32 __stdcall SHCreateStreamOnFileEx(const u16 *, u32, u32, int, Stream *, Stream **);
int wxe_finish_image_file(Stream *, int);
int wxe_write_image(void *, const u8 *, u32);
int wxe_save_png(void *, const u32 *, int, int, int, int);

typedef struct {
    u8 clsid[16], format[16];
    const u16 *name, *dll, *description, *extensions, *mime;
    u32 flags, version, count, size;
    const u8 *signature, *mask;
} Codec;
_Static_assert(sizeof(Codec) == (sizeof(void *) == 4 ? 76 : 104), "ImageCodecInfo ABI");
typedef struct {
#ifdef WXE_JPEG
    u16 name[16], description[5], extensions[20], mime[11];
#else
    u16 name[16], description[4], extensions[20], mime[10];
#endif
    u8 signature[8], mask[8];
} Text;
typedef struct {
    u8 clsid, format, signature; // the bytes that differ, and the length
    Text text;
    int (*save)(void *stream, const Bitmap *);
} Format;

static void put16(u8 *p, u32 v) { p[0] = (u8)v, p[1] = (u8)(v >> 8); }
static void put32(u8 *p, u32 v) { put16(p, v), put16(p + 2, v >> 16); }
// Rows from bottom to top: 24 bits without transparency, 32 bits with it.
static int save_bmp(void *stream, const Bitmap *b) {
    enum { HEADER = 14 + 40, LIMIT = 0x7fffffff };
    if (b->width < 1 || b->height < 1) return INVALID;
    u32 step = b->rgb ? 3 : 4;
    uint64_t stride = ((uint64_t)b->width * step + 3) & ~3ull, body = stride * (u32)b->height;
    if (body > LIMIT - HEADER) return NO_MEMORY;
    u8 *file = malloc((size_t)body + HEADER);
    if (!file) return NO_MEMORY;
    __builtin_memset(file, 0, HEADER);
    file[0] = 'B', file[1] = 'M';
    put32(file + 2, (u32)body + HEADER);
    put32(file + 10, HEADER);
    put32(file + 14, 40);
    put32(file + 18, (u32)b->width);
    put32(file + 22, (u32)b->height);
    put16(file + 26, 1);
    put16(file + 28, step * 8);
    put32(file + 34, (u32)body);
    put32(file + 38, 3780); // 96 dots per inch, in dots per meter
    put32(file + 42, 3780);
    for (int y = 0; y < b->height; ++y) {
        const u32 *from = b->pixels + (size_t)(b->height - 1 - y) * b->pitch;
        u8 *row = file + HEADER + (size_t)stride * y, *to = row;
        for (int x = 0; x < b->width; ++x, to += step) {
            put16(to, from[x]);
            to[2] = (u8)(from[x] >> 16);
            if (step == 4) to[3] = (u8)(from[x] >> 24);
        }
        while (to < row + stride) *to++ = 0;
    }
    int status = wxe_write_image(stream, file, (u32)body + HEADER);
    free(file);
    return status;
}
static int save_png(void *stream, const Bitmap *b) {
    return wxe_save_png(stream, b->pixels, b->width, b->height, b->pitch, b->rgb);
}
#ifdef WXE_JPEG
#include "../../arm64/jpeg_save.h"
#endif
// Windows lists BMP first and PNG last.
static const Format formats[] = {
    {0, 0xab, 2, {L"Built-in BMP", L"BMP", L"*.BMP;*.DIB;*.RLE", L"image/bmp", "BM", {255, 255}}, save_bmp},
#ifdef WXE_JPEG
    {1, 0xae, 3, {L"Built-in JPEG", L"JPEG", L"*.JPG;*.JPEG;*.JPE", L"image/jpeg", {255,216,255}, {255,255,255}}, save_jpeg},
#endif
    {6, 0xaf, 8, {L"Built-in PNG", L"PNG", L"*.PNG", L"image/png", {137, 80, 78, 71, 13, 10, 26, 10},
                  {255, 255, 255, 255, 255, 255, 255, 255}}, save_png},
};
enum { FORMATS = sizeof formats / sizeof *formats };
static const u8 clsid_tail[] = {0xf4, 0x7c, 0x55, 4, 0x1a, 0xd3, 0x11, 0x9a, 0x73, 0, 0, 0xf8, 0x1e, 0xf3, 0x2e};
static const u8 format_tail[] = {0x3c, 0x6b, 0xb9, 0x28, 7, 0xd3, 0x11, 0x9d, 0x7b, 0, 0, 0xf8, 0x1e, 0xf3, 0x2e};

int WIN(GdipGetImageEncodersSize, 8) GdipGetImageEncodersSize(u32 *count, u32 *size) {
    if (!gdip_active()) return UNINITIALIZED;
    if (!count || !size) return INVALID;
    *count = FORMATS;
    *size = FORMATS * (sizeof(Codec) + sizeof(Text));
    return OK;
}
// An array of ImageCodecInfo. What it points to follows in the same memory.
int WIN(GdipGetImageEncoders, 12) GdipGetImageEncoders(u32 count, u32 size, Codec *out) {
    if (!gdip_active()) return UNINITIALIZED;
    if (!out || count != FORMATS || size < FORMATS * (sizeof(Codec) + sizeof(Text))) return INVALID;
    Text *texts = (Text *)(out + FORMATS);
    for (u32 i = 0; i < FORMATS; ++i) {
        const Format *f = formats + i;
        Text *t = texts + i;
        *t = f->text;
        out[i] = (Codec){.name = t->name, .description = t->description, .extensions = t->extensions, .mime = t->mime,
                         .flags = 0x10007, // built-in bitmap encoder and decoder
                         .version = 1, .count = 1, .size = f->signature, .signature = t->signature, .mask = t->mask};
        out[i].clsid[0] = f->clsid;
        out[i].format[0] = f->format;
        __builtin_memcpy(out[i].clsid + 1, clsid_tail, 15);
        __builtin_memcpy(out[i].format + 1, format_tail, 15);
    }
    return OK;
}
static int choose(const Bitmap *image, const u8 *clsid, const u32 *parameters, const Format **out, u8 *quant) {
    (void)quant;
    if (!gdip_active()) return UNINITIALIZED;
    if (!image || !clsid) return INVALID;
    const Format *f = NULL;
    for (u32 i = 0; i < FORMATS; ++i)
        if (clsid[0] == formats[i].clsid) f = formats + i;
    for (u32 i = 0; i < 15; ++i)
        if (clsid[i + 1] != clsid_tail[i]) f = NULL;
    if (!f) return 13; // UnknownImageFormat
    if (!image->pixels) return UNSUPPORTED; // a metafile
    *out = f;
#ifdef WXE_JPEG
    if (f->save == save_jpeg && parameters && *parameters) return jpeg_quality(parameters, quant);
#endif
    return parameters && *parameters ? UNSUPPORTED : OK;
}
static int save_selected(const Format *f, void *stream, const Bitmap *image, u8 quant) {
#ifdef WXE_JPEG
    if (quant) return save_jpeg_quant(stream, image, quant);
#else
    (void)quant;
#endif
    return f->save(stream, image);
}
int WIN(GdipSaveImageToStream, 16)
    GdipSaveImageToStream(const Bitmap *image, void *stream, const u8 *clsid, const u32 *parameters) {
    const Format *f;
    u8 quant = 0;
    if (!stream) return INVALID;
    int status = choose(image, clsid, parameters, &f, &quant);
    return status ? status : save_selected(f, stream, image, quant);
}
int WIN(GdipSaveImageToFile, 16)
    GdipSaveImageToFile(const Bitmap *image, const u16 *name, const u8 *clsid, const u32 *parameters) {
    const Format *f;
    u8 quant = 0;
    if (!name || !*name) return INVALID;
    int status = choose(image, clsid, parameters, &f, &quant);
    if (status) return status;
    Stream *stream;
    if (SHCreateStreamOnFileEx(name, 0x1011, 0x80, 1, NULL, &stream)) return FAILURE;
    status = save_selected(f, stream, image, quant);
    return wxe_finish_image_file(stream, !status) ? FAILURE : status;
}
