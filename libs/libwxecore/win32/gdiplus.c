// SPDX-License-Identifier: MIT
// GDI+ flat API. Each startup owns a distinct token. Objects remain
// available until explicitly disposed, independently of other callers.
#include "../graphics_stats.h"
#include "dispatcher.h"
#ifndef _M_IX86
typedef uint8_t u8;
int wxe_read_image(void *, u8 **, u32 *);
int wxe_png(const u8 *, u32, u32, u32 *, u32 *, u32 **);
u32 *wxe_dc_pixels(uintptr_t, int *, int *, int *);
int wxe_dc_valid(uintptr_t, const u32 *, u32, u32);
void wxe_dc_dirty(uintptr_t);
int GdiFlush(void);
#endif
void *malloc(size_t);
void free(void *);

enum { OK, FAILURE, INVALID, NO_MEMORY, BUSY, UNSUPPORTED = 6, VERSION = 17, UNINITIALIZED };
// The WXE renderer executes synchronously on the calling thread. In
// suppressed-thread mode the application owns notification lifetimes
// around its message loop, independently of the GDI+ startup tokens.
static u32 sessions[32], loops[32], serial;
static unsigned suppressed;
static unsigned char session_lock;
enum { NORMAL = 0x56000000, SUPPRESSED = 0x57000000, LOOP = 0x58000000 };

static void lock_sessions(void) {
    while (__atomic_test_and_set(&session_lock, __ATOMIC_ACQUIRE))
        __builtin_ia32_pause();
}
static void unlock_sessions(void) {
    __atomic_clear(&session_lock, __ATOMIC_RELEASE);
}
static u32 reserve(u32 *slots, u32 kind) {
    for (unsigned i = 0; i < 32; i++) {
        if (slots[i]) continue;
        u32 token = kind | ((++serial & 0x7ffff) << 5) | i;
        __atomic_store_n(slots + i, token, __ATOMIC_RELEASE);
        return token;
    }
    return 0;
}
static int active(void) {
    for (unsigned i = 0; i < 32; i++)
        if (__atomic_load_n(sessions + i, __ATOMIC_ACQUIRE))
            return 1;
    return 0;
}
static int __stdcall hook(uintptr_t *out) {
    if (!out) return INVALID;
    lock_sessions();
    int enabled = suppressed != 0;
    u32 token = enabled ? reserve(loops, LOOP) : 0;
    unlock_sessions();
    *out = token;
    return !enabled ? UNINITIALIZED : token ? OK : NO_MEMORY;
}
static void __stdcall unhook(uintptr_t token) {
    lock_sessions();
    if (loops[token & 31] == token)
        loops[token & 31] = 0;
    unlock_sessions();
}
int WIN(GdiplusStartup, 12) GdiplusStartup(uintptr_t *out, const u32 *input, uintptr_t *hooks) {
    GFX_COUNT(GS_GDIP_START);
    if (!input || !out)
        return INVALID;
    *out = 0;
    if (*input != 1 && *input != 2)
        return VERSION;
    int manual = input[2 * sizeof(uintptr_t) / sizeof(u32)] != 0;
    if (manual && !hooks)
        return INVALID;
    lock_sessions();
    u32 token = reserve(sessions, manual ? SUPPRESSED : NORMAL);
    if (manual && token)
        ++suppressed;
    unlock_sessions();
    if (hooks) {
        hooks[0] = manual && token ? (uintptr_t)hook : 0;
        hooks[1] = manual && token ? (uintptr_t)unhook : 0;
    }
    *out = token;
    return token ? OK : NO_MEMORY;
}
void WIN(GdiplusShutdown, 4) GdiplusShutdown(uintptr_t value) {
    lock_sessions();
    if (value && sessions[value & 31] == value) {
        __atomic_store_n(sessions + (value & 31), 0, __ATOMIC_RELEASE);
        if ((value & 0xff000000) == SUPPRESSED && !--suppressed)
            for (unsigned i = 0; i < 32; ++i)
                loops[i] = 0;
    }
    unlock_sessions();
}
WIN(GdipAlloc, 4) void *GdipAlloc(size_t bytes) { return malloc(bytes); }
void WIN(GdipFree, 4) GdipFree(void *p) {
    if (p)
        free(p);
}

typedef struct {
    u32 argb;
} Brush;
int WIN(GdipCreateSolidFill, 8) GdipCreateSolidFill(u32 color, Brush **out) {
    if (!active())
        return UNINITIALIZED;
    if (!out)
        return INVALID;
    *out = malloc(sizeof(Brush));
    if (!*out)
        return NO_MEMORY;
    (*out)->argb = color;
    return OK;
}
int WIN(GdipCloneBrush, 8) GdipCloneBrush(const Brush *brush, Brush **out) {
    return brush ? GdipCreateSolidFill(brush->argb, out) : INVALID;
}
int WIN(GdipDeleteBrush, 4) GdipDeleteBrush(Brush *brush) {
    if (!brush)
        return INVALID;
    free(brush);
    return OK;
}

typedef struct {
    int width, height, pitch;
    u32 *pixels;
    int owns, busy, rgb;
    void *locked;
} Bitmap;
typedef struct {
    Bitmap *target;
    uintptr_t dc, borrowed;
#ifndef _M_IX86
    uintptr_t scratch;
    u32 *bits;
    int saved;
#endif
    int quality, smoothing, interpolation, compositing, text_hint, page_unit;
} Graphics;
enum { RGB32 = 0x22009, ARGB32 = 0x26200a, MAX_SIDE = 8192 };

#include "bmp.h"
int WIN(GdipLoadImageFromStream, 8) GdipLoadImageFromStream(void *stream, Bitmap **out) {
    if (!out)
        return INVALID;
    *out = NULL;
    if (!active())
        return UNINITIALIZED;
    u8 *bytes;
    u32 size, width, height, *pixels;
    int status = wxe_read_image(stream, &bytes, &size);
    if (status)
        return status;
    int bmp = size >= 2 && bytes[0] == 'B' && bytes[1] == 'M';
    status = (bmp ? bmp_decode : wxe_png)(bytes, size, MAX_SIDE, &width, &height, &pixels);
    free(bytes);
    if (status)
        return status;
    Bitmap *b = malloc(sizeof *b);
    if (!b) {
        free(pixels);
        return NO_MEMORY;
    }
    *b = (Bitmap){width, height, width, pixels, 1, 0, bmp, NULL};
    *out = b;
    return OK;
}
int WIN(GdipCreateBitmapFromStream, 8) GdipCreateBitmapFromStream(void *stream, Bitmap **out) {
    return GdipLoadImageFromStream(stream, out);
}

int WIN(GdipCreateBitmapFromScan0, 24)
    GdipCreateBitmapFromScan0(int w, int h, int stride, int format, u32 *bits, Bitmap **out) {
    if (!active())
        return UNINITIALIZED;
    if (!out || w < 1 || h < 1 || w > MAX_SIDE || h > MAX_SIDE || w * h > 16777216)
        return INVALID;
    *out = NULL;
    if (format != ARGB32 && format != RGB32)
        return UNSUPPORTED;
    if (bits && ((stride & 3) || (stride > -4 * w && stride < 4 * w) || stride > INT32_MAX / h ||
                 stride < -(INT32_MAX / h)))
        return INVALID;
    Bitmap *b = malloc(sizeof *b);
    if (!b)
        return NO_MEMORY;
    *b = (Bitmap){w, h, bits ? stride / 4 : w, bits ? bits : malloc(4 * w * h), !bits, 0, format == RGB32, NULL};
    if (!b->pixels) {
        free(b);
        return NO_MEMORY;
    }
    if (!bits)
        __builtin_memset(b->pixels, 0, 4 * w * h);
    *out = b;
    return OK;
}
static u32 *pixel(const Bitmap *b, int x, int y) { return b->pixels + y * b->pitch + x; }
int WIN(GdipCloneImage, 8) GdipCloneImage(const Bitmap *b, Bitmap **out) {
    if (!b)
        return INVALID;
    int status = GdipCreateBitmapFromScan0(b->width, b->height, 0, b->rgb ? RGB32 : ARGB32, NULL, out);
    if (!status)
        for (int y = 0; y < b->height; y++)
            __builtin_memcpy(pixel(*out, 0, y), pixel(b, 0, y), b->width * 4);
    return status;
}
#ifndef _M_IX86
const u32 *wxe_bitmap_pixels(uintptr_t, int *, int *, int *);
int WIN(GdipCreateBitmapFromHBITMAP, 12)
    GdipCreateBitmapFromHBITMAP(uintptr_t handle, uintptr_t palette, Bitmap **out) {
    if (!out)
        return INVALID;
    *out = NULL;
    if (palette)
        return UNSUPPORTED;
    int width, height, pitch;
    const u32 *src = wxe_bitmap_pixels(handle, &width, &height, &pitch);
    if (!src)
        return INVALID;
    // RGB DIBs have a reserved high byte, not an alpha channel. Copy from
    // the logical top row before the caller can delete the source bitmap.
    int status = GdipCreateBitmapFromScan0(width, height, 0, RGB32, NULL, out);
    if (!status) {
        for (int y = 0; y < height; ++y) {
            u32 *dst = pixel(*out, 0, y);
            for (int x = 0; x < width; ++x)
                dst[x] = src[y * pitch + x] | 0xff000000u;
        }
    }
    return status;
}
#endif
// A converted HICON owns its pixels independently of the source handle.
int gdip_copy_argb(u32 *pixels, int width, int height, void **out) {
    Bitmap view = {width, height, width, pixels, 0, 0, 0, NULL};
    Bitmap *copy = NULL;
    int status = GdipCloneImage(&view, &copy);
    *out = copy;
    return status;
}
int WIN(GdipGetImageWidth, 8) GdipGetImageWidth(const Bitmap *b, u32 *out) {
    if (!b || !out)
        return INVALID;
    *out = b->width;
    return OK;
}
int WIN(GdipGetImageHeight, 8) GdipGetImageHeight(const Bitmap *b, u32 *out) {
    if (!b || !out)
        return INVALID;
    *out = b->height;
    return OK;
}
int WIN(GdipGetImageType, 8) GdipGetImageType(const Bitmap *b, int *out) {
    if (!b || !out) return INVALID;
    *out = 1; // ImageTypeBitmap
    return OK;
}
int WIN(GdipGetImageDimension, 12) GdipGetImageDimension(const Bitmap *b, float *w, float *h) {
    if (!b || !w || !h) return INVALID;
    *w = (float)b->width;
    *h = (float)b->height;
    return OK;
}
int WIN(GdipGetImagePixelFormat, 8) GdipGetImagePixelFormat(const Bitmap *b, int *out) {
    if (!b || !out) return INVALID;
    *out = b->rgb ? RGB32 : ARGB32;
    return OK;
}
static int contains_pixels(const Bitmap *b, int x, int y, int w, int h) {
    return b && x >= 0 && y >= 0 && w > 0 && h > 0 &&
           x <= b->width - w && y <= b->height - h;
}
typedef struct {
    unsigned width, height;
    int stride, format;
    u32 *pixels;
    uintptr_t reserved;
} BitmapData;
int WIN(GdipBitmapLockBits, 20)
    GdipBitmapLockBits(Bitmap *b, const int *area, unsigned flags, int format, BitmapData *out) {
    if (!b || !out || !(flags & 3)) return INVALID;
    if (b->busy) return BUSY;
    if (flags & ~3u || format != (b->rgb ? RGB32 : ARGB32)) return UNSUPPORTED;
    int x = area ? area[0] : 0, y = area ? area[1] : 0;
    int w = area ? area[2] : b->width, h = area ? area[3] : b->height;
    if (!contains_pixels(b, x, y, w, h)) return INVALID;
    // Direct access retains the original row pitch, even for cropped or
    // bottom-up storage. Only the matching lock may release the bitmap.
    *out = (BitmapData){w, h, b->pitch * 4, format, pixel(b, x, y), 0};
    b->locked = out;
    b->busy = 1;
    return OK;
}
int WIN(GdipBitmapUnlockBits, 8) GdipBitmapUnlockBits(Bitmap *b, BitmapData *data) {
    if (!b || !data || b->locked != data) return INVALID;
    b->locked = NULL;
    b->busy = 0;
    return OK;
}
int WIN(GdipBitmapSetPixel, 16) GdipBitmapSetPixel(Bitmap *b, int x, int y, u32 color) {
    if (!contains_pixels(b, x, y, 1, 1)) return INVALID;
    if (b->locked) return BUSY;
    *pixel(b, x, y) = color | (b->rgb ? 0xff000000u : 0);
    return OK;
}
int WIN(GdipBitmapGetPixel, 16) GdipBitmapGetPixel(const Bitmap *b, int x, int y, u32 *out) {
    if (!b || !out || x < 0 || y < 0 || x >= b->width || y >= b->height)
        return INVALID;
    *out = *pixel(b, x, y) | (b->rgb ? 0xff000000u : 0);
    return OK;
}
int WIN(GdipDisposeImage, 4) GdipDisposeImage(Bitmap *b) {
    if (!b)
        return INVALID;
    if (b->busy)
        return BUSY;
    if (b->owns)
        free(b->pixels);
    free(b);
    return OK;
}
int WIN(GdipGetImageGraphicsContext, 8) GdipGetImageGraphicsContext(Bitmap *b, Graphics **out) {
    if (!b || !out)
        return INVALID;
    if (b->busy)
        return BUSY;
    *out = malloc(sizeof(Graphics));
    if (!*out)
        return NO_MEMORY;
    **out = (Graphics){.target = b, .smoothing = 3, .interpolation = 3, .page_unit = 1};
    b->busy = 1;
    return OK;
}
int WIN(GdipCreateFromHDC, 8) GdipCreateFromHDC(uintptr_t dc, Graphics **out) {
    if (!out)
        return INVALID;
    *out = NULL;
    if (!active())
        return UNINITIALIZED;
    int width, height;
#ifdef _M_IX86
    u32 *pixels = wxe_dc_pixels(dc, &width, &height);
    int pitch = width;
#else
    int pitch;
    u32 *pixels = wxe_dc_pixels(dc, &width, &height, &pitch);
#endif
    if (!pixels)
        return INVALID;
    Bitmap *view;
    int status = GdipCreateBitmapFromScan0(width, height, pitch * 4, ARGB32, pixels, &view);
    if (status)
        return status;
    status = GdipGetImageGraphicsContext(view, out);
    if (status) {
        GdipDisposeImage(view);
        return status;
    }
    (*out)->dc = dc;
    return OK;
}
uintptr_t __stdcall CreateDIBSection(uintptr_t, const void *, unsigned, void **, uintptr_t, unsigned);
int __stdcall DeleteObject(uintptr_t);
#ifndef _M_IX86
uintptr_t CreateCompatibleDC(uintptr_t);
uintptr_t SelectObject(uintptr_t, uintptr_t);
int DeleteDC(uintptr_t);
int SaveDC(uintptr_t);
int RestoreDC(uintptr_t, int);

// A graphics object created on a DC lends that DC and restores its state.
// For image targets use a top-down DIB so GDI never owns application memory.
int WIN(GdipGetDC, 8) GdipGetDC(Graphics *g, uintptr_t *out) {
    if (!out || !g) return INVALID;
    *out = 0;
    if (g->borrowed) return BUSY;
    Bitmap *b = g->target;
    uintptr_t dc = g->dc;
    if (dc) {
        if (!wxe_dc_valid(dc, b->pixels, b->width, b->height)) return INVALID;
        g->saved = SaveDC(dc);
        if (!g->saved) return FAILURE;
    } else {
        dc = CreateCompatibleDC(0);
        if (!dc) return NO_MEMORY;
        u32 header[10] = {40, b->width, -b->height, 0x200001};
        void *bits = NULL;
        uintptr_t bitmap = CreateDIBSection(dc, header, 0, &bits, 0, 0);
        if (!bitmap || !SelectObject(dc, bitmap)) {
            DeleteDC(dc);
            if (bitmap) DeleteObject(bitmap);
            return NO_MEMORY;
        }
        g->scratch = bitmap;
        g->bits = bits;
        for (int y = 0; y < b->height; ++y)
            for (int x = 0; x < b->width; ++x)
                g->bits[y * b->width + x] = *pixel(b, x, y);
    }
    *out = g->borrowed = dc;
    return OK;
}
int WIN(GdipReleaseDC, 8) GdipReleaseDC(Graphics *g, uintptr_t dc) {
    if (!g || !dc || dc != g->borrowed) return INVALID;
    g->borrowed = 0;
    if (g->dc) return RestoreDC(dc, g->saved) ? OK : FAILURE;
    Bitmap *b = g->target;
    int valid = wxe_dc_valid(dc, g->bits, b->width, b->height);
    if (valid) {
        for (int y = 0; y < b->height; ++y) {
            for (int x = 0; x < b->width; ++x) {
                u32 *dst = pixel(b, x, y), src = g->bits[y * b->width + x];
                // GDI color output has no alpha. Preserve untouched ARGB.
                if (*dst != src) *dst = src | 0xff000000u;
            }
        }
    }
    DeleteDC(dc);
    DeleteObject(g->scratch);
    g->scratch = 0;
    g->bits = NULL;
    return valid ? OK : FAILURE;
}
#endif
int WIN(GdipDeleteGraphics, 4) GdipDeleteGraphics(Graphics *g) {
    if (!g)
        return INVALID;
    if (g->borrowed)
        return BUSY;
    g->target->busy = 0;
    int status = OK;
    if (g->dc) {
        if (wxe_dc_valid(g->dc, g->target->pixels, g->target->width, g->target->height) && !GdiFlush())
            status = FAILURE;
        GdipDisposeImage(g->target);
    }
    free(g);
    return status;
}
int WIN(GdipSetCompositingQuality, 8) GdipSetCompositingQuality(Graphics *g, int quality) {
    if (!g || quality < 0 || quality > 4)
        return INVALID;
    if (g->borrowed) return BUSY;
    g->quality = quality;
    return OK;
}

int WIN(GdipGetCompositingQuality, 8) GdipGetCompositingQuality(Graphics *g, int *quality) {
    if (!g || !quality)
        return INVALID;
    if (g->borrowed) return BUSY;
    *quality = g->quality;
    return OK;
}

#define GRAPHICS_PROPERTY(Name, field, first, last) \
    int WIN(GdipSet##Name, 8) GdipSet##Name(Graphics *g, int value) { \
        if (!g || value < first || value > last) \
            return INVALID; \
        if (g->borrowed) return BUSY; \
        g->field = value; \
        return OK; \
    } \
    int WIN(GdipGet##Name, 8) GdipGet##Name(Graphics *g, int *out) { \
        if (!g || !out) \
            return INVALID; \
        if (g->borrowed) return BUSY; \
        *out = g->field; \
        return OK; \
    }
GRAPHICS_PROPERTY(SmoothingMode, smoothing, 0, 5)
GRAPHICS_PROPERTY(InterpolationMode, interpolation, 0, 7)
GRAPHICS_PROPERTY(CompositingMode, compositing, 0, 1)
GRAPHICS_PROPERTY(TextRenderingHint, text_hint, 0, 5)
GRAPHICS_PROPERTY(PageUnit, page_unit, 1, 6)
#undef GRAPHICS_PROPERTY

// GDI+ HighQuality and GammaCorrected blend in linear space at gamma 2.2.
// round(65535 * (channel / 255)^2.2). The weighted sum fits in 32 bits
// since a + b is at most 255 * 255. Invert by finding the nearest entry.
static const uint16_t linear[256] = {
    0, 0, 2, 4, 7, 11, 17, 24,
    32, 42, 53, 65, 79, 94, 111, 129,
    148, 169, 192, 216, 242, 270, 299, 330,
    362, 396, 432, 469, 508, 549, 591, 635,
    681, 729, 779, 830, 883, 938, 995, 1053,
    1113, 1175, 1239, 1305, 1373, 1443, 1514, 1587,
    1663, 1740, 1819, 1900, 1983, 2068, 2155, 2243,
    2334, 2427, 2521, 2618, 2717, 2817, 2920, 3024,
    3131, 3240, 3350, 3463, 3578, 3694, 3813, 3934,
    4057, 4182, 4309, 4438, 4570, 4703, 4838, 4976,
    5115, 5257, 5401, 5547, 5695, 5845, 5998, 6152,
    6309, 6468, 6629, 6792, 6957, 7124, 7294, 7466,
    7640, 7816, 7994, 8175, 8358, 8543, 8730, 8919,
    9111, 9305, 9501, 9699, 9900, 10102, 10307, 10515,
    10724, 10936, 11150, 11366, 11585, 11806, 12029, 12254,
    12482, 12712, 12944, 13179, 13416, 13655, 13896, 14140,
    14386, 14635, 14885, 15138, 15394, 15652, 15912, 16174,
    16439, 16706, 16975, 17247, 17521, 17798, 18077, 18358,
    18642, 18928, 19216, 19507, 19800, 20095, 20393, 20694,
    20996, 21301, 21609, 21919, 22231, 22546, 22863, 23182,
    23504, 23829, 24156, 24485, 24817, 25151, 25487, 25826,
    26168, 26512, 26858, 27207, 27558, 27912, 28268, 28627,
    28988, 29351, 29717, 30086, 30457, 30830, 31206, 31585,
    31966, 32349, 32735, 33124, 33514, 33908, 34304, 34702,
    35103, 35507, 35913, 36321, 36732, 37146, 37562, 37981,
    38402, 38825, 39252, 39680, 40112, 40546, 40982, 41421,
    41862, 42306, 42753, 43202, 43654, 44108, 44565, 45025,
    45487, 45951, 46418, 46888, 47360, 47835, 48313, 48793,
    49275, 49761, 50249, 50739, 51232, 51728, 52226, 52727,
    53230, 53736, 54245, 54756, 55270, 55787, 56306, 56828,
    57352, 57879, 58409, 58941, 59476, 60014, 60554, 61097,
    61642, 62190, 62741, 63295, 63851, 64410, 64971, 65535,
};

static u32 encode_channel(u32 value) {
    unsigned lo = 0, hi = 255;
    while (lo < hi) {
        unsigned mid = (lo + hi) / 2;
        if (linear[mid] < value)
            lo = mid + 1;
        else
            hi = mid;
    }
    return lo && 2 * value < (u32)linear[lo] + linear[lo - 1] ? lo - 1 : lo;
}

static u32 over(u32 fg, u32 bg, int quality) {
    u32 alpha = fg >> 24;
    if (!alpha)
        return bg;
    if (alpha == 255 || !(bg >> 24))
        return fg;
    u32 a = 255 * alpha, b = (bg >> 24) * (255 - alpha);
    u32 result = ((a + b + 127) / 255) << 24;
    int gamma = quality == 2 || quality == 3;
    for (unsigned i = 0; i < 24; i += 8) {
        u32 f = (fg >> i) & 255, back = (bg >> i) & 255;
        if (gamma && f != back) {
            u32 v = (linear[f] * a + linear[back] * b + (a + b) / 2) / (a + b);
            result |= encode_channel(v) << i;
        } else {
            result |= ((f * a + back * b + (a + b) / 2) / (a + b)) << i;
        }
    }
    return result;
}
typedef struct {
    int matrix, key, flags;
    float color[25], gray[25];
    u32 low, high;
} Adjustment;
typedef struct { Adjustment category[5]; } ImageAttributes;
int WIN(GdipCreateHBITMAPFromBitmap, 12)
    GdipCreateHBITMAPFromBitmap(const Bitmap *b, uintptr_t *out, u32 background) {
    if (!out) return INVALID;
    *out = 0;
    if (!b) return INVALID;
    if (b->locked) return BUSY;
    // Export independent, top-down rows even for a negative source stride.
    u32 header[10] = {40, (u32)b->width, (u32)-b->height, 0x200001};
    void *bits = NULL;
    uintptr_t handle = CreateDIBSection(0, header, 0, &bits, 0, 0);
    if (!handle || !bits) {
        if (handle) DeleteObject(handle);
        return NO_MEMORY;
    }
    u32 *dst = bits;
    for (int y = 0; y < b->height; ++y) {
        const u32 *src = pixel(b, 0, y);
        for (int x = 0; x < b->width; ++x)
            *dst++ = b->rgb ? src[x] | 0xff000000u : over(src[x], background, 0);
    }
    *out = handle;
    return OK;
}
#ifndef _M_IX86

int WIN(GdipCreateImageAttributes, 4) GdipCreateImageAttributes(ImageAttributes **out) {
    if (!out) return INVALID;
    *out = NULL;
    if (!active()) return UNINITIALIZED;
    ImageAttributes *a = malloc(sizeof *a);
    if (!a) return NO_MEMORY;
    for (unsigned i = 0; i < 5; ++i)
        a->category[i].matrix = a->category[i].key = 0;
    *out = a;
    return OK;
}
int WIN(GdipDisposeImageAttributes, 4) GdipDisposeImageAttributes(ImageAttributes *a) {
    if (!a) return INVALID;
    free(a);
    return OK;
}
int WIN(GdipSetImageAttributesColorMatrix, 24)
    GdipSetImageAttributesColorMatrix(ImageAttributes *a, unsigned category, int enable,
                                      const float *matrix, const float *gray, unsigned flags) {
    if (!a || category >= 5 || (enable && (!matrix || flags > 2 || (flags == 2 && !gray))))
        return INVALID;
    Adjustment *adj = &a->category[category];
    if (enable) {
        for (unsigned i = 0; i < 25; ++i) {
            adj->color[i] = matrix[i];
            if (flags == 2) adj->gray[i] = gray[i];
        }
        adj->flags = flags;
    }
    adj->matrix = enable;
    return OK;
}
int WIN(GdipSetImageAttributesColorKeys, 20)
    GdipSetImageAttributesColorKeys(ImageAttributes *a, unsigned category, int enable,
                                    u32 low, u32 high) {
    if (!a || category >= 5) return INVALID;
    Adjustment *adj = &a->category[category];
    adj->low = low;
    adj->high = high;
    adj->key = enable;
    return OK;
}
#endif
// Color keys operate on the original straight RGB. Apply any matrix
// before interpolation to avoid bleeding hidden colors into the result.
static u32 image_color(const Bitmap *src, int x, int y, const Adjustment *adj) {
    u32 c = *pixel(src,x,y) | (src->rgb ? 0xff000000u : 0);
    if (!adj) return c;
    if (adj->key) {
        int match = 1;
        for (unsigned shift = 0; shift < 24; shift += 8) {
            u32 v = (c >> shift) & 255;
            if (v < ((adj->low >> shift) & 255) || v > ((adj->high >> shift) & 255))
                match = 0;
        }
        if (match) return 0;
    }
    if (!adj->matrix) return c;
    u32 r = (c >> 16) & 255, g = (c >> 8) & 255, b = c & 255;
    int gray = r == g && g == b;
    if (gray && adj->flags == 1) return c;
    const float *m = gray && adj->flags == 2 ? adj->gray : adj->color;
    u32 result = 0;
    for (unsigned i = 0; i < 4; ++i) {
        float v = r*m[i]+g*m[5+i]+b*m[10+i]+(c>>24)*m[15+i]+255*m[20+i];
        unsigned channel = !(v > 0) ? 0 : v >= 255 ? 255 : (unsigned)(v+.5f);
        result |= channel << (i == 3 ? 24 : 16-8*i);
    }
    return result;
}

// Interpolate premultiplied samples so transparent pixels contribute
// neither hidden RGB values nor dark fringes at image boundaries.
static u32 sample(const Bitmap *src, int i, int j, int w, int h, int mode, const Adjustment *adj) {
    if (mode == 5 || (w == src->width && h == src->height))
        return image_color(src, i * src->width / w, j * src->height / h, adj);
    int sx = (int)(((2.0 * i + 1) * src->width * 128) / w) - 128;
    int sy = (int)(((2.0 * j + 1) * src->height * 128) / h) - 128;
    if (sx < 0) sx = 0;
    if (sy < 0) sy = 0;
    int x = sx >> 8, y = sy >> 8;
    int right = x + 1 < src->width ? x + 1 : x;
    int below = y + 1 < src->height ? y + 1 : y;
    u32 ax = sx & 255, ay = sy & 255;
    u32 colors[] = {image_color(src,x,y,adj), image_color(src,right,y,adj),
                    image_color(src,x,below,adj), image_color(src,right,below,adj)};
    u32 weights[] = {(256 - ax) * (256 - ay), ax * (256 - ay), (256 - ax) * ay, ax * ay};
    u32 sum = 0, r = 0, green = 0, b = 0;
    for (unsigned k = 0; k < 4; ++k) {
        u32 c = colors[k];
        u32 a = weights[k] * (c >> 24);
        sum += a;
        r += a * ((c >> 16) & 255);
        green += a * ((c >> 8) & 255);
        b += a * (c & 255);
    }
    if (!sum)
        return 0;
    return (((sum + 32768) >> 16) << 24) | (((r + sum / 2) / sum) << 16) |
           (((green + sum / 2) / sum) << 8) | ((b + sum / 2) / sum);
}

static unsigned ellipse_coverage(int x, int y, int w, int h, int mode) {
    int nx = mode == 2 || mode >= 4 ? 8 : 1;
    int ny = nx == 1 ? 1 : mode == 5 ? 8 : 4;
    int inside = 0;
    for (int j = 0; j < ny; ++j) {
        double dy = (double)(2 * (y * ny + j) + 1) / (h * ny) - 1;
        for (int i = 0; i < nx; ++i) {
            double dx = (double)(2 * (x * nx + i) + 1) / (w * nx) - 1;
            inside += dx * dx + dy * dy <= 1;
        }
    }
    return (inside * 255 + nx * ny / 2) / (nx * ny);
}

static int draw(Graphics *g, const Bitmap *src, u32 color, int x, int y, int w, int h, int ellipse, const Adjustment *adj) {
    GFX_COUNT(GS_GDIP_DRAW);
    if (src) GFX_COUNT(GS_GDIP_IMAGE);
    if (!g || w < 0 || h < 0 || w > 65535 || h > 65535)
        return INVALID;
    if (g->borrowed) return BUSY;
    Bitmap *dst = g->target;
    // A window can have closed since the caller acquired this graphics
    // object. Its non-owning bitmap view must never outlive a live DC.
    if (g->dc && !wxe_dc_valid(g->dc, dst->pixels, dst->width, dst->height))
        return INVALID;
    if (src == dst || (src && src->locked))
        return BUSY;
    if (!w || !h || x >= dst->width || y >= dst->height || x <= -w || y <= -h)
        return OK;
    if (g->dc)
        wxe_dc_dirty(g->dc);
    for (int j = y < 0 ? -y : 0; j < h && y + j < dst->height; j++) {
        for (int i = x < 0 ? -x : 0; i < w && x + i < dst->width; i++) {
            u32 *out = pixel(dst, x + i, y + j);
            u32 fg = src ? sample(src, i, j, w, h, g->interpolation, adj) : color;
            if (ellipse) {
                unsigned coverage = ellipse_coverage(i, j, w, h, g->smoothing);
                if (!coverage)
                    continue;
                fg = (fg & 0xffffff) | ((((fg >> 24) * coverage + 127) / 255) << 24);
            }
            *out = g->compositing ? (fg | (dst->rgb ? 0xff000000u : 0)) : over(fg, *out | (dst->rgb ? 0xff000000u : 0), g->quality);
        }
    }
    return OK;
}
int WIN(GdipDrawImageRectI, 24) GdipDrawImageRectI(Graphics *g, const Bitmap *b, int x, int y, int w, int h) {
    return b ? draw(g, b, 0, x, y, w, h, 0, NULL) : INVALID;
}
int WIN(GdipDrawImageI, 16) GdipDrawImageI(Graphics *g, const Bitmap *b, int x, int y) {
    return b ? draw(g, b, 0, x, y, b->width, b->height, 0, NULL) : INVALID;
}
int WIN(GdipDrawImageRectRectI, 56)
    GdipDrawImageRectRectI(Graphics *g, const Bitmap *b, int x, int y, int w, int h,
                           int sx, int sy, int sw, int sh, int unit,
                           void *attributes, void *abort_fn, void *callback_data) {
    (void)callback_data;
    if (!g || !contains_pixels(b, sx, sy, sw, sh)) return INVALID;
    if (unit != 2 || abort_fn) return UNSUPPORTED;
    const Adjustment *adj = NULL;
    if (attributes) {
#ifdef _M_IX86
        return UNSUPPORTED;
#else
        const ImageAttributes *a = attributes;
        const Adjustment *bitmap = &a->category[1];
        adj = bitmap->matrix || bitmap->key ? bitmap : &a->category[0];
#endif
    }
    if (g->target == b || b->locked) return BUSY;
    Bitmap source = {sw, sh, b->pitch, pixel(b, sx, sy), 0, 0, b->rgb, NULL};
    return draw(g, &source, 0, x, y, w, h, 0, adj);
}
#ifndef _M_IX86
static int image_coord(float value, int *out) {
    if (!(value >= -2147483648.f && value < 2147483648.f)) return 0;
    *out = (int)(value < 0 ? value-.5f : value+.5f);
    return 1;
}
int WIN(GdipDrawImageRectRect, 56)
    GdipDrawImageRectRect(Graphics *g, const Bitmap *b, float x, float y, float w, float h,
                          float sx, float sy, float sw, float sh, int unit,
                          void *attributes, void *abort_fn, void *callback_data) {
    int ix, iy, iw, ih, left, top, width, height;
    if (!image_coord(x,&ix) || !image_coord(y,&iy) || !image_coord(w,&iw) || !image_coord(h,&ih) ||
        !image_coord(sx,&left) || !image_coord(sy,&top) ||
        !image_coord(sw,&width) || !image_coord(sh,&height)) return INVALID;
    return GdipDrawImageRectRectI(g,b,ix,iy,iw,ih,left,top,width,height,unit,attributes,abort_fn,callback_data);
}
int WIN(GdipDrawImageRect, 24)
    GdipDrawImageRect(Graphics *g, const Bitmap *b, float x, float y, float w, float h) {
    if (!b) return INVALID;
    return GdipDrawImageRectRect(g,b,x,y,w,h,0,0,b->width,b->height,2,NULL,NULL,NULL);
}
#endif
int WIN(GdipFillRectangleI, 24) GdipFillRectangleI(Graphics *g, const Brush *b, int x, int y, int w, int h) {
    return b ? draw(g, NULL, b->argb, x, y, w, h, 0, NULL) : INVALID;
}
// Clearing replaces the pixels, whatever the way of compositing.
int WIN(GdipGraphicsClear, 8) GdipGraphicsClear(Graphics *g, u32 color) {
    if (!g) return INVALID;
    int kept = g->compositing;
    g->compositing = 1;
    int status = draw(g, NULL, color, 0, 0, g->target->width, g->target->height, 0, NULL);
    g->compositing = kept;
    return status;
}
typedef struct {
    u32 argb;
    float width;
} Pen;
int WIN(GdipCreatePen1, 16) GdipCreatePen1(u32 color, float width, int unit, Pen **out) {
    if (!active()) return UNINITIALIZED;
    if (!out || !(width >= 0) || unit < 0 || unit > 6 || unit == 1) return INVALID;
    *out = NULL;
    if (unit != 0 && unit != 2) return UNSUPPORTED; // pixels only, as for images
    Pen *pen = malloc(sizeof *pen);
    if (!pen) return NO_MEMORY;
    *pen = (Pen){color, width};
    *out = pen;
    return OK;
}
int WIN(GdipDeletePen, 4) GdipDeletePen(Pen *pen) {
    if (!pen) return INVALID;
    free(pen);
    return OK;
}
// One span across the line for every pixel along it, so that no pixel is
// blended twice. The last point is drawn as well.
int WIN(GdipDrawLineI, 24) GdipDrawLineI(Graphics *g, const Pen *pen, int x1, int y1, int x2, int y2) {
    if (!g || !pen) return INVALID;
    int64_t dx = (int64_t)x2 - x1, dy = (int64_t)y2 - y1;
    int64_t ax = dx < 0 ? -dx : dx, ay = dy < 0 ? -dy : dy;
    if (ax > 65534 || ay > 65534 || pen->width > 65535) return INVALID;
    int thick = pen->width < 1 ? 1 : (int)(pen->width + .5f), flat = ax >= ay;
    if (!dx || !dy)
        return flat ? draw(g, NULL, pen->argb, x1 < x2 ? x1 : x2, y1 - thick / 2, (int)ax + 1, thick, 0, NULL)
                    : draw(g, NULL, pen->argb, x1 - thick / 2, y1 < y2 ? y1 : y2, thick, (int)ay + 1, 0, NULL);
    int steps = (int)(flat ? ax : ay), side = (int)(flat ? dy : dx), status = OK;
    int along = flat ? (dx < 0 ? -1 : 1) : (dy < 0 ? -1 : 1), across = side < 0 ? -1 : 1, rest = steps / 2;
    side *= across;
    for (int i = 0, x = x1, y = y1; i <= steps && status == OK; ++i) {
        status = flat ? draw(g, NULL, pen->argb, x, y - thick / 2, 1, thick, 0, NULL)
                      : draw(g, NULL, pen->argb, x - thick / 2, y, thick, 1, 0, NULL);
        if (flat) x += along;
        else y += along;
        if ((rest -= side) < 0) {
            rest += steps;
            if (flat) y += across;
            else x += across;
        }
    }
    return status;
}

// A bitmap resource is a bitmap file without the first header.
uintptr_t __stdcall FindResourceW(uintptr_t, const u16 *, const u16 *);
uintptr_t __stdcall LoadResource(uintptr_t, uintptr_t);
u32 __stdcall SizeofResource(uintptr_t, uintptr_t);
int WIN(GdipCreateBitmapFromResource, 12) GdipCreateBitmapFromResource(uintptr_t module, const u16 *name, Bitmap **out) {
    if (!out || !name) return INVALID;
    *out = NULL;
    if (!active()) return UNINITIALIZED;
    uintptr_t found = FindResourceW(module, name, (const u16 *)2); // RT_BITMAP
    const u8 *dib = found ? (const u8 *)LoadResource(module, found) : NULL;
    u32 bytes = found ? SizeofResource(module, found) : 0, width, height, *pixels;
    if (!dib || bytes < 40 || bytes > INT32_MAX) return INVALID;
    u32 header = bmp_u32(dib), bits = dib[14] | dib[15] << 8, colors = bmp_u32(dib + 32);
    if (header < 40 || header > bytes || colors > 256) return INVALID;
    if (!colors && bits <= 8) colors = 1u << bits;
    u32 start = 14 + header + colors * 4 + (header == 40 && bmp_u32(dib + 16) == 3 ? 12 : 0);
    u8 *file = malloc(14 + (size_t)bytes);
    if (!file) return NO_MEMORY;
    __builtin_memset(file, 0, 14);
    file[0] = 'B', file[1] = 'M';
    __builtin_memcpy(file + 10, &start, 4);
    for (u32 i = 0; i < bytes; ++i) file[14 + i] = dib[i];
    int status = bmp_decode(file, 14 + bytes, MAX_SIDE, &width, &height, &pixels);
    free(file);
    if (status) return status;
    Bitmap *b = malloc(sizeof *b);
    if (!b) {
        free(pixels);
        return NO_MEMORY;
    }
    *b = (Bitmap){(int)width, (int)height, (int)width, pixels, 1, 0, 1, NULL};
    *out = b;
    return OK;
}
int WIN(GdipFillEllipseI, 24) GdipFillEllipseI(Graphics *g, const Brush *b, int x, int y, int w, int h) {
    return b ? draw(g, NULL, b->argb, x, y, w, h, 1, NULL) : INVALID;
}

// ImageCodecInfo has native-sized string and signature pointers. Keep all
// variable data in the caller's allocation on both PE architectures.
typedef struct {
    u8 clsid[16], format[16];
    const u16 *name, *dll, *description, *extensions, *mime;
    u32 flags, version, count, size;
    const u8 *signature, *mask;
} Codec;
_Static_assert(sizeof(Codec) == (sizeof(void *) == 4 ? 76 : 104), "ImageCodecInfo ABI");
typedef struct {
    Codec info;
    u16 name[16], description[4], extensions[6], mime[10];
    u8 signature[8], mask[8];
} PngCodec;
static const PngCodec png_codec = {
    .info = {
        .clsid = {6, 0xf4, 0x7c, 0x55, 4, 0x1a, 0xd3, 0x11, 0x9a, 0x73, 0, 0, 0xf8, 0x1e, 0xf3, 0x2e},
        .format = {0xaf, 0x3c, 0x6b, 0xb9, 0x28, 7, 0xd3, 0x11, 0x9d, 0x7b, 0, 0, 0xf8, 0x1e, 0xf3, 0x2e},
        .flags = 0x10007, // built-in bitmap encoder and decoder
        .version = 1, .count = 1, .size = 8,
    },
    .name = L"Built-in PNG", .description = L"PNG", .extensions = L"*.PNG", .mime = L"image/png",
    .signature = {137, 80, 78, 71, 13, 10, 26, 10},
    .mask = {255, 255, 255, 255, 255, 255, 255, 255},
};
int WIN(GdipGetImageEncodersSize, 8) GdipGetImageEncodersSize(u32 *count, u32 *size) {
    if (!active())
        return UNINITIALIZED;
    if (!count || !size)
        return INVALID;
    *count = 1;
    *size = sizeof(PngCodec);
    return OK;
}
int WIN(GdipGetImageEncoders, 12) GdipGetImageEncoders(u32 count, u32 size, PngCodec *out) {
    if (!active())
        return UNINITIALIZED;
    if (!out || count != 1 || size < sizeof *out)
        return INVALID;
    *out = png_codec;
    out->info.name = out->name;
    out->info.description = out->description;
    out->info.extensions = out->extensions;
    out->info.mime = out->mime;
    out->info.signature = out->signature;
    out->info.mask = out->mask;
    return OK;
}
int wxe_save_png(void *, const u32 *, int, int, int, int);
static int validate_encoder(const Bitmap *image, const u8 *clsid, const u32 *parameters) {
    if (!active())
        return UNINITIALIZED;
    if (!image || !clsid)
        return INVALID;
    for (unsigned i = 0; i < 16; ++i)
        if (clsid[i] != png_codec.info.clsid[i])
            return 13; // UnknownImageFormat
    return parameters && *parameters ? UNSUPPORTED : OK;
}
int WIN(GdipSaveImageToStream, 16)
    GdipSaveImageToStream(const Bitmap *image, void *stream, const u8 *clsid, const u32 *parameters) {
    if (!stream)
        return INVALID;
    int status = validate_encoder(image, clsid, parameters);
    if (status)
        return status;
    return wxe_save_png(stream, image->pixels, image->width, image->height, image->pitch, image->rgb);
}
typedef struct Stream Stream;
u32 __stdcall SHCreateStreamOnFileEx(const u16 *, u32, u32, int, Stream *, Stream **);
int wxe_finish_image_file(Stream *, int);
int WIN(GdipSaveImageToFile, 16)
    GdipSaveImageToFile(const Bitmap *image, const u16 *name, const u8 *clsid, const u32 *parameters) {
    if (!name || !*name)
        return INVALID;
    int status = validate_encoder(image, clsid, parameters);
    if (status)
        return status;
    Stream *stream;
    if (SHCreateStreamOnFileEx(name, 0x1011, 0x80, 1, NULL, &stream))
        return FAILURE;
    status = wxe_save_png(stream, image->pixels, image->width, image->height, image->pitch, image->rgb);
    if (wxe_finish_image_file(stream, !status))
        return FAILURE;
    return status;
}
int WIN(GdipLoadImageFromFile, 8) GdipLoadImageFromFile(const u16 *name, Bitmap **out) {
    if (!name || !*name || !out)
        return INVALID;
    *out = NULL;
    if (!active())
        return UNINITIALIZED;
    Stream *stream;
    u32 hr = SHCreateStreamOnFileEx(name, 0x20, 0x80, 0, NULL, &stream);
    if (hr)
        return hr == 0x80070002 || hr == 0x80070003 ? 10 : FAILURE;
    int status = GdipLoadImageFromStream(stream, out);
    wxe_finish_image_file(stream, 0);
    return status;
}
int WIN(GdipCreateBitmapFromFile, 8) GdipCreateBitmapFromFile(const u16 *name, Bitmap **out) {
    return GdipLoadImageFromFile(name, out);
}
