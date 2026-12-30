// SPDX-License-Identifier: MIT
// GDI+ flat API. Each startup owns a distinct token. Objects remain
// available until explicitly disposed, independently of other callers.
#include "../graphics_stats.h"
#include "dispatcher.h"
#include "gdiplus_types.h"
#include "gdiplus/emfplus.h"
#ifndef _M_IX86
int wxe_read_image(void *, u8 **, u32 *);
u32 *wxe_dc_pixels(uintptr_t, int *, int *, int *);
int wxe_dc_valid(uintptr_t, const u32 *, u32, u32);
int GdiFlush(void);
#endif
int wxe_png_stream(const u8 *, u32, u32, u32 *, u32 *, u32 **);
void wxe_dc_begin(uintptr_t);
void wxe_dc_end(uintptr_t);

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
int gdip_active(void) { return active(); }
int WIN(GdiplusNotificationHook, 4) GdiplusNotificationHook(uintptr_t *out) {
    if (!out) return INVALID;
    lock_sessions();
    int enabled = suppressed != 0;
    u32 token = enabled ? reserve(loops, LOOP) : 0;
    unlock_sessions();
    *out = token;
    return !enabled ? UNINITIALIZED : token ? OK : NO_MEMORY;
}
void WIN(GdiplusNotificationUnhook, 4) GdiplusNotificationUnhook(uintptr_t token) {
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
        hooks[0] = manual && token ? (uintptr_t)GdiplusNotificationHook : 0;
        hooks[1] = manual && token ? (uintptr_t)GdiplusNotificationUnhook : 0;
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
    status = (bmp ? bmp_decode : wxe_png_stream)(bytes, size, MAX_SIDE, &width, &height, &pixels);
    Bitmap about = {0};
    gp_image_about(bytes, size, &about);
    free(bytes);
    if (status)
        return status;
    Bitmap *b = malloc(sizeof *b);
    if (!b) {
        free(pixels);
        return NO_MEMORY;
    }
    *b = (Bitmap){.width = width, .height = height, .pitch = width, .pixels = pixels, .owns = 1, .rgb = bmp,
                  .dpi_x = about.dpi_x, .dpi_y = about.dpi_y, .raw = about.raw};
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
        return gp_bitmap_convert(w, h, stride, format, bits, out);
    if (bits && ((stride & 3) || (stride > -4 * w && stride < 4 * w) || stride > INT32_MAX / h ||
                 stride < -(INT32_MAX / h)))
        return INVALID;
    Bitmap *b = malloc(sizeof *b);
    if (!b)
        return NO_MEMORY;
    *b = (Bitmap){.width = w, .height = h, .pitch = bits ? stride / 4 : w, .pixels = bits ? bits : malloc(4 * w * h),
                  .owns = !bits, .rgb = format == RGB32};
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
    if (!b || !out)
        return INVALID;
#ifndef _M_IX86
    if (b->meta) return gp_meta_clone(b, out);
#endif
    int status = GdipCreateBitmapFromScan0(b->width, b->height, 0, b->rgb ? RGB32 : ARGB32, NULL, out);
    if (!status)
        for (int y = 0; y < b->height; y++)
            __builtin_memcpy(pixel(*out, 0, y), pixel(b, 0, y), b->width * 4);
    if (!status) {
        (*out)->dpi_x = b->dpi_x, (*out)->dpi_y = b->dpi_y;
        (*out)->format = b->format, (*out)->raw = b->raw;
        gp_palette_copy(b, *out);
    }
    return status;
}
#ifdef _M_IX86
u32 *wxe_bitmap_snapshot(u32, int *, int *, int *);
u32 __stdcall GetLastError(void);
#else
const u32 *wxe_bitmap_pixels(uintptr_t, int *, int *, int *);
#endif
int WIN(GdipCreateBitmapFromHBITMAP, 12)
    GdipCreateBitmapFromHBITMAP(uintptr_t handle, uintptr_t palette, Bitmap **out) {
    if (!out)
        return INVALID;
    *out = NULL;
    if (palette)
        return UNSUPPORTED;
#ifdef _M_IX86
    if (!active()) return UNINITIALIZED;
    // The PE32 bitmap table lends no raw pointers. Take ownership of a
    // top-down copy so deleting or modifying the HBITMAP cannot affect us.
    int width, height, mono;
    u32 *bits = wxe_bitmap_snapshot(handle, &width, &height, &mono);
    if (!bits) return GetLastError() == 8 ? NO_MEMORY : INVALID;
    int status = GdipCreateBitmapFromScan0(width, height, width * 4, RGB32, bits, out);
    if (status) free(bits);
    else {
        for (int i = 0; i < width * height; ++i) bits[i] |= 0xff000000u;
        (*out)->owns = 1;
    }
#else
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
#endif
    return status;
}
// A converted HICON owns its pixels independently of the source handle.
int gdip_copy_argb(u32 *pixels, int width, int height, void **out) {
    Bitmap view = {.width = width, .height = height, .pitch = width, .pixels = pixels};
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
    *out = b->meta ? 2 : 1; // ImageTypeMetafile, ImageTypeBitmap
    return OK;
}
int WIN(GdipGetImageDimension, 12) GdipGetImageDimension(const Bitmap *b, float *w, float *h) {
    if (!b || !w || !h) return INVALID;
#ifndef _M_IX86
    if (b->meta) return gp_meta_size(b, w, h);
#endif
    *w = (float)b->width;
    *h = (float)b->height;
    return OK;
}
int WIN(GdipGetImagePixelFormat, 8) GdipGetImagePixelFormat(const Bitmap *b, int *out) {
    if (!b || !out) return INVALID;
    *out = b->format ? b->format : b->rgb ? RGB32 : ARGB32;
    return OK;
}
static int contains_pixels(const Bitmap *b, int x, int y, int w, int h) {
    return b && b->pixels && x >= 0 && y >= 0 && w > 0 && h > 0 &&
           x <= b->width - w && y <= b->height - h;
}
int WIN(GdipBitmapLockBits, 20)
    GdipBitmapLockBits(Bitmap *b, const int *area, unsigned flags, int format, BitmapData *out) {
    if (!b || !out || !(flags & 3)) return INVALID;
    if (b->busy) return BUSY;
    int x = area ? area[0] : 0, y = area ? area[1] : 0;
    int w = area ? area[2] : b->width, h = area ? area[3] : b->height;
    if (!contains_pixels(b, x, y, w, h)) return INVALID;
    if (flags & ~3u || format != (b->rgb ? RGB32 : ARGB32)) {
        int status = gp_lock_converted(b, x, y, w, h, flags, format, out);
        if (!status) b->locked = out, b->busy = 1;
        return status;
    }
    // Direct access retains the original row pitch, even for cropped or
    // bottom-up storage. Only the matching lock may release the bitmap.
    *out = (BitmapData){w, h, b->pitch * 4, format, pixel(b, x, y), 0};
    b->locked = out;
    b->busy = 1;
    return OK;
}
int WIN(GdipBitmapUnlockBits, 8) GdipBitmapUnlockBits(Bitmap *b, BitmapData *data) {
    if (!b || !data || b->locked != data) return INVALID;
    if (b->converted) gp_unlock_converted(b, data);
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
    if (b->palette)
        free(b->palette);
#ifndef _M_IX86
    if (b->meta) gp_meta_free(b->meta);
#endif
    free(b);
    return OK;
}
int WIN(GdipGetImageGraphicsContext, 8) GdipGetImageGraphicsContext(Bitmap *b, Graphics **out) {
    if (!b || !out)
        return INVALID;
    if (b->busy)
        return BUSY;
#ifndef _M_IX86
    if (b->meta && !b->meta->ready) return NO_MEMORY; // as Windows answers
#endif
    *out = malloc(sizeof(Graphics));
    if (!*out)
        return NO_MEMORY;
#ifndef _M_IX86
    if (b->meta) b->meta->ready = 0;
#endif
    **out = (Graphics){.target = b};
    gp_state_init(&(*out)->state);
    b->busy = 1;
    return OK;
}
int __stdcall GetDeviceCaps(uintptr_t, int);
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
    int metric = !pixels && GetDeviceCaps(dc, 88);
    if (!pixels && !metric)
        return INVALID;
    if (metric)
        width = height = pitch = 1;
    Bitmap *view;
    int status = GdipCreateBitmapFromScan0(width, height, pitch * 4, ARGB32, pixels, &view);
    if (status)
        return status;
    status = GdipGetImageGraphicsContext(view, out);
    if (status) {
        GdipDisposeImage(view);
        return status;
    }
    (*out)->private_target = metric;
    if (!metric)
        (*out)->dc = dc;
    return OK;
}
uintptr_t __stdcall CreateDIBSection(uintptr_t, const void *, unsigned, void **, uintptr_t, unsigned);
int __stdcall DeleteObject(uintptr_t);
uintptr_t __stdcall CreateCompatibleDC(uintptr_t);
uintptr_t __stdcall SelectObject(uintptr_t, uintptr_t);
int __stdcall DeleteDC(uintptr_t);

// Only bitmap targets use a temporary top-down DIB. The caller retains
// ownership of the original storage, including any padding between rows.
int gp_image_dc(Graphics *g, uintptr_t *out) {
    Bitmap *b = g->target;
    uintptr_t dc = CreateCompatibleDC(0);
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
    *out = g->borrowed = dc;
    return OK;
}
int gp_release_image_dc(Graphics *g) {
    uintptr_t dc = g->borrowed;
    g->borrowed = 0;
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

#ifndef _M_IX86
int SaveDC(uintptr_t);
int RestoreDC(uintptr_t, int);

// A graphics object created on a DC lends that DC and restores its state.
// For image targets use a top-down DIB so GDI never owns application memory.
int WIN(GdipGetDC, 8) GdipGetDC(Graphics *g, uintptr_t *out) {
    if (!out || !g) return INVALID;
    *out = 0;
    if (g->borrowed) return BUSY;
    Bitmap *b = g->target;
    if (b->meta) { // What GDI draws becomes part of the file.
        int status = gp_meta_state(g, PLUS_GET_DC, 0, NULL, 0);
        if (!status) *out = g->borrowed = b->meta->dc;
        return status;
    }
    uintptr_t dc = g->dc;
    if (dc) {
        if (!wxe_dc_valid(dc, b->pixels, b->width, b->height)) return INVALID;
        g->saved = SaveDC(dc);
        if (!g->saved) return FAILURE;
    } else {
        return gp_image_dc(g, out);
    }
    *out = g->borrowed = dc;
    return OK;
}
int WIN(GdipReleaseDC, 8) GdipReleaseDC(Graphics *g, uintptr_t dc) {
    if (!g || !dc || dc != g->borrowed) return INVALID;
    if (!g->target->meta && !g->dc) return gp_release_image_dc(g);
    g->borrowed = 0;
    if (g->target->meta) return OK;
    return RestoreDC(dc, g->saved) ? OK : FAILURE;
}
#endif
int WIN(GdipDeleteGraphics, 4) GdipDeleteGraphics(Graphics *g) {
    if (!g)
        return INVALID;
    if (g->borrowed)
        return BUSY;
    g->target->busy = 0;
    int status = OK;
#ifndef _M_IX86
    if (g->target->meta) status = gp_meta_finish(g);
#endif
    if (g->dc) {
        wxe_dc_end(g->dc);
        if (wxe_dc_valid(g->dc, g->target->pixels, g->target->width, g->target->height) && !GdiFlush())
            status = FAILURE;
        GdipDisposeImage(g->target);
    } else if (g->private_target) {
        GdipDisposeImage(g->target);
    }
    gdip_release_window(g);
    gp_state_free(&g->state);
    free(g);
    return status;
}
// Color times alpha plus the background, which counts as opaque. The alpha
// value of the image stays, so AlphaBlend can use the result.
static u32 flatten(u32 color, u32 background) {
    u32 alpha = color >> 24, out = alpha << 24;
    for (unsigned i = 0; i < 24; i += 8)
        out |= ((color >> i & 255) * alpha + (background >> i & 255) * (255 - alpha) + 127) / 255 << i;
    return out;
}
int WIN(GdipCreateHBITMAPFromBitmap, 12)
    GdipCreateHBITMAPFromBitmap(const Bitmap *b, uintptr_t *out, u32 background) {
    if (!out) return INVALID;
    *out = 0;
    if (!b || !b->pixels) return INVALID;
    if (b->locked) return BUSY;
    // Windows stores the rows from bottom to top, and programs that read the
    // pixels of the section themselves rely on it. PE32 has top-down sections
    // only, and its GetObject does not hand out their address.
    int up = sizeof(void *) == 8;
    u32 header[10] = {40, (u32)b->width, (u32)(up ? b->height : -b->height), 0x200001};
    void *bits = NULL;
    uintptr_t handle = CreateDIBSection(0, header, 0, &bits, 0, 0);
    if (!handle || !bits) {
        if (handle) DeleteObject(handle);
        return NO_MEMORY;
    }
    u32 *dst = bits;
    for (int y = 0; y < b->height; ++y) {
        const u32 *src = pixel(b, 0, up ? b->height - 1 - y : y);
        for (int x = 0; x < b->width; ++x)
            *dst++ = b->rgb ? src[x] | 0xff000000u : flatten(src[x], background);
    }
    *out = handle;
    return OK;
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
    *b = (Bitmap){.width = (int)width, .height = (int)height, .pitch = (int)width, .pixels = pixels, .owns = 1, .rgb = 1};
    *out = b;
    return OK;
}
typedef struct Stream Stream;
u32 __stdcall SHCreateStreamOnFileEx(const u16 *, u32, u32, int, Stream *, Stream **);
int wxe_finish_image_file(Stream *, int);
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

// Before anything is drawn: the window behind a DC can have closed since the
// program acquired the graphics object.
int gp_begin_draw(Graphics *g) {
    GFX_COUNT(GS_GDIP_DRAW);
    if (!g->dc) return 1;
    if (!wxe_dc_valid(g->dc, g->target->pixels, g->target->width, g->target->height)) return 0;
    wxe_dc_begin(g->dc);
    return 1;
}
