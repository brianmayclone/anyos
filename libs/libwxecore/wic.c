// SPDX-License-Identifier: MIT
// Win64 WIC in-memory bitmaps. Sources may be foreign COM objects.
// Keep locks alive independently of the caller's reference to a bitmap.
#include "graphics_stats.h"
#include <stdint.h>
#include <stddef.h>

typedef uint32_t Hr;
typedef struct { uint32_t a; uint16_t b, c; uint8_t d[8]; } Guid;
typedef struct { int x, y, w, h; } Rect;
typedef struct { const void *const *v; unsigned refs; } Object;
typedef struct {
    Object base;
    Guid format;
    unsigned width, height, stride, bpp;
    double dpi_x, dpi_y;
    int locks;
    uint8_t pixels[];
} Bitmap;
typedef struct {
    Object base;
    Bitmap *owner;
    Rect rect;
    unsigned writing;
} Lock;
typedef struct { Object base; Bitmap *frame; } Decoder;

// The PE32 unit is built with -mrtd, so that all methods are __stdcall and
// remove their arguments. A method without an implementation must then know
// how many 32-bit words it receives, counting the object.
#ifdef _M_IX86
#define IMPORT extern
#define NATIVE __cdecl
#define WIC_EXPORT(name, bytes) __pragma(comment(linker, "/export:" #name "=_" #name "@" #bytes))
#else
#define IMPORT __declspec(dllimport)
#define NATIVE
#define WIC_EXPORT(name, bytes) __declspec(dllexport)
#endif
IMPORT uintptr_t GetProcessHeap(void);
IMPORT void *HeapAlloc(uintptr_t, unsigned, size_t);
IMPORT int HeapFree(uintptr_t, unsigned, void *);

enum {
    POINTER = 0x80004003u, INVALID = 0x80070057u, NO_INTERFACE = 0x80004002u,
    MEMORY = 0x8007000eu, FORMAT = 0x88982f80u, SMALL = 0x88982f8cu,
    LOCKED = 0x88982f0du, MAX_BYTES = 64 * 1024 * 1024
};
static const Guid unknown = {0,0,0,{0xc0,0,0,0,0,0,0,0x46}};
static const Guid factory = {0xec5ec8a9,0xc395,0x4314,{0x9c,0x77,0x54,0xd7,0xa9,0x35,0xff,0x70}};
static const Guid decoder_id = {0x9edde9e7,0x8dee,0x47ea,{0x99,0xdf,0xe6,0xfa,0xf2,0xed,0x44,0xbf}};
static const Guid frame_id = {0x3b16811b,0x6a43,0x4ec9,{0xa8,0x13,0x3d,0x93,0x0c,0x13,0xb9,0x40}};
static const void *const decoder_methods[14], *const frame_methods[11];
static const void *const factory_methods[28], *const bitmap_methods[11], *const lock_methods[7];
static int same(const Guid *a, const Guid *b) {
    for (unsigned i = 0; i < sizeof *a; ++i)
        if (((const uint8_t *)a)[i] != ((const uint8_t *)b)[i]) return 0;
    return 1;
}
static int wic_id(const Guid *id, unsigned type) {
    const Guid iid = {type,0xa8f2,0x4877,{0xba,0x0a,0xfd,0x2b,0x66,0x45,0xfb,0x94}};
    return same(id, &iid);
}
// Eight bits per channel, in BGR or RGB order. Alpha is absent (0),
// straight (1) or premultiplied (2).
typedef struct { uint8_t size, alpha, rgb; } Layout;
static Layout layout(const Guid *id) {
    static const Guid base = {0x6fddc324,0x4e03,0x4bfe,{0xb1,0x85,0x3d,0x77,0x76,0x8d,0xc9,0}};
    static const Guid rgbx = {0xd98c6b95,0x3efe,0x47d6,{0xbb,0x25,0xeb,0x17,0x48,0xab,0x0c,0xf1}};
    static const Guid rgba = {0xf5c7ad2d,0x6a8d,0x43dd,{0xa7,0xa8,0xa2,0x99,0x35,0x26,0x1a,0xe9}};
    static const Guid prgba = {0x3cc4a650,0xa527,0x4d37,{0xa9,0x16,0x31,0x42,0xc7,0xeb,0xed,0xba}};
    if (same(id, &rgbx)) return (Layout){4, 0, 1};
    if (same(id, &rgba)) return (Layout){4, 1, 1};
    if (same(id, &prgba)) return (Layout){4, 2, 1};
    Guid family = *id;
    family.d[7] = 0;
    unsigned type = id->d[7];
    if (!same(&family, &base) || type < 12 || type > 16) return (Layout){0};
    if (type < 14) return (Layout){3, 0, type == 13};
    return (Layout){4, (uint8_t)(type - 14), 0};
}
static unsigned pixel_size(const Guid *id) { return layout(id).size; }
static void *create(const void *const *methods, size_t bytes) {
    Object *o = HeapAlloc(GetProcessHeap(), 8, bytes);
    if (o) { o->v = methods; o->refs = 1; }
    return o;
}
static unsigned retain(Object *o) { return __atomic_add_fetch(&o->refs, 1, __ATOMIC_RELAXED); }
static void unlock(Bitmap *b, unsigned writing) {
    if (writing) __atomic_store_n(&b->locks, 0, __ATOMIC_RELEASE);
    else __atomic_sub_fetch(&b->locks, 1, __ATOMIC_RELEASE);
}
static void stage_close(Object *);
static unsigned release(Object *o) {
    unsigned n = __atomic_sub_fetch(&o->refs, 1, __ATOMIC_ACQ_REL);
    if (n) return n;
    stage_close(o);
    if (o->v == decoder_methods)
        release(&((Decoder *)o)->frame->base);
    if (o->v == lock_methods) {
        Lock *l = (Lock *)o;
        unlock(l->owner, l->writing);
        release(&l->owner->base);
    }
    HeapFree(GetProcessHeap(), 0, o);
    return 0;
}
static int stage_id(Object *, const Guid *);
static int info_id(Object *, const Guid *);
static Hr query(Object *o, const Guid *id, void **out) {
    if (!out) return POINTER;
    *out = NULL;
    if (!id) return INVALID;
    if (!same(id, &unknown) && !(o->v == factory_methods && same(id, &factory)) &&
        !(o->v == bitmap_methods && (wic_id(id, 0x120) || wic_id(id, 0x121))) &&
        !(o->v == decoder_methods && same(id, &decoder_id)) &&
        !(o->v == frame_methods && (wic_id(id, 0x120) || same(id, &frame_id))) &&
        !(o->v == lock_methods && wic_id(id, 0x123)) && !stage_id(o, id) && !info_id(o, id)) return NO_INTERFACE;
    retain(o);
    *out = o;
    return 0;
}
static Hr unsupported(void) {
    GFX_COUNT(GS_WIC_UNSUPPORTED);
    return 0x80004001u;
}
#pragma clang diagnostic push
#pragma clang diagnostic ignored "-Wunused-parameter"
#ifdef _M_IX86
typedef uint32_t W;
static Hr no1(W a) { return unsupported(); }
static Hr no2(W a, W b) { return unsupported(); }
static Hr no3(W a, W b, W c) { return unsupported(); }
static Hr no4(W a, W b, W c, W d) { return unsupported(); }
static Hr no5(W a, W b, W c, W d, W e) { return unsupported(); }
static Hr no6(W a, W b, W c, W d, W e, W f) { return unsupported(); }
static Hr no7(W a, W b, W c, W d, W e, W f, W g) { return unsupported(); }
#define NO(n) no##n
#else
#define NO(n) unsupported
#endif
static Hr palette(Object *o, void *out) { return 0x88982f45u; }
// What a file without the optional parts reports.
static Hr no_thumbnail(Object *o, void **out) { return 0x88982f44u; }
static Hr no_metadata(Object *o, void **out) { return 0x88982f81u; }
static Hr no_contexts(Object *o, unsigned count, void **contexts, unsigned *actual) {
    if (!actual) return INVALID;
    *actual = 0;
    return 0;
}
#pragma clang diagnostic pop
static Hr size(Bitmap *b, unsigned *w, unsigned *h) {
    if (!w || !h) return POINTER;
    *w = b->width; *h = b->height;
    return 0;
}
static Hr format(Bitmap *b, Guid *id) {
    if (!id) return POINTER;
    *id = b->format;
    return 0;
}
static Hr dpi(Bitmap *b, double *x, double *y) {
    if (!x || !y) return POINTER;
    *x = b->dpi_x; *y = b->dpi_y;
    return 0;
}
static Hr set_dpi(Bitmap *b, double x, double y) {
    // Zero is valid, programs use it for an image without a resolution.
    if (!(x >= 0 && y >= 0 && __builtin_isfinite(x) && __builtin_isfinite(y))) return INVALID;
    b->dpi_x = x; b->dpi_y = y;
    return 0;
}
static Hr region(Bitmap *b, const Rect *r, Rect *out) {
    *out = r ? *r : (Rect){0,0,(int)b->width,(int)b->height};
    return out->x < 0 || out->y < 0 || out->w < 1 || out->h < 1 ||
        (unsigned)out->x + (unsigned)out->w > b->width ||
        (unsigned)out->y + (unsigned)out->h > b->height ? INVALID : 0;
}
static int acquire(Bitmap *b, int writing) {
    int old = __atomic_load_n(&b->locks, __ATOMIC_RELAXED);
    do {
        if (old < 0 || (writing && old) || old == INT32_MAX) return 0;
    } while (!__atomic_compare_exchange_n(&b->locks, &old, writing ? -1 : old + 1,
                                         0, __ATOMIC_ACQUIRE, __ATOMIC_RELAXED));
    return 1;
}
static uint8_t *first(Bitmap *b, Rect r) {
    return b->pixels + r.y*b->stride + r.x*b->bpp;
}
static void rows(uint8_t *dst, unsigned pitch, const uint8_t *src, unsigned stride,
                 unsigned row, unsigned height) {
    for (unsigned y = 0; y < height; ++y)
        for (unsigned x = 0; x < row; ++x) dst[y*pitch+x] = src[y*stride+x];
}
static Hr copy(Bitmap *b, const Rect *rect, unsigned stride, unsigned cap, uint8_t *dst) {
    Rect r;
    if (!dst || region(b, rect, &r)) return INVALID;
    unsigned row = r.w*b->bpp;
    if (stride < row) return INVALID;
    if ((uint64_t)stride*(r.h-1) + row > cap) return SMALL;
    if (!acquire(b, 0)) return LOCKED;
    rows(dst, stride, first(b,r), b->stride, row, r.h);
    unlock(b, 0);
    return 0;
}
static Hr lock_bitmap(Bitmap *b, const Rect *r, unsigned flags, Lock **out) {
    if (!out) return POINTER;
    *out = NULL;
    Rect area;
    if (!flags || flags > 3 || region(b,r,&area)) return INVALID;
    int writing = flags & 2;
    if (!acquire(b, writing)) return LOCKED;
    Lock *l = create(lock_methods, sizeof *l);
    if (!l) { unlock(b, writing); return MEMORY; }
    retain(&b->base);
    l->owner = b; l->rect = area; l->writing = writing;
    *out = l;
    return 0;
}
static Hr lock_size(Lock *l, unsigned *w, unsigned *h) {
    if (!w || !h) return POINTER;
    *w = l->rect.w; *h = l->rect.h;
    return 0;
}
static Hr lock_stride(Lock *l, unsigned *out) {
    if (!out) return POINTER;
    *out = l->owner->stride;
    return 0;
}
static Hr lock_data(Lock *l, unsigned *bytes, uint8_t **out) {
    if (!bytes || !out) return POINTER;
    Bitmap *b = l->owner;
    *bytes = (l->rect.h-1)*b->stride + l->rect.w*b->bpp;
    *out = first(b,l->rect);
    return 0;
}
static Hr lock_format(Lock *l, Guid *id) { return format(l->owner,id); }
static Hr bitmap(Object *f, unsigned w, unsigned h, const Guid *id, unsigned cache, Bitmap **out) {
    (void)f;
    if (!out) return POINTER;
    *out = NULL;
    if (!id || !w || !h || cache > 2) return INVALID;
    unsigned bpp = pixel_size(id);
    if (!bpp) return FORMAT;
    if (w > MAX_BYTES/bpp) return MEMORY;
    unsigned stride = (w*bpp+3u)&~3u;
    if (h > MAX_BYTES/stride) return MEMORY;
    Bitmap *b = create(bitmap_methods, sizeof *b + h*stride);
    if (!b) return MEMORY;
    b->width = w; b->height = h; b->bpp = bpp; b->stride = stride; b->format = *id;
    b->dpi_x = b->dpi_y = 96;
    *out = b;
    return 0;
}
static Hr from_memory(Object *f, unsigned w, unsigned h, const Guid *id, unsigned stride,
                      unsigned cap, const uint8_t *buf, Bitmap **out) {
    if (!out) return POINTER;
    *out = NULL;
    if (!buf || !id || !w || !h) return INVALID;
    uint64_t row = (uint64_t)pixel_size(id)*w;
    if (!row) return FORMAT;
    if (stride < row || (uint64_t)stride*(h-1)+row > cap) return INVALID;
    Hr hr = bitmap(f,w,h,id,2,out);
    if (!hr) rows((*out)->pixels,(*out)->stride,buf,stride,(unsigned)row,h);
    return hr;
}
static void convert_row(Layout from, Layout to, const uint8_t *p, uint8_t *q, unsigned n) {
    for (; n; --n, p += from.size, q += to.size) {
        unsigned a = from.alpha ? p[3] : 255;
        for (unsigned i = 0; i < 3; ++i) {
            unsigned v = p[from.rgb == to.rgb ? i : 2-i];
            if (from.alpha == 2 && to.alpha != 2) v = a ? (255*v+a/2)/a : 0;
            if (from.alpha != 2 && to.alpha == 2) v = (v*a+127)/255;
            q[i] = v > 255 ? 255 : (uint8_t)v;
        }
        if (to.size == 4) q[3] = to.alpha ? (uint8_t)a : 255;
    }
}
#define CALL(o,i,...) ((Hr (*)(Object *, __VA_ARGS__))(o)->v[i])
static Hr convert(Object *source, const Guid *dest, unsigned cache, Bitmap **out) {
    if (!out) return POINTER;
    *out = NULL;
    if (!source || cache > 2) return INVALID;
    unsigned w, h;
    Guid src;
    Hr hr = CALL(source,3,unsigned *,unsigned *)(source,&w,&h);
    if (!hr) hr = CALL(source,4,Guid *)(source,&src);
    if (hr) return hr;
    if (!dest) dest = &src;
    unsigned bpp = pixel_size(&src);
    if (!bpp || !pixel_size(dest)) return FORMAT;
    if (w > MAX_BYTES/bpp) return MEMORY;
    Bitmap *b;
    hr = bitmap(NULL,w,h,dest,cache,&b);
    if (hr) return hr;
    double xdpi, ydpi;
    if (!CALL(source,5,double *,double *)(source,&xdpi,&ydpi))
        set_dpi(b,xdpi,ydpi);
    unsigned pitch = w*bpp;
    Layout from = layout(&src), to = layout(dest);
    uint8_t *row = HeapAlloc(GetProcessHeap(),0,pitch);
    if (!row) { release(&b->base); return MEMORY; }
    for (unsigned y = 0; y < h; ++y) {
        Rect rect = {0,(int)y,(int)w,1};
        hr = CALL(source,7,Rect *,unsigned,unsigned,uint8_t *)(source,&rect,pitch,pitch,row);
        if (hr) break;
        convert_row(from, to, row, b->pixels + y*b->stride, w);
    }
    HeapFree(GetProcessHeap(),0,row);
    if (hr) release(&b->base);
    else *out = b;
    return hr;
}
static Hr from_source(Object *f, Object *source, unsigned cache, Bitmap **out) {
    (void)f;
    return convert(source,NULL,cache,out);
}
static const void *const bitmap_methods[] = {
    query, retain, release, size, format, dpi, palette, copy, lock_bitmap, NO(2), set_dpi
};
#include "wic_transform.h"
static const void *const lock_methods[] = {
    query, retain, release, lock_size, lock_stride, lock_data, lock_format
};
// Use the same bounded stream reader and PNG implementation as GDI+.
// Only publish an immutable frame after the complete image has decoded.
int NATIVE wxe_read_image(void *, uint8_t **, unsigned *);
int NATIVE wxe_png(const uint8_t *, unsigned, unsigned, unsigned *, unsigned *, unsigned **);
void NATIVE free(void *);
static Hr decoder_from_stream(Object *f, void *stream, const Guid *vendor, unsigned cache,
                              Decoder **out) {
    static const Guid microsoft = {0xf0e749ca,0xedef,0x4589,{0xa7,0x3a,0xee,0x0e,0x62,0x6a,0x2a,0x2b}};
    static const Guid bgra = {0x6fddc324,0x4e03,0x4bfe,{0xb1,0x85,0x3d,0x77,0x76,0x8d,0xc9,15}};
    if (!out) return POINTER;
    *out = NULL;
    GFX_COUNT(GS_WIC_DECODE);
    if (!stream || cache > 1) return INVALID;
    if (vendor && !same(vendor, &microsoft)) return 0x88982f50u;
    uint8_t *bytes;
    unsigned n, w, h, *pixels;
    int status = wxe_read_image(stream, &bytes, &n);
    if (status) return status == 3 ? MEMORY : 0x88982f72u;
    status = wxe_png(bytes, n, 8192, &w, &h, &pixels);
    HeapFree(GetProcessHeap(), 0, bytes);
    if (status) return status == 3 ? MEMORY : 0x88982f07u;
    Bitmap *frame;
    Hr hr = from_memory(f,w,h,&bgra,w*4,w*h*4,(const uint8_t *)pixels,&frame);
    free(pixels);
    if (hr) return hr;
    frame->base.v = frame_methods;
    Decoder *decoder = create(decoder_methods,sizeof *decoder);
    if (!decoder) { release(&frame->base); return MEMORY; }
    decoder->frame = frame;
    GFX_COUNT(GS_WIC_DECODED);
    *out = decoder;
    return 0;
}
static Hr container_format(Decoder *decoder, Guid *id) {
    (void)decoder;
    if (!id) return POINTER;
    *id = (Guid){0x1b7cfaf4,0x713f,0x473c,{0xbb,0xcd,0x61,0x37,0x42,0x5f,0xae,0xaf}};
    return 0;
}
static Hr frame_count(Decoder *decoder, unsigned *out) {
    (void)decoder;
    if (!out) return POINTER;
    *out = 1;
    return 0;
}
static Hr get_frame(Decoder *decoder, unsigned index, Bitmap **out) {
    if (!out) return POINTER;
    *out = NULL;
    if (index) return 0x88982f62u;
    retain(&decoder->frame->base);
    *out = decoder->frame;
    return 0;
}
#include "wic_info.h"
static const void *const decoder_methods[] = {
    query, retain, release, NO(3), NO(3), container_format, decoder_info,
    palette, no_metadata, no_metadata, no_contexts, no_thumbnail, frame_count, get_frame
};
static const void *const frame_methods[] = {
    query, retain, release, size, format, dpi, palette, copy, no_metadata, no_contexts, no_thumbnail
};
// GDI exposes its logical first row and a signed pitch in pixels.
extern const uint32_t *NATIVE wxe_bitmap_pixels(uintptr_t, int *, int *, int *);
static Hr from_hbitmap(Object *factory, uintptr_t handle, uintptr_t palette_handle,
                       unsigned alpha, Bitmap **out) {
    if (!out) return POINTER;
    *out = NULL;
    GFX_COUNT(GS_WIC_HBITMAP);
    if (alpha > 2 || !handle) return INVALID;
    if (palette_handle) return unsupported();
    int width, height, pitch;
    const uint32_t *bits = wxe_bitmap_pixels(handle,&width,&height,&pitch);
    if (!bits || width <= 0 || height <= 0) return INVALID;
    Guid format = {0x6fddc324,0x4e03,0x4bfe,{0xb1,0x85,0x3d,0x77,0x76,0x8d,0xc9,15}};
    format.d[7] = alpha == 2 ? 14 : 15 + alpha;
    Bitmap *copy;
    Hr hr = bitmap(factory,width,height,&format,2,&copy);
    if (hr) return hr;
    for (int y = 0; y < height; ++y) {
        const uint32_t *row = bits + (ptrdiff_t)y * pitch;
        uint32_t *dst = (uint32_t *)(copy->pixels + y * copy->stride);
        for (int x = 0; x < width; ++x)
            dst[x] = row[x] | (alpha == 2 ? 0xff000000u : 0);
    }
    *out = copy;
    return 0;
}
// The colour plane of an icon already has its transparency in the alpha channel.
int __stdcall GetIconInfo(uintptr_t, void *);
int __stdcall DeleteObject(uintptr_t);
static Hr from_hicon(Object *factory, uintptr_t icon, Bitmap **out) {
    if (!out) return POINTER;
    *out = NULL;
    GFX_COUNT(GS_WIC_HICON);
    struct { unsigned icon, x, y; uintptr_t mask, color; } info;
    if (!icon || !GetIconInfo(icon, &info)) return 0x8007057au; // ERROR_INVALID_CURSOR_HANDLE
    Hr hr = from_hbitmap(factory, info.color, 0, 0, out);
    DeleteObject(info.mask);
    DeleteObject(info.color);
    return hr;
}
#include "wic_stream.h"
#ifdef WXE_GRAPHICS_STATS
#define UNSUPPORTED_WIC(method, counter) \
    static Hr method(void) { GFX_COUNT(counter); return unsupported(); }
UNSUPPORTED_WIC(no_palette, GS_WIC_PALETTE)
UNSUPPORTED_WIC(no_color, GS_WIC_COLOR)
#undef UNSUPPORTED_WIC
#define MISSING(method, n) method
#else
#define MISSING(method, n) NO(n)
#endif
static const void *const factory_methods[] = {
    query, retain, release,
    NO(6), decoder_from_stream, NO(5), component_info, NO(4), NO(4), MISSING(no_palette, 2), converter,
    scaler, clipper, NO(2), stream_create,
    MISSING(no_color, 2), MISSING(no_color, 2),
    bitmap, from_source, NO(7), from_memory, from_hbitmap, from_hicon, NO(4), NO(3), NO(3), NO(4), NO(4)
};
#undef MISSING
WIC_EXPORT(WICCreateImagingFactory_Proxy, 8) Hr WICCreateImagingFactory_Proxy(unsigned version, Object **out) {
    if (!out) return POINTER;
    *out = NULL;
    GFX_COUNT(GS_WIC_FACTORY);
    if (version != 0x236 && version != 0x237) return INVALID;
    *out = create(factory_methods,sizeof(Object));
    return *out ? 0 : MEMORY;
}
WIC_EXPORT(WICConvertBitmapSource, 12) Hr WICConvertBitmapSource(const Guid *dest, Object *source, Bitmap **out) {
    if (!out) return POINTER;
    *out = NULL;
    if (!source || !dest) return INVALID;
    Guid src;
    Hr hr = CALL(source,4,Guid *)(source,&src);
    if (hr) return hr;
    if (same(&src,dest)) {
        ((unsigned (*)(Object *))source->v[1])(source);
        *out = (Bitmap *)source;
        return 0;
    }
    return convert(source,dest,2,out);
}

// Expose the same bitmap implementation through the in-process COM class.
static Hr class_query(Object *o, const Guid *iid, void **out) {
    static const Guid class_factory = {1,0,0,{0xc0,0,0,0,0,0,0,0x46}};
    if (!out) return POINTER;
    *out = NULL;
    if (!iid) return INVALID;
    if (!same(iid, &unknown) && !same(iid, &class_factory)) return NO_INTERFACE;
    *out = o;
    retain(o);
    return 0;
}
static Hr class_create(Object *o, Object *outer, const Guid *iid, void **out) {
    (void)o;
    if (!out) return POINTER;
    *out = NULL;
    if (outer) return 0x80040110u;
    Object *imaging;
    Hr hr = WICCreateImagingFactory_Proxy(0x236, &imaging);
    if (!hr) {
        hr = query(imaging, iid, out);
        release(imaging);
    }
    return hr;
}
static Hr class_lock(Object *o, int lock) {
    (void)o; (void)lock;
    return 0; // resident WXE COM runtime
}
Hr NATIVE wxe_wic_factory(const uint8_t *iid, void **out) {
    static const void *const methods[] = {class_query, retain, release, class_create, class_lock};
    Object *o = create(methods, sizeof *o);
    if (!o) return MEMORY;
    Guid id;
    __builtin_memcpy(&id, iid, sizeof id);
    Hr hr = class_query(o, &id, out);
    release(o);
    return hr;
}
#include "wic_proxies.h"
