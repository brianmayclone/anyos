// SPDX-License-Identifier: MIT
// Win64 Direct2D software targets. GDI owns the backing bitmap and delivers
// EndDraw to the same anyOS surface as the application's ordinary GDI calls.
#include "graphics_stats.h"
#include <stddef.h>
#include "dxgi_surface.h"
#include <stdint.h>

typedef uintptr_t Handle;
typedef uint32_t Hr;
int wxe_d3d_backend(Surface *, unsigned);
int d3d_gpu_available(void);
Hr wxe_d3d_draw(Surface *, MappedRect *);
Hr wxe_d3d_read(Surface *, MappedRect *);
typedef uint32_t Pixel;
typedef struct { int32_t l, t, r, b; } Rect;
typedef struct { float x, y; } Point;
typedef struct { float l, t, r, b; } Box;
typedef struct { uint32_t w, h; } Size;
typedef struct { float r, g, b, a; } Color;
typedef struct { float a, b, c, d, x, y; } Matrix;
typedef struct { uint32_t dxgi, alpha; } Format;
typedef struct { uint32_t type; Format format; Point dpi; uint32_t usage, level; } Properties;
typedef struct { Handle hwnd; Size size; uint32_t present; } Window;
typedef struct { float opacity; Matrix transform; } BrushProperties;
typedef struct { Box box; float x, y; } Rounded;
typedef struct { Point center; float x, y; } Ellipse;

_Static_assert(sizeof(Properties) == 28 && sizeof(Window) == 24 && sizeof(BrushProperties) == 28,
               "Direct2D Win64 properties");

#define IMPORT __declspec(dllimport)
IMPORT Handle GetProcessHeap(void);
IMPORT void *HeapAlloc(Handle, unsigned, size_t);
IMPORT int HeapFree(Handle, unsigned, void *);
IMPORT Handle WxeGetSurface(Handle);
IMPORT unsigned GetDpiForSystem(void);
IMPORT unsigned WxeGpuFill(Pixel *, unsigned, unsigned, const Rect *, Pixel);
IMPORT void EnterCriticalSection(void *);
IMPORT void LeaveCriticalSection(void *);
Handle CreateCompatibleDC(Handle);
Handle CreateCompatibleBitmap(Handle, int, int);
Handle SelectObject(Handle, Handle);
int DeleteObject(Handle);
int DeleteDC(Handle);
int StretchBlt(Handle, int, int, int, int, Handle, int, int, int, int, unsigned);
int wxe_dc_present(Handle);
Pixel *wxe_dc_pixels(Handle, int *, int *, int *);

enum {
    POINTER = 0x80004003, NO_INTERFACE = 0x80004002, BAD_ARG = 0x80070057,
    NO_MEMORY = 0x8007000e, WRONG_STATE = 0x88990001, UNBOUND = 0x88990002,
    UNSUPPORTED = 0x88990003, NO_HARDWARE = 0x8899000b, LOST = 0x8899000c,
    BAD_NUMBER = 0x88990011, WRONG_DOMAIN = 0x88990015, UNBALANCED = 0x88990016,
    BAD_FORMAT = 0x88982f80, MAX_EDGE = 8192, MAX_CLIPS = 32, RGBA8 = 28, BGRA8 = 87,
    PREMULTIPLIED = 1, IGNORE_ALPHA = 3
};
typedef struct { uint32_t a; uint16_t b, c; uint8_t d[8]; } Guid;
static const Guid unknown = {0,0,0,{0xc0,0,0,0,0,0,0,0x46}};
static const Guid factory = {0x06152247,0x6f50,0x465a,{0x92,0x45,0x11,0x8b,0xfd,0x3b,0x60,7}};
static const Guid factory1 = {0xbb12d362,0xdaee,0x4b9a,{0xaa,0x1d,0x14,0xba,0x40,0x1c,0xfa,0x1f}};
static const Guid device_id = {0x47dd575d,0xac05,0x4cdd,{0x80,0x49,0x9b,0x02,0xcd,0x16,0xf4,0x4c}};
static const Guid factory2 = {0x94f81a73,0x9212,0x4376,{0x9c,0x58,0xb1,0x6a,0x3a,0x0d,0x39,0x92}};
static const Guid device1_id = {0xd21768e1,0x23a4,0x4823,{0xa1,0x4b,0x7c,0x3e,0xba,0x85,0xd6,0x58}};
static const Guid context1_id = {0xd37f57e4,0x6908,0x459f,{0xa1,0x99,0xe7,0x2f,0x24,0xf7,0x99,0x87}};
static const Guid context_id = {0xe8f7fe7a,0x191c,0x466d,{0xad,0x95,0x97,0x56,0x78,0xbd,0xa9,0x98}};
static const Guid image_id = {0x65019f75,0x8da2,0x497c,{0xb3,0x2c,0xdf,0xa3,0x4e,0x48,0xed,0xe6}};
static const Guid bitmap_id = {0xa2296057,0xea42,0x4099,{0x98,0x3b,0x53,0x9f,0xb6,0x50,0x54,0x26}};
static const Guid bitmap1_id = {0xa898a84c,0x3873,0x4588,{0xb0,0x8b,0xeb,0xbf,0x97,0x8d,0xf0,0x41}};
static const Guid dxgi_id = {0x54ec77fa,0x1377,0x44e6,{0x8c,0x32,0x88,0xfd,0x5f,0x44,0xc8,0x4c}};
static const Guid multithread = {0x31e6e7bc,0xe0ff,0x4d46,{0x8c,0x64,0xa0,0xa8,0xc4,0x1c,0x15,0xd3}};
static const Guid dc_target = {0x1c51bc64,0xde61,0x46fd,{0x98,0x99,0x63,0xa5,0xd8,0xf0,0x39,0x50}};
#define RESOURCE_ID(n) {n,0x12e2,0x11dc,{0x9f,0xed,0,0x11,0x43,0xa0,0x55,0xf9}}
static const Guid resource = RESOURCE_ID(0x2cd90691), render = RESOURCE_ID(0x2cd90694),
                  bitmap_target = RESOURCE_ID(0x2cd90695), hwnd_target = RESOURCE_ID(0x2cd90698), brush = RESOURCE_ID(0x2cd906a8),
                  solid = RESOURCE_ID(0x2cd906a9), tiled = RESOURCE_ID(0x2cd906aa);
static const Guid tiled1 = {0x41343a53,0xe41a,0x49a2,{0x91,0xcd,0x21,0x79,0x3b,0xbb,0x62,0xe5}};
static const Matrix identity = {1,0,0,1,0,0};
static int same(const Guid *a, const Guid *b) {
    return !__builtin_memcmp(a, b, sizeof *a);
}

typedef const void *const *Table;
typedef struct Factory Factory;
typedef struct { Table methods; unsigned refs; Factory *owner; } Object;
typedef struct { Table methods; Factory *owner; } Threading;
typedef struct {
    Object base;
    Surface *dxgi;
    uint64_t cache_limit;
    unsigned priority;
    int surface_domain, wic_domain;
} Device;
// Explicit ID2D1Device instances each own a domain. Legacy DXGI render
// targets instead share resources on the same underlying Direct3D device.
static int shared_device(Device *a, Device *b) {
    return a && b && (a == b || (a->base.owner == b->base.owner && a->dxgi == b->dxgi &&
            ((a->surface_domain && b->surface_domain) || (a->wic_domain && b->wic_domain))));
}
static const void *const device_methods[12];
typedef struct Registration Registration;
struct Factory {
    Object base;
    Threading threading;
    uint64_t lock[5];
    int multi;
    Registration *registry;
    Surface *wic_owner;
};
static const void *const context_methods[119], *const bitmap_methods[16];
static const Guid context2_id = {0x394ea6a3,0x0c34,0x4321,{0x95,0x0b,0x6c,0xa2,0x0f,0x0b,0xe6,0xc7}};
static const Guid context3_id = {0x235a7496,0x8351,0x414c,{0xbc,0xd4,0x66,0x72,0xab,0x2d,0x8e,0x00}};
static const Guid context4_id = {0x8c427831,0x3d90,0x4476,{0xb6,0x47,0xc4,0xfa,0xe3,0x49,0xe4,0xdb}};
static const Guid context5_id = {0x7836d248,0x68cc,0x4df6,{0xb9,0xe8,0xde,0x99,0x1b,0xf6,0x2e,0xb7}};
static const Guid svg_id = {0x86b88e4d,0xafa4,0x4d7b,{0x88,0xe4,0x68,0xa5,0x1c,0x4a,0x0a,0xec}};
static const void *const svg_methods[15];
typedef struct {
    Object base;
    Point viewport;
    Size size;
    Pixel *pixels;
    unsigned length;
    uint8_t xml[];
} SvgDocument;
typedef struct { Table methods; } WicObject;
typedef struct Layer Layer;
typedef struct Target {
    Object base;
    WicObject *wic, *wic_lock;
    Object *text_params;
    Device *device;
    struct Target *bound;
    unsigned options, controls[3];
    Handle hwnd, dest, dc, bitmap;
    Surface *surface;
    int d3d_backend, require_gpu;
    Pixel *pixels;
    int pitch;
    Size size;
    Rect destination, clip[MAX_CLIPS + 1];
    Format format;
    Point dpi;
    Matrix matrix;
    unsigned depth, aa, text_aa, units, blend;
    Layer *layers; // pushed and not yet popped, innermost first
    int drawing;
    Hr error;
    uint64_t tags[2], error_tags[2];
} Target;
typedef struct {
    Object base;
    Target *target;
    Color color;
    BrushProperties props;
    Target *image; // bitmap brushes only
    unsigned extend[2], mode;
} Brush;

static const void *const factory_methods[28], *const threading_methods[6];
static const void *const compatible_methods[58];
static const void *const surface_methods[57], *const wic_methods[57];
static const void *const window_methods[60], *const dc_methods[58], *const brush_methods[10],
                  *const bitmap_brush_methods[18];

static void enter(Threading *m) {
    if (m->owner->multi) EnterCriticalSection(m->owner->lock);
}
static void leave(Threading *m) {
    if (m->owner->multi) LeaveCriticalSection(m->owner->lock);
}
static void unlock(Threading **m) { leave(*m); }
#define LOCK(f) Threading *guard __attribute__((cleanup(unlock))) = &(f)->threading; enter(guard)

static void *create(Factory *f, Table v, size_t bytes) {
    Object *o = HeapAlloc(GetProcessHeap(), 8, bytes);
    if (!o) return NULL;
    *o = (Object){v, 1, f};
    if (f) __atomic_add_fetch(&f->base.refs, 1, __ATOMIC_RELAXED);
    return o;
}
static unsigned retain(Object *o) {
    return __atomic_add_fetch(&o->refs, 1, __ATOMIC_RELAXED);
}
// An IDXGISurface can also be supplied by another PE library. Access it
// only through the documented Win64 methods, including its byte pitch.
#define SURFACE_FN(s, slot, ...) ((Hr (*)(Surface *, ##__VA_ARGS__))(s)->methods[slot])
static Hr end_mapping(Target *t) {
    if (t->d3d_backend) return wxe_d3d_draw(t->surface, NULL);
    return SURFACE_FN(t->surface, 10)(t->surface);
}
static Hr unmap_surface(Target *t) {
    if (!t->pixels) return 0;
    t->pixels = NULL;
    return end_mapping(t);
}
// Access IWICBitmap and IWICBitmapLock through COM, including foreign
// implementations. A lock's pixel pointer is only valid until Release.
#define WIC_CALL(o, i, ...) ((Hr (*)(WicObject *, ##__VA_ARGS__))(o)->methods[i])
static void finish_wic(Target *t) {
    WicObject *lock = t->wic_lock;
    t->pixels = NULL;
    t->wic_lock = NULL;
    if (lock) WIC_CALL(lock, 2)(lock);
}
static Hr begin_wic(Target *t) {
    WicObject *lock = NULL;
    // Foreign WIC implementations may require an explicit WICRect.
    int area[4] = {0, 0, (int)t->size.w, (int)t->size.h};
    Hr hr = WIC_CALL(t->wic, 8, const int *, unsigned, WicObject **)(t->wic, area, 3, &lock);
    if (hr) return hr;
    if (!lock) return UNBOUND;
    unsigned pitch = 0, bytes = 0;
    uint8_t *data = NULL;
    hr = WIC_CALL(lock, 4, unsigned *)(lock, &pitch);
    if (!hr) hr = WIC_CALL(lock, 5, unsigned *, uint8_t **)(lock, &bytes, &data);
    if (!hr && (!data || ((uintptr_t)data & 3) || (pitch & 3) || pitch < t->size.w * 4 ||
                (uint64_t)(t->size.h - 1) * pitch + t->size.w * 4 > bytes))
        hr = BAD_FORMAT;
    if (hr) {
        WIC_CALL(lock, 2)(lock);
        return hr;
    }
    t->wic_lock = lock;
    t->pitch = pitch / 4;
    t->pixels = (Pixel *)data;
    return 0;
}

static void release_registry(Factory *);
static void dw_cleanup(Object *o);
static void layers_drop(Target *);
static unsigned release(Object *o) {
    unsigned n = __atomic_sub_fetch(&o->refs, 1, __ATOMIC_ACQ_REL);
    if (n) return n;
    dw_cleanup(o);
    Factory *f = o->owner;
    if (o->methods == window_methods || o->methods == dc_methods || o->methods == wic_methods ||
        o->methods == surface_methods || o->methods == compatible_methods || o->methods == context_methods) {
        layers_drop((Target *)o);
        Object *params = ((Target *)o)->text_params;
        if (params) ((unsigned (*)(Object *))params->methods[2])(params);
    }
    if (o->methods == factory_methods) {
        Surface *owner = ((Factory *)o)->wic_owner;
        if (owner) SURFACE_FN(owner, 2)(owner);
        release_registry((Factory *)o);
    } else if (o->methods == device_methods) {
        Device *d = (Device *)o;
        SURFACE_FN(d->dxgi, 2)(d->dxgi);
    } else if (o->methods == svg_methods) {
        Pixel *pixels = ((SvgDocument *)o)->pixels;
        if (pixels) HeapFree(GetProcessHeap(), 0, pixels);
    } else if (o->methods == brush_methods || o->methods == bitmap_brush_methods) {
        Brush *b = (Brush *)o;
        if (b->image) release(&b->image->base);
        release(&b->target->base);
    } else if (o->methods == context_methods || o->methods == bitmap_methods) {
        Target *t = (Target *)o;
        if (t->wic) finish_wic(t);
        else if (t->pixels) unmap_surface(t);
        if (t->bound) release(&t->bound->base);
        if (o->methods == bitmap_methods) {
            if (t->wic) WIC_CALL(t->wic, 2)(t->wic);
            else SURFACE_FN(t->surface, 2)(t->surface);
        }
        release(&t->device->base);
    } else if (o->methods == wic_methods) {
        Target *t = (Target *)o;
        finish_wic(t);
        WIC_CALL(t->wic, 2)(t->wic);
    } else if (o->methods == surface_methods || o->methods == compatible_methods) {
        Target *t = (Target *)o;
        unmap_surface(t);
        SURFACE_FN(t->surface, 2)(t->surface);
        if (t->bound) release(&t->bound->base);
        else if (t->device) release(&t->device->base);
    } else if (o->methods == window_methods || o->methods == dc_methods) {
        Target *t = (Target *)o;
        LOCK(f);
        if (t->device) release(&t->device->base);
        if (t->dc) DeleteDC(t->dc);
        if (t->bitmap) DeleteObject(t->bitmap);
    }
    HeapFree(GetProcessHeap(), 0, o);
    if (f) release(&f->base);
    return 0;
}
static Hr query(Object *o, const Guid *iid, void **out) {
    if (!out) return POINTER;
    *out = NULL;
    if (!iid) return BAD_ARG;
    int ok = same(iid, &unknown);
    if (o->methods == factory_methods) {
        ok |= same(iid, &factory) || same(iid, &factory1) || same(iid, &factory2);
        if (same(iid, &multithread)) *out = &((Factory *)o)->threading;
    } else {
        ok |= same(iid, &resource);
        if (o->methods == device_methods)
            ok |= same(iid, &device_id) || same(iid, &device1_id);
        else if (o->methods == context_methods)
            ok |= same(iid, &context_id) || same(iid, &context1_id) || same(iid, &render) ||
                  same(iid, &context2_id) || same(iid, &context3_id) ||
                  same(iid, &context4_id) || same(iid, &context5_id);
        else if (o->methods == svg_methods)
            ok |= same(iid, &svg_id);
        else if (o->methods == bitmap_methods)
            ok |= same(iid, &bitmap_id) || same(iid, &bitmap1_id) || same(iid, &image_id);
        else if (o->methods == brush_methods)
            ok |= same(iid, &brush) || same(iid, &solid);
        else if (o->methods == bitmap_brush_methods)
            ok |= same(iid, &brush) || same(iid, &tiled) || same(iid, &tiled1);
        else
            ok |= same(iid, &render) ||
                  (o->methods == compatible_methods && same(iid, &bitmap_target)) ||
                  (o->methods == dc_methods && same(iid, &dc_target)) ||
                  (o->methods == window_methods && same(iid, &hwnd_target));
    }
    if (ok) *out = o;
    if (!*out) return NO_INTERFACE;
    retain(o);
    return 0;
}
static Hr mt_query(Threading *m, const Guid *iid, void **out) { return query(&m->owner->base, iid, out); }
static unsigned mt_add(Threading *m) { return retain(&m->owner->base); }
static unsigned mt_release(Threading *m) { return release(&m->owner->base); }
static int mt_protected(Threading *m) { return m->owner->multi; }
static const void *const threading_methods[] = {mt_query, mt_add, mt_release, mt_protected, enter, leave};

__declspec(dllexport) Hr D2D1CreateFactory(unsigned type, const Guid *iid, const unsigned *options, void **out) {
    GFX_COUNT(GS_D2D_FACTORY);
    if (!out) return POINTER;
    *out = NULL;
    if (type > 1 || !iid || (options && *options > 3)) return BAD_ARG;
    Factory *f = create(NULL, factory_methods, sizeof *f);
    if (!f) return NO_MEMORY;
    f->threading = (Threading){threading_methods, f};
    f->multi = type;
    f->lock[1] = UINT32_MAX;
    Hr result = query(&f->base, iid, out);
    release(&f->base);
    return result;
}
static void get_factory(Object *o, Factory **out) {
    if (out) { retain(&o->owner->base); *out = o->owner; }
}
static Hr reload(Factory *f) { (void)f; return GetDpiForSystem() ? 0 : UNBOUND; }
static void desktop_dpi(Factory *f, float *x, float *y) {
    (void)f;
    float dpi = (float)GetDpiForSystem();
    if (x) *x = dpi;
    if (y) *y = dpi;
}

static Hr check_properties(const Properties *p, int dc, int gpu) {
    if (!p || p->type > 2 || p->usage & ~3u || p->format.alpha > 3) return BAD_ARG;
    if ((p->type == 2 && !gpu) || p->level) return NO_HARDWARE;
    if ((p->format.dxgi != BGRA8 && (dc || p->format.dxgi)) ||
        (p->format.alpha != PREMULTIPLIED && p->format.alpha != IGNORE_ALPHA &&
         (dc || p->format.alpha))) return BAD_FORMAT;
    if ((p->dpi.x || p->dpi.y) && (!(p->dpi.x > 0) || !(p->dpi.y > 0) ||
                                   !__builtin_isfinite(p->dpi.x) || !__builtin_isfinite(p->dpi.y)))
        return BAD_ARG;
    return 0;
}
static Hr resize_buffer(Target *t, Size s) {
    if (t->drawing) return WRONG_STATE;
    if (!s.w || !s.h || s.w > MAX_EDGE || s.h > MAX_EDGE) return BAD_ARG;
    if (t->size.w == s.w && t->size.h == s.h) return 0;
    Handle bitmap = CreateCompatibleBitmap(t->dc, (int)s.w, (int)s.h);
    if (!bitmap) return NO_MEMORY;
    Handle previous = SelectObject(t->dc, bitmap);
    if (!previous) { DeleteObject(bitmap); return LOST; }
    int w, h, pitch;
    Pixel *pixels = wxe_dc_pixels(t->dc, &w, &h, &pitch);
    if (!pixels) {
        SelectObject(t->dc, previous);
        DeleteObject(bitmap);
        return LOST;
    }
    if (t->bitmap) DeleteObject(t->bitmap);
    t->bitmap = bitmap;
    t->pixels = pixels;
    t->pitch = pitch;
    t->size = s;
    t->clip[0] = (Rect){0, 0, (int)s.w, (int)s.h};
    return 0;
}
static Hr make_target(Factory *f, const Properties *p, const Window *w, Target **out) {
    if (!out) return POINTER;
    *out = NULL;
    Hr result = check_properties(p, !w, 0);
    if (result) return result;
    LOCK(f);
    Handle dest = 0;
    if (w && (!w->hwnd || w->present & ~3u || !(dest = WxeGetSurface(w->hwnd)))) return BAD_ARG;
    Target *t = create(f, w ? window_methods : dc_methods, sizeof *t);
    if (!t) return NO_MEMORY;
    t->dc = CreateCompatibleDC(0);
    t->matrix = identity;
    t->dpi = p->dpi;
    if (!p->dpi.x) desktop_dpi(f, &t->dpi.x, &t->dpi.y);
    t->format = (Format){BGRA8, p->format.alpha ? p->format.alpha : IGNORE_ALPHA};
    if (!t->dc) result = NO_MEMORY;
    else if (w) {
        t->hwnd = w->hwnd;
        t->dest = dest;
        result = resize_buffer(t, w->size);
    }
    if (result) { release(&t->base); return result; }
    *out = t;
    return 0;
}
static Hr create_hwnd(Factory *f, const Properties *p, const Window *w, Target **out) {
    if (w) return make_target(f, p, w, out);
    if (out) *out = NULL;
    return BAD_ARG;
}
static Hr create_dc(Factory *f, const Properties *p, Target **out) {
    return make_target(f, p, NULL, out);
}
static Hr surface_target(Factory *f, Surface *s, const Properties *p, unsigned options, Target **out) {
    if (!out) return POINTER;
    *out = NULL;
    if (!s) return BAD_ARG;
    // WXE owns a CPU-visible backing store even for GPU textures.
    // An explicit D2D hardware renderer can submit to the GPU and read
    // back into a WARP texture under the same exclusive TEX_D2D_MAP.
    // This leaves the D3D adapter and its own rendering path unchanged.
    int backend = wxe_d3d_backend(s, options);
    int gpu = backend == 2 || (backend == 1 && p && p->type == 2 && d3d_gpu_available());
    Hr result = check_properties(p, 0, gpu);
    if (result) return result;
    if (p->usage) return UNSUPPORTED;
    SurfaceDesc desc;
    result = SURFACE_FN(s, 8, SurfaceDesc *)(s, &desc);
    if (result) return result;
    if (desc.format != BGRA8) return BAD_FORMAT;
    if (desc.samples != 1 || desc.quality) return UNSUPPORTED;
    if (!desc.width || !desc.height || desc.width > MAX_EDGE || desc.height > MAX_EDGE)
        return BAD_ARG;

    if (backend < 0) return UNSUPPORTED;
    Target *t = create(f, surface_methods, sizeof *t);
    if (!t) return NO_MEMORY;
    SURFACE_FN(s, 1)(s);
    t->surface = s;
    t->d3d_backend = backend;
    t->require_gpu = p->type == 2;
    t->size = (Size){desc.width, desc.height};
    t->format = (Format){BGRA8, p->format.alpha ? p->format.alpha : PREMULTIPLIED};
    t->clip[0] = (Rect){0, 0, (int)desc.width, (int)desc.height};
    t->matrix = identity;
    t->dpi = p->dpi.x ? p->dpi : (Point){96, 96};
    *out = t;
    return 0;
}
Hr wxe_builtin_device(void **);
static Hr bind_context_image(Factory *, Surface *, Target *, Target **);
static Hr wic_description(WicObject *bitmap, Size *dimensions, Format *out) {
    Size size = {0};
    Guid format = {0};
    Hr hr = WIC_CALL(bitmap, 3, unsigned *, unsigned *)(bitmap, &size.w, &size.h);
    if (hr) return hr;
    if (!size.w || !size.h || size.w > MAX_EDGE || size.h > MAX_EDGE) return BAD_ARG;
    hr = WIC_CALL(bitmap, 4, Guid *)(bitmap, &format);
    if (hr) return hr;
    static const Guid pbgra = {0x6fddc324,0x4e03,0x4bfe,{0xb1,0x85,0x3d,0x77,0x76,0x8d,0xc9,16}};
    static const Guid bgr = {0x6fddc324,0x4e03,0x4bfe,{0xb1,0x85,0x3d,0x77,0x76,0x8d,0xc9,14}};
    static const Guid prgba = {0x3cc4a650,0xa527,0x4d37,{0xa9,0x16,0x31,0x42,0xc7,0xeb,0xed,0xba}};
    static const Guid rgb = {0xd98c6b95,0x3efe,0x47d6,{0xbb,0x25,0xeb,0x17,0x48,0xab,0x0c,0xf1}};
    int swapped = same(&format, &prgba) || same(&format, &rgb);
    if (same(&format, &pbgra) || same(&format, &prgba)) out->alpha = PREMULTIPLIED;
    else if (same(&format, &bgr) || same(&format, &rgb)) out->alpha = IGNORE_ALPHA;
    else return BAD_FORMAT;
    out->dxgi = swapped ? RGBA8 : BGRA8;
    *dimensions = size;
    return 0;
}
static Hr create_wic(Factory *f, WicObject *bitmap, const Properties *p, Target **out) {
    if (!out) return POINTER;
    *out = NULL;
    if (!bitmap) return BAD_ARG;
    Hr hr = check_properties(p, 0, 0);
    if (hr) return hr;
    if (p->usage) return UNSUPPORTED;
    Size size;
    Format format;
    hr = wic_description(bitmap, &size, &format);
    if (hr) return hr;
    // A target draws into the memory of the bitmap itself.
    if (format.dxgi != BGRA8 || (p->format.alpha && p->format.alpha != format.alpha)) return BAD_FORMAT;
    Target *t = create(f, wic_methods, sizeof *t);
    if (!t) return NO_MEMORY;
    WIC_CALL(bitmap, 1)(bitmap);
    t->wic = bitmap;
    t->size = size;
    t->format = format;
    t->clip[0] = (Rect){0, 0, (int)size.w, (int)size.h};
    t->matrix = identity;
    t->dpi = p->dpi.x ? p->dpi : (Point){96, 96};
    // A WIC target uses a software device. Keep the original IWICBitmap
    // and lock it only between BeginDraw and EndDraw, without a pixel copy.
    // WIC targets in one factory share the same software adapter and
    // bitmap domain. Keep a single factory reference, independent of the
    // individual context lifetimes. D3D owns no reference to this factory.
    Surface *owner;
    {
        LOCK(f);
        if (!f->wic_owner) {
            void *device = NULL;
            hr = wxe_builtin_device(&device);
            if (hr) { release(&t->base); return hr; }
            f->wic_owner = device;
        }
        owner = f->wic_owner;
        SURFACE_FN(owner, 1)(owner);
    }
    return bind_context_image(f, owner, t, out);
}
static Hr create_device(Factory *, Surface *, Device **);
static Hr create_context(Device *, unsigned, Target **);
static void set_target(Target *, Target *);
static Hr create_surface(Factory *f, Surface *s, const Properties *p, Target **out) {
    Hr hr = surface_target(f, s, p, 3, out);
    if (hr || !(*out)->d3d_backend) return hr;

    // D3D texture targets expose the render target and device context
    // through one COM object. The initial bitmap retains the DXGI surface.
    Target *image = *out;
    *out = NULL;
    Surface *owner = NULL;
    hr = SURFACE_FN(s, 7, const Guid *, Surface **)(s, &dxgi_id, &owner);
    if (hr || !owner) {
        release(&image->base);
        return hr ? hr : NO_INTERFACE;
    }
    return bind_context_image(f, owner, image, out);
}
// Consume the references to the device owner and the initial image.
static Hr bind_context_image(Factory *f, Surface *owner, Target *image, Target **out) {
    Device *device = NULL;
    Hr hr = create_device(f, owner, &device);
    SURFACE_FN(owner, 2)(owner);
    if (!hr) {
        image->base.methods = bitmap_methods;
        device->surface_domain = image->surface != NULL;
        device->wic_domain = image->wic != NULL;
        image->options = 3; // TARGET | CANNOT_DRAW
        image->device = device;
        hr = create_context(device, 0, out);
        if (!hr) {
            Target *ctx = *out;
            ctx->dpi = image->dpi;
            ctx->require_gpu = image->require_gpu;
            set_target(ctx, image);
        }
    }
    release(&image->base);
    return hr;
}
static Hr bind_dc(Target *t, Handle dc, const Rect *r) {
    LOCK(t->base.owner);
    int w, h, pitch;
    if (!dc || dc == t->dc || !r || !wxe_dc_pixels(dc, &w, &h, &pitch) ||
        r->l < 0 || r->t < 0 || r->r > w || r->b > h || r->l >= r->r || r->t >= r->b)
        return BAD_ARG;
    Size s = {(unsigned)(r->r - r->l), (unsigned)(r->b - r->t)};
    Hr result = resize_buffer(t, s);
    if (!result) {
        t->dest = dc;
        t->destination = *r;
    }
    return result;
}
static unsigned check_window(Target *t) { return WxeGetSurface(t->hwnd) != t->dest; }
static Handle get_hwnd(Target *t) { return t->hwnd; }
static Hr resize(Target *t, const Size *size) {
    LOCK(t->base.owner);
    return size ? resize_buffer(t, *size) : BAD_ARG;
}

static void fail(Target *t, Hr error) {
    if (!t->error) {
        GFX_COUNT(GS_D2D_FAILURE);
        GFX_COUNT(error == WRONG_STATE ? GS_BAD_STATE : error == UNBOUND ? GS_UNBOUND :
                  error == WRONG_DOMAIN ? GS_DOMAIN : error == UNSUPPORTED ? GS_UNSUPPORTED :
                  error == BAD_ARG ? GS_INVALID : GS_OTHER);
        t->error = error;
        t->error_tags[0] = t->tags[0];
        t->error_tags[1] = t->tags[1];
    }
}
// The pixels of a surface target are locked from the first drawing after
// BeginDraw or Flush.
static Hr map_target(Target *t) {
    MappedRect rect;
    Hr hr = t->d3d_backend ? wxe_d3d_draw(t->surface, &rect) :
        SURFACE_FN(t->surface, 9, MappedRect *, unsigned)(t->surface, &rect, MAP_READ | MAP_WRITE);
    if (hr) return hr;
    if (!rect.bits || ((uintptr_t)rect.bits & 3) || rect.pitch < (int)t->size.w * 4 ||
        (rect.pitch & 3) || (uint64_t)rect.pitch * t->size.h > INT32_MAX) {
        end_mapping(t);
        return BAD_FORMAT;
    }
    t->pixels = rect.bits;
    t->pitch = rect.pitch / 4;
    return 0;
}
static void begin(Target *t) {
    GFX_COUNT(GS_D2D_BEGIN);
    LOCK(t->base.owner);
    if (t->drawing) { fail(t, WRONG_STATE); return; }
    t->drawing = 1;
    if (t->wic) {
        Hr hr = begin_wic(t);
        if (hr) fail(t, hr);
        return;
    }
    if (t->surface) {
        Hr hr = map_target(t);
        if (hr) fail(t, hr);
        return;
    }
    if (!t->dest || !t->pixels) fail(t, UNBOUND);
    else if (t->hwnd) {
        if (check_window(t)) fail(t, LOST);
    } else {
        Rect r = t->destination;
        if (!StretchBlt(t->dc, 0, 0, t->size.w, t->size.h, t->dest,
                        r.l, r.t, t->size.w, t->size.h, 0x00cc0020)) fail(t, LOST);
    }
}
static Hr present(Target *t, uint64_t *a, uint64_t *b, int end) {
    LOCK(t->base.owner);
    if (!t->drawing) fail(t, WRONG_STATE);
    if ((end && t->depth) || t->layers) fail(t, UNBALANCED);
    layers_drop(t);
    if (t->wic) {
        if (end) finish_wic(t);
    } else if (t->surface) {
        // After Flush, other targets may draw with what is in this one.
        Hr hr = unmap_surface(t);
        if (hr) fail(t, hr);
    } else if (!t->error) {
        Rect r = t->destination;
        int w, h, pitch;
        if ((t->hwnd && check_window(t)) || !wxe_dc_pixels(t->dest, &w, &h, &pitch))
            fail(t, LOST);
        else {
            if (t->hwnd) r = (Rect){0, 0, w, h};
            if (r.r > w || r.b > h ||
                !StretchBlt(t->dest, r.l, r.t, r.r-r.l, r.b-r.t, t->dc,
                            0, 0, t->size.w, t->size.h, 0x00cc0020) ||
                !wxe_dc_present(t->dest))
                fail(t, LOST);
        }
    }
    Hr result = t->error;
    if (a) *a = result ? t->error_tags[0] : 0;
    if (b) *b = result ? t->error_tags[1] : 0;
    if (end) t->drawing = t->depth = 0;
    t->error = 0;
    return result;
}
static Hr end_draw(Target *t, uint64_t *a, uint64_t *b) { return present(t, a, b, 1); }
static Hr flush(Target *t, uint64_t *a, uint64_t *b) { return present(t, a, b, 0); }

static float unit(float x) { return x > 0 ? (x < 1 ? x : 1) : 0; }
#ifdef WXE_GRAPHICS_STATS
static void report_resource_domain(Target *t, Target *source) {
    if (t->base.owner != source->base.owner) GFX_COUNT(GS_OTHER_FACTORY);
    Device *a = t->device, *b = source->device;
    if (!a || !b) GFX_COUNT(GS_DOMAIN_DC);
    else if (a->wic_domain || b->wic_domain) GFX_COUNT(GS_DOMAIN_WIC);
    else if (a->surface_domain || b->surface_domain) GFX_COUNT(GS_DOMAIN_SURFACE);
    else GFX_COUNT(GS_DOMAIN_EXPLICIT);
}
#else
#define report_resource_domain(t, source) ((void)0)
#endif
static int valid_brush(Target *t, Brush *b) {
    return b && (b->base.methods == brush_methods || b->base.methods == bitmap_brush_methods) &&
           (b->target == t || shared_device(b->target->device, t->device));
}
static Hr create_brush(Target *t, const Color *color, const BrushProperties *p, Brush **out) {
    if (!out) return POINTER;
    *out = NULL;
    if (!color) return BAD_ARG;
    LOCK(t->base.owner);
    Brush *b = create(t->base.owner, brush_methods, sizeof *b);
    if (!b) return NO_MEMORY;
    retain(&t->base);
    b->target = t;
    b->color = *color;
    b->props = p ? *p : (BrushProperties){1, identity};
    b->props.opacity = unit(b->props.opacity);
    *out = b;
    return 0;
}
static void set_opacity(Brush *b, float x) { LOCK(b->base.owner); b->props.opacity = unit(x); }
static float get_opacity(Brush *b) { LOCK(b->base.owner); return b->props.opacity; }
static void set_color(Brush *b, const Color *c) { LOCK(b->base.owner); if (c) b->color = *c; }
// Win64 MSVC returns structures from C++ methods through a hidden argument
// after 'this', even for the 8-byte D2D1_SIZE_U and D2D1_PIXEL_FORMAT.
static Color *get_color(Brush *b, Color *c) { LOCK(b->base.owner); *c = b->color; return c; }
static void set_brush_matrix(Brush *b, const Matrix *m) {
    LOCK(b->base.owner);
    if (m) b->props.transform = *m;
}
static void get_brush_matrix(Brush *b, Matrix *m) {
    LOCK(b->base.owner);
    if (m) *m = b->props.transform;
}
static void set_matrix(Target *t, const Matrix *m) {
    LOCK(t->base.owner);
    if (m) t->matrix = *m;
}
static void get_matrix(Target *t, Matrix *m) {
    LOCK(t->base.owner);
    if (m) *m = t->matrix;
}
static void set_dpi(Target *t, float x, float y) {
    LOCK(t->base.owner);
    if (!x && !y) desktop_dpi(t->base.owner, &x, &y);
    if (x > 0 && y > 0 && __builtin_isfinite(x) && __builtin_isfinite(y)) t->dpi = (Point){x,y};
}
static void get_dpi(Target *t, float *x, float *y) {
    LOCK(t->base.owner);
    if (x) *x = t->dpi.x;
    if (y) *y = t->dpi.y;
}
// Pixel units affect the coordinate conversion, never the configured DPI.
static Point drawing_dpi(const Target *t) {
    return t->units ? (Point){96,96} : t->dpi;
}
static Point *get_size(Target *t, Point *p) {
    LOCK(t->base.owner);
    Point dpi = drawing_dpi(t);
    *p = (Point){t->size.w * 96.f / dpi.x, t->size.h * 96.f / dpi.y};
    return p;
}
static Size *get_pixels(Target *t, Size *s) { LOCK(t->base.owner); *s = t->size; return s; }
static Format *get_format(Target *t, Format *p) { *p = t->format; return p; }
static unsigned maximum(Target *t) { (void)t; return MAX_EDGE; }
static int supported(Target *t, const Properties *p) {
    if (check_properties(p, t->base.methods == dc_methods, t->d3d_backend == 2 || t->require_gpu)) return 0;
    return !t->surface || !p->usage;
}
static void set_aa(Target *t, unsigned mode) {
    LOCK(t->base.owner);
    if (mode <= 1) t->aa = mode;
}
static unsigned get_aa(Target *t) { LOCK(t->base.owner); return t->aa; }
static void set_text_aa(Target *t, unsigned mode) {
    LOCK(t->base.owner);
    if (mode <= 3) t->text_aa = mode;
}
static unsigned get_text_aa(Target *t) { LOCK(t->base.owner); return t->text_aa; }
static void set_tags(Target *t, uint64_t a, uint64_t b) {
    LOCK(t->base.owner);
    t->tags[0] = a;
    t->tags[1] = b;
}
static void get_tags(Target *t, uint64_t *a, uint64_t *b) {
    LOCK(t->base.owner);
    if (a) *a = t->tags[0];
    if (b) *b = t->tags[1];
}

static int ready(Target *t) {
    if (!t->drawing) fail(t, WRONG_STATE);
    else if (t->surface && !t->pixels && !t->error) {
        Hr hr = map_target(t);
        if (hr) fail(t, hr);
    }
    if (!t->pixels || (!t->dest && !t->surface && !t->wic)) fail(t, UNBOUND);
    return !t->error;
}
static float lower(float a, float b) { return a < b ? a : b; }
static float upper(float a, float b) { return a > b ? a : b; }
static Point transform(Matrix m, float x, float y) {
    return (Point){x*m.a + y*m.c + m.x, x*m.b + y*m.d + m.y};
}
static Rect bounds(Target *t, Box box) {
    Rect clip = t->clip[t->depth];
    Matrix m = t->matrix;
    Point a = transform(m, box.l, box.t), b = transform(m, box.r, box.t);
    Point c = transform(m, box.l, box.b), d = transform(m, box.r, box.b);
    Point dpi = drawing_dpi(t);
    float x = dpi.x / 96, y = dpi.y / 96;
    float l = lower(lower(a.x,b.x),lower(c.x,d.x))*x;
    float r = upper(upper(a.x,b.x),upper(c.x,d.x))*x;
    float top = lower(lower(a.y,b.y),lower(c.y,d.y))*y;
    float bottom = upper(upper(a.y,b.y),upper(c.y,d.y))*y;
    if (!__builtin_isfinite(l + r + top + bottom)) {
        fail(t, BAD_NUMBER);
        return (Rect){0};
    }
    l = upper(l, (float)clip.l);
    r = lower(r, (float)clip.r);
    top = upper(top, (float)clip.t);
    bottom = lower(bottom, (float)clip.b);
    if (r <= l || bottom <= top) return (Rect){0};
    return (Rect){(int)l, (int)top, (int)r + (r > (int)r), (int)bottom + (bottom > (int)bottom)};
}
// Applications pass the largest float for a clip without limits.
static Rect clip_bounds(Target *t, Box b) {
    const float far = 1e15f;
    return bounds(t, (Box){lower(upper(b.l,-far),far), lower(upper(b.t,-far),far),
                           lower(upper(b.r,-far),far), lower(upper(b.b,-far),far)});
}
static void push_clip(Target *t, const Box *rect, unsigned mode) {
    LOCK(t->base.owner);
    if (!ready(t)) return;
    if (!rect || mode > 1 || t->depth == MAX_CLIPS) { fail(t, BAD_ARG); return; }
    Rect r = clip_bounds(t, *rect);
    t->clip[++t->depth] = r;
}
static Pixel pack(Color c, float opacity, int ignore_alpha) {
    float a = ignore_alpha ? 255.f : 255.f * unit(c.a) * opacity;
    return ((unsigned)(a + .5f) << 24) | ((unsigned)(unit(c.r) * a + .5f) << 16) |
           ((unsigned)(unit(c.g) * a + .5f) << 8) | (unsigned)(unit(c.b) * a + .5f);
}
static Pixel over(Pixel src, Pixel dst, int ignore_alpha) {
    if (ignore_alpha) dst |= 0xff000000u;
    unsigned inv = 255 - (src >> 24);
    if (!inv) return src;
    Pixel p = 0;
    for (unsigned shift = 0; shift < 32; shift += 8)
        p |= (((dst >> shift & 255)*inv + 127)/255 + (src >> shift & 255)) << shift;
    return p;
}
#include "d2d_blend.h"
// Hardware-only surfaces submit even small clears and report failure
// through EndDraw. Default targets can fall back to a complete CPU fill.
static void solid_fill(Target *t, Rect r, Pixel p) {
    if (r.l >= r.r || r.t >= r.b) return;
    int eligible = !t->layers && (!t->wic || t->pitch == (int)t->size.w) && t->d3d_backend != 1 &&
                   (r.r - r.l) * (r.b - r.t) >= 16384;
    if ((t->require_gpu && !t->layers) || eligible) {
        // Validate and transfer only the touched rows. Preserve the actual
        // surface stride, including padding. Split tall targets at the grid
        // byte limit and repaint the entire rectangle on software fallback.
        unsigned stride = (unsigned)t->pitch * 4;
        int rows = stride ? (16u << 20) / stride : 0;
        int y = r.t;
        while (rows && y < r.b) {
            int height = r.b - y < rows ? r.b - y : rows;
            Rect strip = {r.l,0,r.r,height};
            if (WxeGpuFill(t->pixels + (size_t)y * t->pitch,stride,height,&strip,p) != 1)
                break;
            y += height;
        }
        if (y == r.b) {
            GFX_COUNT(GS_D2D_GPU);
            return;
        }
        if (t->require_gpu) {
            fail(t, LOST);
            return;
        }
    }
    GFX_COUNT(GS_D2D_CPU);
    for (int y = r.t; y < r.b; ++y) {
        Pixel *row = t->pixels + y*t->pitch;
        for (int x = r.l; x < r.r; ++x) row[x] = p;
    }
}
static void clear(Target *t, const Color *c) {
    LOCK(t->base.owner);
    if (!ready(t)) return;
    Pixel p = pack(c ? *c : (Color){0}, 1, t->format.alpha == IGNORE_ALPHA);
    solid_fill(t, t->clip[t->depth], p);
}

#include "d2d_brush.h"
enum Shape { RECTANGLE, ROUNDED, ELLIPSE, LINE };
static int inside(Rounded shape, Point p, float expand) {
    Box b = shape.box;
    float half_w = (b.r-b.l)*.5f + expand, half_h = (b.b-b.t)*.5f + expand;
    float dx = __builtin_fabsf(p.x-(b.l+b.r)*.5f) - half_w;
    float dy = __builtin_fabsf(p.y-(b.t+b.b)*.5f) - half_h;
    if (dx >= 0 || dy >= 0) return 0;
    float rx = lower(shape.x + expand, half_w), ry = lower(shape.y + expand, half_h);
    if (shape.x <= 0 || shape.y <= 0 || dx <= -rx || dy <= -ry) return 1;
    dx = (dx+rx)/rx;
    dy = (dy+ry)/ry;
    return dx*dx + dy*dy <= 1;
}
static int on_line(Box line, Point p, float half) {
    float x = line.r-line.l, y = line.b-line.t, length = x*x + y*y;
    float dot = (p.x-line.l)*x + (p.y-line.t)*y;
    if (!length || dot < 0 || dot > length) return 0;
    float cross = (p.x-line.l)*y - (p.y-line.t)*x;
    return cross*cross <= half*half*length;
}
typedef struct StrokeStyle StrokeStyle;
static Hr stroke_check(const Factory *, const StrokeStyle *);
static int stroke_plain(const StrokeStyle *, enum Shape);
static void draw_styled(Target *, Rounded, Brush *, float, StrokeStyle *, enum Shape);
static void raster(Target *t, Rounded shape, Brush *b, int stroke, float width, StrokeStyle *style,
                   enum Shape kind) {
    LOCK(t->base.owner);
    if (!ready(t)) return;
    if (!valid_brush(t, b)) {
        GFX_COUNT(GS_BAD_BRUSH);
        fail(t, WRONG_DOMAIN);
        return;
    }
    if (style) {
        Hr hr = stroke_check(t->base.owner, style);
        if (hr) { fail(t, hr); return; }
        if (!stroke_plain(style, kind)) { draw_styled(t, shape, b, width, style, kind); return; }
    }
    if (width < 0 || !__builtin_isfinite(width)) { fail(t, BAD_ARG); return; }
    float half = stroke ? width*.5f : 0;
    Box box = shape.box;
    Rect r = bounds(t, (Box){lower(box.l,box.r)-half, lower(box.t,box.b)-half,
                             upper(box.l,box.r)+half, upper(box.t,box.b)+half});
    Matrix m = t->matrix;
    float det = m.a*m.d - m.b*m.c;
    if (t->error || det == 0 || !__builtin_isfinite(det)) return;
    Point dpi = drawing_dpi(t);
    // A fully covered, opaque rectangle needs no sampling or blending.
    // Avoid changing edge coverage for scaled or fractional geometry.
    if (!stroke && kind == RECTANGLE && !bitmap_brush(b) &&
        (t->blend == BLEND_COPY || (!t->blend && unit(b->color.a) == 1 && b->props.opacity == 1)) &&
        dpi.x == 96 && dpi.y == 96 &&
        m.a == 1 && !m.b && !m.c && m.d == 1 && !m.x && !m.y &&
        box.l <= r.l && box.t <= r.t && box.r >= r.r && box.b >= r.b) {
        solid_fill(t, r, pack(b->color, b->props.opacity, t->format.alpha == IGNORE_ALPHA));
        return;
    }
    // Convert physical sample positions to DIPs and then invert the full
    // affine transform. Supersample edges unless aliased mode was requested.
    unsigned steps = t->aa ? 1 : 2;
    Paint paint;
    if (r.l >= r.r || r.t >= r.b || !paint_begin(t, b, &paint)) return;
    Pixel source[5];
    for (unsigned i = 1; i <= steps*steps && !paint.image; ++i)
        source[i] = pack(b->color, b->props.opacity*i/(steps*steps), 0);
    for (int y = r.t; y < r.b; ++y) {
        Pixel *row = t->pixels + y*t->pitch;
        for (int x = r.l; x < r.r; ++x) {
            unsigned samples = 0;
            for (unsigned j = 0; j < steps; ++j) {
                float v = (y+(j+.5f)/steps)*96/dpi.y - m.y;
                for (unsigned i = 0; i < steps; ++i) {
                    float u = (x+(i+.5f)/steps)*96/dpi.x - m.x;
                    Point p = {(m.d*u-m.c*v)/det, (m.a*v-m.b*u)/det};
                    samples += kind == LINE ? on_line(box, p, half)
                               : inside(shape, p, half) && (!stroke || !inside(shape, p, -half));
                }
            }
            if (samples)
                row[x] = mix(t, paint.image ? paint_at(&paint, x + .5f, y + .5f, (float)samples/(steps*steps))
                                            : source[samples], row[x], samples*255/(steps*steps));
        }
    }
    paint_end(t, &paint);
}
static void line(Target *t, Point a, Point b, Brush *p, float width, StrokeStyle *style) {
    raster(t, (Rounded){{a.x,a.y,b.x,b.y},0,0}, p, 1, width, style, LINE);
}
static void rectangle(Target *t, const Box *r, Brush *p, float width, StrokeStyle *style) {
    if (r) raster(t, (Rounded){*r,0,0}, p, 1, width, style, RECTANGLE);
}
static void fill_rect(Target *t, const Box *r, Brush *p) {
    if (r) raster(t, (Rounded){*r,0,0}, p, 0, 0, NULL, RECTANGLE);
}
static void rounded(Target *t, const Rounded *r, Brush *p, float width, StrokeStyle *style) {
    if (r) raster(t, *r, p, 1, width, style, ROUNDED);
}
static void fill_round(Target *t, const Rounded *r, Brush *p) {
    if (r) raster(t, *r, p, 0, 0, NULL, ROUNDED);
}
static Rounded ellipse_rect(const Ellipse *e) {
    float x = e->center.x, y = e->center.y;
    return (Rounded){{x-e->x,y-e->y,x+e->x,y+e->y},e->x,e->y};
}
static void ellipse(Target *t, const Ellipse *e, Brush *p, float width, StrokeStyle *style) {
    if (e) raster(t, ellipse_rect(e), p, 1, width, style, ELLIPSE);
}
static void fill_ellipse(Target *t, const Ellipse *e, Brush *p) {
    if (e) raster(t, ellipse_rect(e), p, 0, 0, NULL, ELLIPSE);
}

// Unsupported creation methods must clear the actual output for each ABI
// slot. Unsupported void drawing methods report failure at Flush/EndDraw.
static Hr absent(void *self, void **out) {
    GFX_COUNT(GS_D2D_UNSUPPORTED_CREATE);
    (void)self;
    if (!out) return POINTER;
    *out = NULL;
    return UNSUPPORTED;
}
static Hr absent1(void *self, uintptr_t a, void **out) {
    (void)a; return absent(self, out);
}
static Hr absent2(void *self, uintptr_t a, uintptr_t b, void **out) {
    (void)b; return absent1(self, a, out);
}
static Hr absent3(void *self, uintptr_t a, uintptr_t b, uintptr_t c, void **out) {
    (void)c; return absent2(self, a, b, out);
}
static Hr absent4(void *self, uintptr_t a, uintptr_t b, uintptr_t c, uintptr_t d, void **out) {
    (void)d; return absent3(self, a, b, c, out);
}
// Count unsupported creation by resource kind only in profiling builds.
#ifdef WXE_GRAPHICS_STATS
#define MISSING(name, fallback) name
#define COUNT_MISSING(name, counter, fallback, args, ...) \
    static Hr name args { GFX_COUNT(counter); return fallback(__VA_ARGS__); }
#define ONE(name, counter) COUNT_MISSING(name, counter, absent1, \
    (void *s, uintptr_t a, void **out), s, a, out)
#define THREE(name, counter) COUNT_MISSING(name, counter, absent3, \
    (void *s, uintptr_t a, uintptr_t b, uintptr_t c, void **out), s, a, b, c, out)
#define FOUR(name, counter) COUNT_MISSING(name, counter, absent4, \
    (void *s, uintptr_t a, uintptr_t b, uintptr_t c, uintptr_t d, void **out), s, a, b, c, d, out)
THREE(no_image_brush, GS_BRUSH_IMAGE)
THREE(no_gradient, GS_GRADIENT)
FOUR(no_stops, GS_GRADIENT)
COUNT_MISSING(no_command_list, GS_COMMAND_LIST, absent, (void *s, void **out), s, out)
ONE(no_color_source, GS_COLOR_CONTEXT)
THREE(no_color_space, GS_COLOR_CONTEXT)
ONE(no_subproperties, GS_SUBPROPERTIES)
ONE(no_gdi_metafile, GS_METAFILE)
#undef ONE
#undef THREE
#undef FOUR
#undef COUNT_MISSING
#else
#define MISSING(name, fallback) fallback
#endif
static Hr no_effect(void *self) { (void)self; return UNSUPPORTED; }
static Hr unsupported_bitmap(void *self) {
    GFX_COUNT(GS_D2D_UNSUPPORTED_BITMAP);
    return no_effect(self);
}
#include "d2d_effects.h"
#include "d2d_graph.h"
static void unsupported_draw(Target *t) {
    GFX_COUNT(GS_D2D_UNSUPPORTED_DRAW);
    LOCK(t->base.owner);
    fail(t, UNSUPPORTED);
}
#include "d2d_bitmap.h"
#include "d2d_mesh.h"
#include "d2d_path.h"
#include "d2d_layer.h"
static void pop_clip(Target *t) {
    LOCK(t->base.owner);
    if (!ready(t)) return;
    if (t->depth <= (t->layers ? t->layers->depth + 1 : 0)) fail(t, UNBALANCED);
    else --t->depth;
}
#undef WIC_CALL
static void text_params(Target *t, Object *p) {
    LOCK(t->base.owner);
    if (p) ((unsigned (*)(Object *))p->methods[1])(p);
    Object *old = t->text_params;
    t->text_params = p;
    if (old) ((unsigned (*)(Object *))old->methods[2])(old);
}
static void get_text_params(Target *t, Object **out) {
    if (!out) return;
    LOCK(t->base.owner);
    Object *p = t->text_params;
    if (p) ((unsigned (*)(Object *))p->methods[1])(p);
    *out = p;
}

// A factory creates an independent resource domain on every call, even
// for the same DXGI device. QueryInterface retains that device until release.
static Hr create_device(Factory *f, Surface *dxgi, Device **out) {
    if (!out) return POINTER;
    *out = NULL;
    if (!dxgi) return BAD_ARG;
    Surface *held = NULL;
    Hr result = SURFACE_FN(dxgi, 0, const Guid *, Surface **)(dxgi, &dxgi_id, &held);
    if (result) return result;
    if (!held) return NO_INTERFACE;
    Device *d = create(f, device_methods, sizeof *d);
    if (!d) {
        SURFACE_FN(held, 2)(held);
        return NO_MEMORY;
    }
    d->dxgi = held;
    *out = d;
    return 0;
}
static void set_texture_limit(Device *d, uint64_t bytes) {
    __atomic_store_n(&d->cache_limit, bytes, __ATOMIC_RELAXED);
}
static uint64_t get_texture_limit(Device *d) {
    return __atomic_load_n(&d->cache_limit, __ATOMIC_RELAXED);
}
static void purge_resources(Device *d, unsigned age) {
    // Surface storage is directly owned by live render targets, no cache yet.
    (void)d;
    (void)age;
}
static Hr create_context(Device *d, unsigned options, Target **out) {
    if (!out) return POINTER;
    *out = NULL;
    if (options & ~1u) return BAD_ARG;
    Target *t = create(d->base.owner, context_methods, sizeof *t);
    if (!t) return NO_MEMORY;
    t->device = d;
    retain(&d->base);
    t->matrix = identity;
    t->dpi = (Point){96,96};
    *out = t;
    return 0;
}
static unsigned device_priority(Device *d) {
    return __atomic_load_n(&d->priority, __ATOMIC_RELAXED);
}
static void set_device_priority(Device *d, unsigned priority) {
    // The CPU renderer has no queued GPU submissions to reorder.
    if (priority <= 1) __atomic_store_n(&d->priority, priority, __ATOMIC_RELAXED);
}
static const void *const device_methods[] = {
    query, retain, release, get_factory, create_context, absent3,
    set_texture_limit, get_texture_limit, purge_resources,
    device_priority, set_device_priority, create_context
};
#include "d2d_state.h"
static const void *const factory_methods[] = {
    query, retain, release, reload, desktop_dpi,
    /* Geometry, strokes, state, WIC, HWND, DXGI, DC (5..16). */
    shape_box, shape_rounded, shape_ellipse, shape_group, shape_transformed, path_create, stroke_create, create_state,
    create_wic, create_hwnd, create_surface, create_dc,
    /* ID2D1Factory1 (17..26). */
    create_device, stroke_create1, path_create, create_state1, MISSING(no_gdi_metafile, absent1),
    register_stream, register_string, unregister_effect, effects, effect_properties,
    create_device // ID2D1Factory2::CreateDevice
};
static const void *const brush_methods[] = {
    query, retain, release, get_factory, set_opacity, set_brush_matrix,
    get_opacity, get_brush_matrix, set_color, get_color
};
#include "dwrite.h"
static Hr shared_bitmap(Target *, const Guid *, void *, const BitmapDesc *, Target **);
// A compatible target and its bitmap share one mapped surface. The bitmap
// keeps its device alive and may outlive either render target.
static Hr compatible_bitmap(Target *t, Target **out) {
    if (!out) return POINTER;
    *out = t->bound;
    retain(&t->bound->base);
    return 0;
}

static Hr compatible(Target *t, const Point *logical, const Size *pixels,
                     const Format *format, unsigned options, Target **out) {
    if (!out) return POINTER;
    *out = NULL;
    if (options) return UNSUPPORTED; // GDI interop requires ID2D1GdiInteropRenderTarget.
    LOCK(t->base.owner);
    Size size = pixels ? *pixels : t->size;
    Point dpi = t->dpi;
    if (logical) {
        if (!(logical->x > 0 && logical->y > 0) ||
            !__builtin_isfinite(logical->x) || !__builtin_isfinite(logical->y)) return BAD_ARG;
        if (!pixels) {
            double w = (double)logical->x * dpi.x / 96, h = (double)logical->y * dpi.y / 96;
            if (!(w > 0 && w <= MAX_EDGE && h > 0 && h <= MAX_EDGE)) return BAD_ARG;
            size = (Size){(unsigned)w + (w > (unsigned)w), (unsigned)h + (h > (unsigned)h)};
        }
        dpi = (Point){size.w * 96.f / logical->x, size.h * 96.f / logical->y};
    }
    if (!size.w || !size.h || size.w > MAX_EDGE || size.h > MAX_EDGE) return BAD_ARG;
    Properties p = {.format = {t->format.dxgi, PREMULTIPLIED}, .dpi = dpi};
    if (format && format->dxgi) p.format.dxgi = format->dxgi;
    if (format && format->alpha) p.format.alpha = format->alpha;
    Hr hr = check_properties(&p, 0, 0);
    if (hr) return hr;
    // DC and HWND targets have no explicit device. Allocate a private
    // software domain on first use, shared only with derived resources.
    if (!t->device) {
        void *owner = NULL;
        hr = wxe_builtin_device(&owner);
        if (hr) return hr;
        Surface *adapter = owner;
        hr = create_device(t->base.owner, adapter, &t->device);
        SURFACE_FN(adapter, 2)(adapter);
        if (hr) return hr;
    }
    Target *image = NULL;
    BitmapDesc desc = {p.format, dpi};
    hr = bitmap_from_memory(t, size, NULL, 0, &desc, &image);
    if (hr) return hr;
    hr = surface_target(t->base.owner, image->surface, &p, 0, out);
    if (hr) { release(&image->base); return hr; }
    Target *child = *out;
    child->base.methods = compatible_methods;
    child->device = image->device; // borrowed from bound
    child->bound = image;
    return 0;
}

#define TARGET_METHODS \
    query, retain, release, get_factory, \
    /* Resource creation (4..14). */ \
    bitmap_from_memory, bitmap_from_wic, shared_bitmap, create_bitmap_brush, create_brush, \
    MISSING(no_stops, absent4), MISSING(no_gradient, absent3), MISSING(no_gradient, absent3), \
    compatible, layer_create, mesh_create, \
    /* Drawing (15..29). */ \
    line, rectangle, fill_rect, rounded, fill_round, ellipse, fill_ellipse, \
    draw_geometry, fill_geometry, fill_mesh, unsupported_draw, \
    draw_bitmap, dw_draw_text, dw_draw_layout, dw_draw_run, \
    /* Drawing state (30..46). */ \
    set_matrix, get_matrix, set_aa, get_aa, set_text_aa, get_text_aa, text_params, get_text_params, \
    set_tags, get_tags, layer_push, layer_pop, flush, save_state, restore_state, \
    push_clip, pop_clip, \
    /* Clear, BeginDraw, EndDraw, device metrics (47..56). */ \
    clear, begin, end_draw, get_format, set_dpi, get_dpi, get_size, get_pixels, maximum, supported

static const void *const compatible_methods[] = {TARGET_METHODS, compatible_bitmap};
static const void *const wic_methods[] = {TARGET_METHODS};
static const void *const surface_methods[] = {TARGET_METHODS};
static const void *const dc_methods[] = {TARGET_METHODS, bind_dc};
static const void *const window_methods[] = {TARGET_METHODS, check_window, resize, get_hwnd};

// A device context borrows its pixel mapping for one draw interval only.
// An ID2D1Bitmap1 retains its original surface, never a copy of the pixels.
typedef struct {
    Format format;
    Point dpi;
    unsigned options;
    void *color_context;
} BitmapProperties;
_Static_assert(sizeof(BitmapProperties) == 32, "D2D1_BITMAP_PROPERTIES1 ABI");

static Hr context_memory(Target *t, Size size, const uint8_t *data, unsigned pitch,
                         const BitmapProperties *props, Target **out) {
    if (!out) return POINTER;
    *out = NULL;
    if (!props) return BAD_ARG;
    if ((props->options & ~3u) || props->color_context) return UNSUPPORTED;
    BitmapDesc desc = {props->format, props->dpi};
    Hr hr = bitmap_from_memory(t, size, data, pitch, &desc, out);
    if (!hr) (*out)->options = props->options;
    return hr;
}
static Hr context_wic(Target *t, WicObject *source, const BitmapProperties *props, Target **out) {
    if (!out) return POINTER;
    *out = NULL;
    if (!props) return bitmap_from_wic(t, source, NULL, out);
    if ((props->options & ~3u) || props->color_context) return UNSUPPORTED;
    BitmapDesc desc = {props->format, props->dpi};
    Hr hr = bitmap_from_wic(t, source, &desc, out);
    if (!hr) (*out)->options = props->options;
    return hr;
}
static Hr context_bitmap(Target *t, Surface *s, const BitmapProperties *properties, Target **out) {
    if (!out) return POINTER;
    *out = NULL;
    if (!s) return BAD_ARG;
    unsigned options = properties ? properties->options : 1;
    if ((options & ~3u) || (properties && properties->color_context))
        return UNSUPPORTED;
    Surface *owner = NULL;
    Hr result = SURFACE_FN(s, 7, const Guid *, Surface **)(s, &dxgi_id, &owner);
    if (result || !owner) return WRONG_DOMAIN;
    int shared = owner == t->device->dxgi;
    SURFACE_FN(owner, 2)(owner);
    if (!shared) return WRONG_DOMAIN;
    Properties p = {0};
    if (properties) {
        p.format = properties->format;
        p.dpi = properties->dpi;
    }
    result = surface_target(t->base.owner, s, &p, options, out);
    if (result) return result;
    Target *image = *out;
    image->base.methods = bitmap_methods;
    image->options = options;
    image->device = t->device;
    retain(&image->device->base);
    return 0;
}
// Shared bitmaps keep the backing surface alive and reinterpret its metadata.
// A memory bitmap has a private software surface with no DXGI device of its
// own, so use the originating D2D device to validate its sharing domain.
static Hr shared_bitmap(Target *t, const Guid *iid, void *data, const BitmapDesc *desc,
                        Target **out) {
    static const Guid surface_id = {0xcafcb56c,0x6ac3,0x4889,{0xbf,0x47,0x9e,0x23,0xbb,0xd2,0x60,0xec}};
    GFX_COUNT(GS_SHARED_BITMAP);
    if (!out) return POINTER;
    *out = NULL;
    if (!iid || !data) return BAD_ARG;
    LOCK(t->base.owner);
    if (!t->device) return absent(t,(void **)out);
    if (same(iid,&surface_id)) {
        BitmapProperties props = {0};
        if (desc) {
            props.format = desc->format;
            props.dpi = desc->dpi;
        }
        Hr hr = context_bitmap(t,data,&props,out);
        if (!hr) GFX_COUNT(GS_SHARED_CREATED);
        return hr;
    }
    if (!same(iid,&bitmap_id) && !same(iid,&bitmap1_id)) return absent(t,(void **)out);
    Target *src = data;
    if (src->base.methods != bitmap_methods) return BAD_ARG;
    if (!shared_device(src->device,t->device)) return WRONG_DOMAIN;
    if (!src->surface) return absent(t,(void **)out);
    Properties props = {.format = src->format, .dpi = src->dpi};
    if (desc) {
        if (desc->format.dxgi) props.format.dxgi = desc->format.dxgi;
        if (desc->format.alpha) props.format.alpha = desc->format.alpha;
        props.dpi = desc->dpi;
    }
    Hr hr = surface_target(t->base.owner,src->surface,&props,src->options,out);
    if (hr) return hr;
    Target *image = *out;
    image->base.methods = bitmap_methods;
    image->options = src->options;
    image->device = t->device;
    retain(&image->device->base);
    GFX_COUNT(GS_SHARED_CREATED);
    return 0;
}
static void context_device(Target *t, Device **out) {
    if (!out) return;
    retain(&t->device->base);
    *out = t->device;
}
static void get_target(Target *t, Target **out) {
    LOCK(t->base.owner);
    if (!out) return;
    *out = t->bound;
    if (t->bound) retain(&t->bound->base);
}
static void set_target(Target *t, Target *image) {
    LOCK(t->base.owner);
    if (image && (image->base.methods != bitmap_methods || !shared_device(image->device, t->device))) {
        GFX_COUNT(GS_BAD_TARGET);
        fail(t, WRONG_DOMAIN);
        return;
    }
    if (image && !(image->options & 1)) {
        fail(t, 0x88990024); // D2DERR_INVALID_TARGET
        return;
    }
    if (image == t->bound) return;
    if (t->layers) { fail(t, UNBALANCED); layers_drop(t); }
    if (t->drawing) GFX_COUNT(GS_REBIND);
    if (t->drawing) { fail(t, WRONG_STATE); return; }
    if (image) retain(&image->base);
    if (t->bound) release(&t->bound->base);
    t->bound = image;
    t->surface = image ? image->surface : NULL;
    t->wic = image ? image->wic : NULL;
    t->d3d_backend = image ? image->d3d_backend : 0;
    t->size = image ? image->size : (Size){0,0};
    t->format = image ? image->format : (Format){0,0};
    t->clip[0] = (Rect){0,0,(int)t->size.w,(int)t->size.h};
}
static Hr image_surface(Target *image, Surface **out) {
    if (!out) return POINTER;
    *out = image->surface;
    if (!*out) return UNSUPPORTED;
    SURFACE_FN(*out, 1)(*out);
    return 0;
}
static unsigned image_options(Target *image) { return image->options; }
static void no_color_context(Target *image, void **out) {
    (void)image;
    if (out) *out = NULL;
}
static int context_format(Target *t, unsigned format) { (void)t; return format == BGRA8; }
static int context_precision(Target *t, unsigned precision) { (void)t; return precision == 1; }
static void set_render_controls(Target *t, const unsigned *controls) {
    LOCK(t->base.owner);
    if (controls) __builtin_memcpy(t->controls, controls, sizeof t->controls);
}
static void get_render_controls(Target *t, unsigned *out) {
    LOCK(t->base.owner);
    if (out) __builtin_memcpy(out, t->controls, sizeof t->controls);
}
static void set_units(Target *t, unsigned units) {
    LOCK(t->base.owner);
    if (units > 1) { fail(t, BAD_ARG); return; }
    if (units) GFX_COUNT(GS_PIXEL_UNITS);
    t->units = units;
}
static unsigned get_units(Target *t) {
    LOCK(t->base.owner);
    return t->units;
}
static const void *const bitmap_methods[] = {
    query, retain, release, get_factory, get_size, get_pixels, get_format, get_dpi,
    unsupported_bitmap, unsupported_bitmap, bitmap_upload, no_color_context, image_options, image_surface,
    unsupported_bitmap, unsupported_bitmap
};
#include "d2d_svg.h"
static const void *const context_methods[] = {
    TARGET_METHODS,
    // Creation (57..67), queries (68..72).
    context_memory, context_wic, MISSING(no_color_space, absent3),
    MISSING(no_color_source, absent1), MISSING(no_color_source, absent1), context_bitmap, create_effect,
    no_effect, MISSING(no_image_brush, absent3), create_bitmap_brush,
    MISSING(no_command_list, absent), context_format, context_precision,
    local_image_bounds, world_image_bounds, no_effect,
    // Device, target and rendering state (73..81).
    context_device, set_target, get_target, set_render_controls, get_render_controls,
    set_primitive, get_primitive, set_units, get_units,
    // Draw and invalidation (82..91).
    dw_context_run, context_draw_image, unsupported_draw, context_draw_bitmap, layer_push1,
    no_effect, no_effect, no_effect, no_effect, unsupported_draw,
    realize_fill, realize_stroke, draw_realization,
    // Context2: ink, gradient mesh and image sources (95..105).
    no_effect, no_effect, no_effect, no_effect, no_effect, no_effect, no_effect,
    unsupported_draw, unsupported_draw, unsupported_draw, no_effect,
    // Context3 and 4: sprite batches and color glyphs (106..114).
    absent, unsupported_draw, absent, unsupported_draw, unsupported_draw,
    unsupported_draw, unsupported_draw, no_effect, no_effect,
    // Context5 (115..118).
    svg_create, svg_draw, no_effect, no_effect
};
