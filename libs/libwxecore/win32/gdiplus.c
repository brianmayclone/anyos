// SPDX-License-Identifier: MIT
// GDI+ flat API. Each startup owns a distinct token. Objects remain
// available until explicitly disposed, independently of other callers.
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
} Bitmap;
typedef struct {
    Bitmap *target;
    uintptr_t dc;
} Graphics;
enum { RGB32 = 0x22009, ARGB32 = 0x26200a, MAX_SIDE = 8192 };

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
    status = wxe_png(bytes, size, MAX_SIDE, &width, &height, &pixels);
    free(bytes);
    if (status)
        return status;
    Bitmap *b = malloc(sizeof *b);
    if (!b) {
        free(pixels);
        return NO_MEMORY;
    }
    *b = (Bitmap){width, height, width, pixels, 1, 0, 0};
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
    *b = (Bitmap){w, h, bits ? stride / 4 : w, bits ? bits : malloc(4 * w * h), !bits, 0, format == RGB32};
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
// A converted HICON owns its pixels independently of the source handle.
int gdip_copy_argb(u32 *pixels, int width, int height, void **out) {
    Bitmap view = {width, height, width, pixels, 0, 0, 0};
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
    **out = (Graphics){b, 0};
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
int WIN(GdipDeleteGraphics, 4) GdipDeleteGraphics(Graphics *g) {
    if (!g)
        return INVALID;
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
static u32 over(u32 fg, u32 bg) {
    u32 alpha = fg >> 24;
    if (!alpha)
        return bg;
    if (alpha == 255 || !(bg >> 24))
        return fg;
    u32 a = 255 * alpha, b = (bg >> 24) * (255 - alpha);
    u32 result = ((a + b + 127) / 255) << 24;
    for (unsigned i = 0; i < 24; i += 8)
        result |= ((((fg >> i) & 255) * a + ((bg >> i) & 255) * b + (a + b) / 2) / (a + b)) << i;
    return result;
}
static int draw(Graphics *g, const Bitmap *src, u32 color, int x, int y, int w, int h) {
    if (!g || w < 0 || h < 0 || w > 65535 || h > 65535)
        return INVALID;
    Bitmap *dst = g->target;
    // A window can have closed since the caller acquired this graphics
    // object. Its non-owning bitmap view must never outlive a live DC.
    if (g->dc && !wxe_dc_valid(g->dc, dst->pixels, dst->width, dst->height))
        return INVALID;
    if (src == dst)
        return BUSY;
    if (!w || !h || x >= dst->width || y >= dst->height || x <= -w || y <= -h)
        return OK;
    if (g->dc)
#ifdef _M_IX86
        wxe_dc_dirty();
#else
        wxe_dc_dirty(g->dc);
#endif
    for (int j = y < 0 ? -y : 0; j < h && y + j < dst->height; j++) {
        int sy = src ? j * src->height / h : 0;
        for (int i = x < 0 ? -x : 0; i < w && x + i < dst->width; i++) {
            u32 *out = pixel(dst, x + i, y + j);
            u32 fg = src ? *pixel(src, i * src->width / w, sy) : color;
            // The high byte of PixelFormat32bppRGB is reserved. Treat
            // both source and destination as opaque without modifying input.
            if (src && src->rgb)
                fg |= 0xff000000u;
            *out = over(fg, *out | (dst->rgb ? 0xff000000u : 0));
        }
    }
    return OK;
}
int WIN(GdipDrawImageRectI, 24) GdipDrawImageRectI(Graphics *g, const Bitmap *b, int x, int y, int w, int h) {
    return b ? draw(g, b, 0, x, y, w, h) : INVALID;
}
int WIN(GdipFillRectangleI, 24) GdipFillRectangleI(Graphics *g, const Brush *b, int x, int y, int w, int h) {
    return b ? draw(g, NULL, b->argb, x, y, w, h) : INVALID;
}
