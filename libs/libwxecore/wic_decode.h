// SPDX-License-Identifier: MIT
// Reads PNG, icon and bitmap files from a stream, a path or an open file.
// The bounded stream reader and the PNG decoder are those of GDI+. A decoder
// only comes to life with all its images, which never change afterwards.
int NATIVE wxe_read_image(void *, uint8_t **, unsigned *);
int NATIVE wxe_png(const uint8_t *, unsigned, unsigned, unsigned *, unsigned *, unsigned **);
int NATIVE wxe_icon_image(const uint8_t *, unsigned, unsigned, unsigned, unsigned **);
void *NATIVE malloc(size_t);
void NATIVE free(void *);
IMPORT unsigned __stdcall GetLastError(void);
IMPORT uintptr_t __stdcall CreateFileW(const uint16_t *, unsigned, unsigned, void *, unsigned, unsigned, uintptr_t);
IMPORT int __stdcall GetFileSizeEx(uintptr_t, int64_t *);
IMPORT int __stdcall SetFilePointerEx(uintptr_t, int64_t, int64_t *, unsigned);
IMPORT int __stdcall ReadFile(uintptr_t, void *, unsigned, unsigned *, void *);
IMPORT int __stdcall CloseHandle(uintptr_t);
typedef uint8_t u8;
typedef uint32_t u32;
#include "win32/bmp.h"

static const Codec codecs[] = {
    {{0x1b7cfaf4,0x713f,0x473c,{0xbb,0xcd,0x61,0x37,0x42,0x5f,0xae,0xaf}},
     {0x389ea17b,0x5078,0x4cde,{0xb6,0xef,0x25,0xc1,0x51,0x75,0xc7,0x51}}, "PNG", "image/png", ".png", 0},
    {{0xa3a860c4,0x338f,0x4c17,{0x91,0x9a,0xfb,0xa4,0xb5,0x62,0x8f,0x21}},
     {0xc61bfcdf,0x2e0f,0x4aad,{0xa8,0xd7,0xe0,0x6b,0xaf,0xeb,0xcd,0xfe}}, "ICO", "image/ico,image/x-icon",
     ".ico,.icon", 1},
    {{0x0af1d87e,0xfcfe,0x4188,{0xbd,0xeb,0xa7,0x90,0x64,0x71,0xcb,0xe3}},
     {0x6b462062,0x7cbf,0x400d,{0x9f,0xdb,0x81,0x3d,0xd1,0x0f,0x27,0x78}}, "BMP", "image/bmp",
     ".bmp,.dib,.rle", 0},
};
enum { PNG, ICO, BMP, UNKNOWN_IMAGE = 0x88982f07u, BAD_IMAGE = 0x88982f60u, MOST_BYTES = 32 * 1024 * 1024 };

static unsigned word_at(const uint8_t *p) { return p[0] | (unsigned)p[1] << 8; }
static unsigned dword_at(const uint8_t *p) { return word_at(p) | word_at(p + 2) << 16; }
static int is_png(const uint8_t *p, unsigned n) { return n >= 8 && dword_at(p) == 0x474e5089u; }

// Adds one image to the decoder and gives up the pixels.
static Hr add_frame(Decoder *d, unsigned w, unsigned h, unsigned *pixels, int opaque) {
    Guid id = {0x6fddc324,0x4e03,0x4bfe,{0xb1,0x85,0x3d,0x77,0x76,0x8d,0xc9,15}};
    if (opaque) id.d[7] = 14;
    Bitmap *frame;
    Hr hr = from_memory(NULL, w, h, &id, w * 4, w * h * 4, (const uint8_t *)pixels, &frame);
    free(pixels);
    if (hr) return hr;
    frame->base.v = frame_methods;
    frame->icon = d->codec == codecs + ICO;
    d->frames[d->count++] = frame;
    return 0;
}
// The directory only says where an image is. Its size stands in the image.
static Hr icon_frame(Decoder *d, const uint8_t *file, unsigned n, const uint8_t *entry) {
    unsigned size = dword_at(entry + 8), at = dword_at(entry + 12), w, h, *pixels;
    if (at > n || size > n - at || size < 40) return BAD_IMAGE;
    const uint8_t *p = file + at;
    int status;
    if (is_png(p, size)) {
        status = wxe_png(p, size, 8192, &w, &h, &pixels);
    } else {
        w = dword_at(p + 4), h = dword_at(p + 8) / 2;
        if (!w || !h || w > 256 || h > 256) return BAD_IMAGE;
        status = wxe_icon_image(p, size, w, h, &pixels);
    }
    return status ? status == 3 ? MEMORY : BAD_IMAGE : add_frame(d, w, h, pixels, 0);
}
static Hr decode(const uint8_t *p, unsigned n, Decoder **out) {
    unsigned kind = PNG, count = 1, w, h, *pixels;
    if (n >= 22 && !word_at(p) && word_at(p + 2) == 1 && word_at(p + 4) && word_at(p + 4) <= (n - 6) / 16)
        kind = ICO, count = word_at(p + 4);
    else if (n >= 2 && p[0] == 'B' && p[1] == 'M')
        kind = BMP;
    else if (!is_png(p, n))
        return UNKNOWN_IMAGE;
    Decoder *d = create(decoder_methods, sizeof *d + count * sizeof *d->frames);
    if (!d) return MEMORY;
    d->codec = codecs + kind;
    Hr hr = 0;
    if (kind == ICO) {
        for (unsigned i = 0; !hr && i < count; ++i) hr = icon_frame(d, p, n, p + 6 + 16 * i);
    } else {
        int status = kind == BMP ? bmp_decode(p, n, 8192, &w, &h, &pixels) : wxe_png(p, n, 8192, &w, &h, &pixels);
        hr = status ? status == 3 ? MEMORY : kind == PNG ? UNKNOWN_IMAGE : BAD_IMAGE
                    : add_frame(d, w, h, pixels, kind == BMP);
    }
    if (hr) {
        release(&d->base);
        return hr;
    }
    GFX_COUNT(GS_WIC_DECODED);
    *out = d;
    return 0;
}
static Hr decoder_request(const Guid *vendor, unsigned cache, Decoder **out) {
    static const Guid microsoft = {0xf0e749ca,0xedef,0x4589,{0xa7,0x3a,0xee,0x0e,0x62,0x6a,0x2a,0x2b}};
    if (!out) return POINTER;
    *out = NULL;
    GFX_COUNT(GS_WIC_DECODE);
    if (cache > 1) return INVALID;
    return vendor && !same(vendor, &microsoft) ? NO_COMPONENT : 0;
}
static Hr decoder_from_stream(Object *f, void *stream, const Guid *vendor, unsigned cache, Decoder **out) {
    (void)f;
    Hr hr = decoder_request(vendor, cache, out);
    if (out && !stream) hr = INVALID;
    if (hr) return hr;
    uint8_t *bytes;
    unsigned n;
    int status = wxe_read_image(stream, &bytes, &n);
    if (status) return status == 3 ? MEMORY : 0x88982f72u;
    hr = decode(bytes, n, out);
    HeapFree(GetProcessHeap(), 0, bytes);
    return hr;
}
static Hr last_error(void) {
    unsigned e = GetLastError();
    return e ? 0x80070000u | (e & 0xffff) : 0x80004005u;
}
// The caller keeps the file and its position.
static Hr decode_file(uintptr_t file, Decoder **out) {
    int64_t size, old;
    if (!GetFileSizeEx(file, &size) || !SetFilePointerEx(file, 0, &old, 1) || !SetFilePointerEx(file, 0, NULL, 0))
        return last_error();
    if (!size) return UNKNOWN_IMAGE;
    if (size > MOST_BYTES) return MEMORY;
    uint8_t *bytes = HeapAlloc(GetProcessHeap(), 0, (size_t)size);
    if (!bytes) return MEMORY;
    Hr hr = 0;
    for (unsigned at = 0, n; !hr && at < size; at += n) {
        if (!ReadFile(file, bytes + at, (unsigned)size - at, &n, NULL)) hr = last_error();
        else if (!n) hr = 0x88982f72u; // it became shorter
        if (hr) break;
    }
    if (!hr) hr = decode(bytes, (unsigned)size, out);
    HeapFree(GetProcessHeap(), 0, bytes);
    SetFilePointerEx(file, old, NULL, 0);
    return hr;
}
static Hr decoder_from_handle(Object *f, uintptr_t file, const Guid *vendor, unsigned cache, Decoder **out) {
    (void)f;
    Hr hr = decoder_request(vendor, cache, out);
    return hr ? hr : decode_file(file, out);
}
static Hr decoder_from_file(Object *f, const uint16_t *name, const Guid *vendor, unsigned access, unsigned cache,
                            Decoder **out) {
    (void)f;
    Hr hr = decoder_request(vendor, cache, out);
    if (out && !name) hr = INVALID;
    if (hr) return hr;
    // Readers never keep each other out.
    uintptr_t file = CreateFileW(name, access, access & 0x40000000u ? 0 : 1, NULL, 3, 0x80, 0);
    if (file == UINTPTR_MAX) return last_error();
    hr = decode_file(file, out);
    CloseHandle(file);
    return hr;
}
static Hr container_format(Decoder *d, Guid *id) {
    if (!id) return POINTER;
    *id = d->codec->container;
    return 0;
}
static Hr frame_count(Decoder *d, unsigned *out) {
    if (!out) return POINTER;
    *out = d->count;
    return 0;
}
static Hr get_frame(Decoder *d, unsigned index, Bitmap **out) {
    if (!out) return POINTER;
    *out = NULL;
    if (index >= d->count) return 0x88982f62u;
    retain(&d->frames[index]->base);
    *out = d->frames[index];
    return 0;
}
// An image of an icon file is its own thumbnail. Programs choose by it.
static Hr frame_thumbnail(Bitmap *frame, void **out) {
    if (!frame->icon) return no_thumbnail(&frame->base, out);
    if (!out) return POINTER;
    retain(&frame->base);
    *out = frame;
    return 0;
}
