// SPDX-License-Identifier: MIT
// PE32 Direct3D 9. Rasterize transformed, diffuse triangles directly
// into a private color buffer. Only Present touches the WXE window canvas.
#include "runtime.h"

void *malloc(size_t);
void free(void *);
int __stdcall GetSystemMetrics(int);
int __stdcall GetWindowRect(u32, void *);
int __stdcall SetWindowPos(u32, u32, int, int, int, int, u32);
int __stdcall GetClientRect(u32, void *);
u32 __stdcall GetDC(u32);
int __stdcall ReleaseDC(u32, u32);

#define INVALID 0x8876086cu
#define UNAVAILABLE 0x8876086au
#define LOST 0x88760868u
#define OOM 0x8007000eu
#define CALL __stdcall

typedef struct {
    u32 width, height, format, count, samples, quality, swap, window;
    u32 windowed, depth, depth_format, flags, refresh, interval;
} Params;
typedef struct {
    int l, t, r, b;
} Rect;
typedef struct {
    u32 x, y, w, h;
    float near_z, far_z;
} View;
typedef struct {
    void *const *vt;
    u32 refs;
} Object;
typedef struct {
    Object base;
    Object *parent;
    u32 creation[4];
    Params pp;
    Rect saved;
    u32 expanded;
    u32 *pixels;
    View view;
    u32 scene, fvf, cull, locked;
    Object back;
} Device;
_Static_assert(sizeof(Params) == 56, "D3DPRESENT_PARAMETERS");
static void *const factory_vt[17], *const device_vt[119], *const surface_vt[17];

static void restore_window(Device *d) {
    if (d->expanded) {
        Rect r = d->saved;
        SetWindowPos(d->expanded, 0, r.l, r.t, r.r - r.l, r.b - r.t, 0x14);
        d->expanded = 0;
    }
}

static Device *owner(Object *s) { return (Device *)((u8 *)s - offsetof(Device, back)); }

// External back-buffer references keep the device alive. The device itself
// owns the embedded surface even when the external reference count is zero.
static u32 CALL retain(Object *o) {
    if (o->vt == surface_vt)
        retain(&owner(o)->base);
    return __atomic_add_fetch(&o->refs, 1, __ATOMIC_RELAXED);
}
static u32 CALL release(Object *o) {
    Device *device = o->vt == surface_vt ? owner(o) : NULL;
    u32 left = __atomic_sub_fetch(&o->refs, 1, __ATOMIC_ACQ_REL);
    if (device)
        release(&device->base);
    else if (!left) {
        if (o->vt == device_vt) {
            Device *d = (Device *)o;
            restore_window(d);
            free(d->pixels);
            release(d->parent);
        }
        free(o);
    }
    return left;
}
static u32 CALL query(Object *o, const u32 *iid, Object **out) {
    static const u32 ids[][4] = {{0, 0, 0xc0, 0x46000000},
                                 {0x81bdcbca, 0x426d64d4, 0x01ad8dae, 0x5c27f447},
                                 {0xd0223b96, 0x43fdbf7a, 0x3ba4bd92, 0xebb9820d},
                                 {0x0cfbaf3a, 0x429a9ff6, 0x79a2b399, 0x9bb8f86a},
                                 {0x05eec05d, 0x43628f7d, 0xbad199b9, 0x04c757f3}};
    if (!iid || !out)
        return 0x80004003;
    *out = NULL;
    for (u32 i = 0; i < 5; i++) {
        if ((i == 1 && o->vt != factory_vt) || (i == 2 && o->vt != device_vt) ||
            (i >= 3 && o->vt != surface_vt))
            continue;
        if (!__builtin_memcmp(iid, ids[i], 16)) {
            retain(o);
            *out = o;
            return 0;
        }
    }
    return 0x80004002;
}
static u32 CALL one(Object *o) {
    (void)o;
    return 1;
}
static u32 CALL identifier(Object *o, u32 adapter, u32 flags, char *out) {
    (void)o;
    if (adapter || !out || (flags & ~2u))
        return INVALID;
    __builtin_memset(out, 0, 1100);
    static const char name[] = "WXE software rasterizer";
    __builtin_memcpy(out, "d3d9.dll", 9);
    __builtin_memcpy(out + 512, name, sizeof name);
    __builtin_memcpy(out + 1024, "\\\\.\\DISPLAY1", 13);
    return 0;
}
// Keep the physical mode unchanged. Present scales these logical modes
// to the same desktop-sized client surface, without duplicate resolutions.
static u32 mode_list(u32 list[][2]) {
    u32 w = GetSystemMetrics(0), h = GetSystemMetrics(1);
    if (!w || !h) return 0;
    list[0][0] = w;
    list[0][1] = h;
    u32 n = 1;
    static const u32 sizes[][2] = {{640,480},{800,600},{1024,768},{1280,720}};
    for (unsigned i = 0; i < sizeof sizes / sizeof sizes[0]; i++) {
        u32 x = sizes[i][0], y = sizes[i][1];
        if (x <= w && y <= h && (x != w || y != h)) {
            list[n][0] = x;
            list[n++][1] = y;
        }
    }
    return n;
}
static u32 CALL modes(Object *o, u32 adapter, u32 format) {
    (void)o;
    u32 list[5][2];
    return !adapter && format == 22 ? mode_list(list) : 0;
}
static u32 CALL display(Object *o, u32 adapter, u32 *out) {
    (void)o;
    if (adapter || !out)
        return INVALID;
    out[0] = GetSystemMetrics(0);
    out[1] = GetSystemMetrics(1);
    out[2] = 60;
    out[3] = 22;
    return out[0] && out[1] ? 0 : UNAVAILABLE;
}
static u32 CALL enumerate(Object *o, u32 adapter, u32 format, u32 index, u32 *out) {
    (void)o;
    u32 list[5][2];
    if (!out || adapter || format != 22 || index >= mode_list(list)) return INVALID;
    out[0] = list[index][0];
    out[1] = list[index][1];
    out[2] = 60;
    out[3] = format;
    return 0;
}
static u32 CALL monitor(Object *o, u32 adapter) {
    (void)o;
    return !adapter;
}
static u32 CALL check(Object *o, u32 adapter, u32 type, u32 mode, u32 color, u32 windowed) {
    (void)o;
    if (adapter)
        return INVALID;
    return type == 1 && mode == 22 && ((windowed && !color) || color == 21 || color == 22)
               ? 0
               : UNAVAILABLE;
}
static u32 CALL format(Object *o, u32 adapter, u32 type, u32 mode, u32 usage, u32 resource,
                       u32 color) {
    if (resource != 1 || !color || usage != 1)
        return UNAVAILABLE;
    return check(o, adapter, type, mode, color, 1);
}
static u32 CALL samples(Object *o, u32 adapter, u32 type, u32 color, u32 windowed, u32 sample,
                        u32 *quality) {
    if (sample || !color)
        return UNAVAILABLE;
    u32 hr = check(o, adapter, type, 22, color, windowed);
    if (!hr && quality)
        *quality = 1;
    return hr;
}
static u32 CALL caps(Object *o, u32 adapter, u32 type, u32 *out) {
    (void)o;
    if (adapter || !out)
        return INVALID;
    if (type != 1)
        return UNAVAILABLE;
    __builtin_memset(out, 0, 304);
    out[0] = type;
    out[5] = 0x80000000; // immediate presentation
    out[8] = 0x70;       // all cull modes
    out[14] = 8;         // Gouraud RGB
    out[45] = 65535;     // MaxPrimitiveCount
    out[47] = 1;
    out[48] = 2048;
    out[58] = 1; // adapters in group
    out[60] = 1; // simultaneous render targets
    return 0;
}
static u32 CALL device_caps(Device *d, u32 *out) { return caps(d->parent, 0, 1, out); }
static u32 CALL creation(Device *d, u32 *out) {
    if (!out)
        return INVALID;
    __builtin_memcpy(out, d->creation, 16);
    return 0;
}
static u32 give(Object *o, Object **out) {
    if (!out)
        return INVALID;
    retain(o);
    *out = o;
    return 0;
}
static u32 CALL parent(Device *d, Object **out) { return give(d->parent, out); }
static u32 CALL get_device(Object *s, Object **out) { return give(&owner(s)->base, out); }
static u32 CALL target(Device *d, u32 index, Object **out) {
    return index ? INVALID : give(&d->back, out);
}
static u32 CALL back(Device *d, u32 chain, u32 index, u32 type, Object **out) {
    return chain || type ? INVALID : target(d, index, out);
}
static u32 CALL desc(Object *s, u32 *out) {
    if (!out)
        return INVALID;
    Params *p = &owner(s)->pp;
    u32 info[8] = {p->format, 1, 1, 0, 0, 0, p->width, p->height};
    __builtin_memcpy(out, info, sizeof info);
    return 0;
}
typedef struct {
    u32 pitch;
    u32 *bits;
} Locked;
static u32 CALL lock_rect(Object *s, Locked *out, const Rect *rect, u32 flags) {
    Device *d = owner(s);
    if (!out || !(d->pp.flags & 1) || d->locked || flags & ~0x10u)
        return INVALID;
    u32 offset = 0;
    if (rect) {
        if (rect->l < 0 || rect->t < 0 || rect->l >= rect->r || rect->t >= rect->b ||
            (u32)rect->r > d->pp.width || (u32)rect->b > d->pp.height)
            return INVALID;
        offset = rect->t * d->pp.width + rect->l;
    }
    d->locked = 1;
    *out = (Locked){4 * d->pp.width, d->pixels + offset};
    return 0;
}
static u32 CALL unlock_rect(Object *s) {
    Device *d = owner(s);
    if (!d->locked)
        return INVALID;
    d->locked = 0;
    return 0;
}
static u32 CALL reset(Device *d, Params *params) {
    if (!params || d->back.refs || d->scene || d->locked)
        return INVALID;
    Params p = *params;
    if (!p.window)
        p.window = d->creation[2];
    Rect r;
    if (!p.window || !GetClientRect(p.window, &r))
        return INVALID;
    u32 list[5][2];
    if (!p.windowed) {
        u32 count = mode_list(list), i = 0;
        while (i < count && (list[i][0] != p.width || list[i][1] != p.height)) i++;
        if (i == count || (p.refresh && p.refresh != 60)) return INVALID;
    }
    if (!p.width)
        p.width = r.r;
    if (!p.height)
        p.height = r.b;
    if (!p.width || !p.height || p.width > 8192 || p.height > 8192 ||
        p.width * p.height > 16777216 || p.count > 1 || (p.windowed && p.refresh) || p.quality)
        return INVALID;
    if (check(d->parent, 0, 1, 22, p.format, p.windowed) || p.samples || p.depth ||
        (p.swap != 1 && p.swap != 3) || p.flags & ~1u || (p.interval && p.interval != 0x80000000))
        return UNAVAILABLE;
    p.count = 1;
    if (!p.format)
        p.format = 22;
    size_t size = 4 * p.width * p.height;
    u32 *pixels = malloc(size);
    if (!pixels)
        return OOM;
    __builtin_memset(pixels, 0, size);
    if (!p.windowed && d->expanded != p.window) {
        Rect original;
        if (!GetWindowRect(p.window, &original) ||
            !SetWindowPos(p.window, 0, 0, 0, list[0][0], list[0][1], 0x14)) {
            free(pixels);
            return LOST;
        }
        restore_window(d);
        d->saved = original;
        d->expanded = p.window;
    } else if (p.windowed) {
        restore_window(d);
    }
    if (d->pixels)
        free(d->pixels);
    d->pixels = pixels;
    d->pp = *params = p;
    d->view = (View){0, 0, p.width, p.height, 0, 1};
    d->fvf = 0;
    d->cull = 3;
    return 0;
}
static u32 CALL create(Object *o, u32 adapter, u32 type, u32 focus, u32 flags, Params *p,
                       Device **out) {
    if (!out)
        return INVALID;
    *out = NULL;
    if (adapter || !p)
        return INVALID;
    // Software vertex processing, optionally preserving the caller's FPU state.
    if (type != 1 || (flags & ~2u) != 0x20)
        return UNAVAILABLE;
    Device *d = malloc(sizeof *d);
    if (!d)
        return OOM;
    *d = (Device){.base = {device_vt, 1},
                  .parent = o,
                  .creation = {adapter, type, focus, flags},
                  .back = {surface_vt, 0}};
    u32 hr = reset(d, p);
    if (hr) {
        free(d);
        return hr;
    }
    retain(o);
    *out = d;
    return 0;
}
static u32 CALL cooperative(Device *d) {
    Rect r;
    return GetClientRect(d->pp.window, &r) ? 0 : LOST;
}
static u32 CALL present(Device *d, const Rect *src, const Rect *dst, u32 window,
                        const void *dirty) {
    if (d->scene || d->locked)
        return INVALID;
    if (src || dst || dirty)
        return UNAVAILABLE;
    if (!window)
        window = d->pp.window;
    u32 dc = GetDC(window);
    if (!dc)
        return LOST;
    int w, h;
    u32 *to = wxe_dc_pixels(dc, &w, &h);
    int valid = to && w > 0 && h > 0;
    if (valid) {
        for (int y = 0; y < h; y++) {
            const u32 *row = d->pixels + (y * d->pp.height / h) * d->pp.width;
            if ((u32)w == d->pp.width) {
                for (int x = 0; x < w; x++)
                    *to++ = row[x] | 0xff000000;
            } else {
                for (int x = 0; x < w; x++)
                    *to++ = row[x * d->pp.width / w] | 0xff000000;
            }
        }
        wxe_dc_dirty(dc);
    }
    return ReleaseDC(window, dc) && valid ? 0 : LOST;
}
static u32 CALL begin(Device *d) {
    if (d->scene || d->locked)
        return INVALID;
    d->scene = 1;
    return 0;
}
static u32 CALL end(Device *d) {
    if (!d->scene)
        return INVALID;
    d->scene = 0;
    return 0;
}
static u32 CALL set_view(Device *d, const View *v) {
    if (!v || !v->w || !v->h || v->x >= d->pp.width || v->y >= d->pp.height ||
        v->w > d->pp.width - v->x || v->h > d->pp.height - v->y ||
        !(v->near_z >= 0 && v->near_z <= v->far_z && v->far_z <= 1))
        return INVALID;
    d->view = *v;
    return 0;
}
static u32 CALL get_view(Device *d, View *v) {
    if (!v)
        return INVALID;
    *v = d->view;
    return 0;
}
static u32 CALL set_fvf(Device *d, u32 fvf) {
    if (fvf != 0x44)
        return UNAVAILABLE;
    d->fvf = fvf;
    return 0;
}
static u32 CALL get_fvf(Device *d, u32 *out) {
    if (!out)
        return INVALID;
    *out = d->fvf;
    return 0;
}
static u32 CALL set_state(Device *d, u32 state, u32 value) {
    if (state != 22)
        return UNAVAILABLE;
    if (!value || value > 3)
        return INVALID;
    d->cull = value;
    return 0;
}
static u32 CALL get_state(Device *d, u32 state, u32 *out) {
    if (!out)
        return INVALID;
    if (state != 22)
        return UNAVAILABLE;
    *out = d->cull;
    return 0;
}
static int low(int a, int b) { return a < b ? a : b; }
static int high(int a, int b) { return a > b ? a : b; }
static Rect bounds(Device *d) {
    View v = d->view;
    return (Rect){v.x, v.y, v.x + v.w, v.y + v.h};
}
static u32 CALL clear(Device *d, u32 count, const Rect *rects, u32 flags, u32 color, float z,
                      u32 stencil) {
    (void)z;
    (void)stencil;
    if (d->locked || flags != 1 || (!!rects != !!count))
        return INVALID;
    Rect v = bounds(d);
    for (u32 i = 0; i < (count ? count : 1); i++) {
        Rect r = rects ? rects[i] : v;
        for (int y = high(v.t, r.t); y < low(v.b, r.b); y++)
            for (int x = high(v.l, r.l); x < low(v.r, r.r); x++)
                d->pixels[y * d->pp.width + x] = color;
    }
    return 0;
}

typedef struct {
    float x, y, z, rhw;
    u32 color;
} Vertex;
static float edge(const Vertex *a, const Vertex *b, float x, float y) {
    return (b->x - a->x) * (y - a->y) - (b->y - a->y) * (x - a->x);
}
static int inside(float e, const Vertex *a, const Vertex *b) {
    return e > 0 || (e == 0 && (b->y < a->y || (b->y == a->y && b->x > a->x)));
}
static void triangle(Device *d, const Vertex *a, const Vertex *b, const Vertex *c) {
    float area = edge(a, b, c->x, c->y);
    if (!area || (d->cull == 2 && area > 0) || (d->cull == 3 && area < 0))
        return;
    if (area < 0) {
        const Vertex *tmp = b;
        b = c;
        c = tmp;
        area = -area;
    }
    Rect v = bounds(d);
    int l = high(v.l, low(a->x, low(b->x, c->x))), t = high(v.t, low(a->y, low(b->y, c->y)));
    int r = low(v.r, 1 + high(a->x, high(b->x, c->x))),
        bot = low(v.b, 1 + high(a->y, high(b->y, c->y)));
    // D3D9 samples at integer pixel centers with the top-left fill rule.
    for (int y = t; y < bot; y++)
        for (int x = l; x < r; x++) {
            float wa = edge(b, c, x, y), wb = edge(c, a, x, y), wc = edge(a, b, x, y);
            if (!inside(wa, b, c) || !inside(wb, c, a) || !inside(wc, a, b))
                continue;
            u32 color = 0;
            for (u32 k = 0; k < 32; k += 8) {
                float f = (wa * ((a->color >> k) & 255) + wb * ((b->color >> k) & 255) +
                           wc * ((c->color >> k) & 255)) /
                          area;
                color |= (u32)(f >= 255 ? 255 : (int)(f + .5f)) << k;
            }
            d->pixels[y * d->pp.width + x] = color;
        }
}
static u32 CALL draw(Device *d, u32 type, u32 count, const u8 *data, u32 stride) {
    if (!d->scene || d->locked || !d->fvf || !data || !count || count > 65535 ||
        stride < sizeof(Vertex) || stride > 2048 || stride % 4)
        return INVALID;
    if (type != 4)
        return UNAVAILABLE;
    if (U(data) > UINT32_MAX - count * 3 * stride)
        return INVALID;
    for (u32 i = 0; i < count * 3; i++) {
        const Vertex *p = (const Vertex *)(data + i * stride);
        if (!(p->x >= -65536 && p->x <= 65536 && p->y >= -65536 && p->y <= 65536 && p->z >= 0 &&
              p->z <= 1 && p->rhw > 0))
            return INVALID;
    }
    for (u32 i = 0; i < count; i++, data += 3 * stride)
        triangle(d, (const Vertex *)data, (const Vertex *)(data + stride),
                 (const Vertex *)(data + 2 * stride));
    return 0;
}

// Every PE32 stdcall slot must pop its own exact byte count, even on failure.
#define ARG u32 __attribute__((unused))
#pragma clang diagnostic push
#pragma clang diagnostic ignored "-Wc2x-extensions"
static u32 CALL zero1(ARG) { return 0; }
static u32 CALL zero2(ARG, ARG) { return 0; }
static float CALL no_patch(ARG) { return 0; }
static u32 CALL no1(ARG) { return UNAVAILABLE; }
static u32 CALL no2(ARG, ARG) { return UNAVAILABLE; }
static u32 CALL no3(ARG, ARG, ARG) { return UNAVAILABLE; }
static u32 CALL no4(ARG, ARG, ARG, ARG) { return UNAVAILABLE; }
static u32 CALL no5(ARG, ARG, ARG, ARG, ARG) { return UNAVAILABLE; }
static u32 CALL no6(ARG, ARG, ARG, ARG, ARG, ARG) { return UNAVAILABLE; }
static u32 CALL no7(ARG, ARG, ARG, ARG, ARG, ARG, ARG) { return UNAVAILABLE; }
static u32 CALL no8(ARG, ARG, ARG, ARG, ARG, ARG, ARG, ARG) { return UNAVAILABLE; }
static u32 CALL no9(ARG, ARG, ARG, ARG, ARG, ARG, ARG, ARG, ARG) { return UNAVAILABLE; }
static u32 CALL no10(ARG, ARG, ARG, ARG, ARG, ARG, ARG, ARG, ARG, ARG) { return UNAVAILABLE; }
#pragma clang diagnostic pop
#undef ARG
static void *const factory_vt[17] = {query, retain,    release, no2,     one,    identifier,
                                     modes, enumerate, display, check,   format, samples,
                                     no6,   no5,       caps,    monitor, create};
static void *const surface_vt[17] = {query, retain,    release,     get_device, no5, no4,
                                     no2,   zero2,     zero1,       no1,        one, no3,
                                     desc,  lock_rect, unlock_rect, no2,        no2};
// clang-format off
static void *const device_vt[119]={
    /*   0 */ query,retain,release,cooperative,zero1,no1,parent,device_caps,display,creation,
    /*  10 */ no4,no4,zero2,no3,no3,one,reset,present,back,no3,
    /*  20 */ no2,no4,no3,no9,no10,no8,no7,no7,no9,no9,
    /*  30 */ no5,no3,no3,no3,no6,no4,no7,no3,target,no2,
    /*  40 */ no2,begin,end,clear,no3,no3,no3,set_view,get_view,no2,
    /*  50 */ no2,no3,no3,no3,no3,no3,no3,set_state,get_state,no3,
    /*  60 */ no1,no2,no2,no2,no3,no3,no4,no4,no4,no4,
    /*  70 */ no2,no3,no3,no2,no2,no2,no2,no2,one,no2,
    /*  80 */ no_patch,no4,no7,draw,no9,no7,no3,no2,no2,set_fvf,
    /*  90 */ get_fvf,no3,no2,no2,no4,no4,no4,no4,no4,no4,
    /* 100 */ no5,no5,no3,no3,no2,no2,no3,no2,no2,no4,
    /* 110 */ no4,no4,no4,no4,no4,no4,no4,no2,no3
};
// clang-format on

Object *WIN(Direct3DCreate9, 4) Direct3DCreate9(u32 sdk) {
    if ((sdk & 0x7fffffffu) != 32)
        return NULL;
    Object *o = malloc(sizeof *o);
    if (o)
        *o = (Object){factory_vt, 1};
    return o;
}
