// SPDX-License-Identifier: MIT
// DirectComposition for Win64: targets, visual trees and atomic commits.
// Included after d3d_swap.h in dxgi.c. A commit copies the pending state of
// every visual of the device. Only committed state reaches the window.
//
// The window has one pixel store, which GDI shares. The scene therefore keeps
// the pixels below its visuals and restores them when a visual moves away.
#pragma once
__declspec(dllimport) unsigned GetWindowThreadProcessId(uintptr_t, unsigned *);
__declspec(dllimport) unsigned GetCurrentProcessId(void);
__declspec(dllimport) int QueryPerformanceCounter(uint64_t *);
__declspec(dllimport) int QueryPerformanceFrequency(uint64_t *);

enum { DC_INVALID = 0x80070057, DC_DENIED = 0x80070005, DC_COMPOSED = 0x88980800 };
static const Guid dc_device_id = {0xc37ea93a,0xe7aa,0x450d,{0xb1,0x6f,0x97,0x46,0xcb,0x04,0x07,0xf3}};
static const Guid dc_target_id = {0xeacdd04c,0x117e,0x4e17,{0x88,0xf4,0xd1,0xb1,0x2b,0x0e,0x3d,0x89}};
static const Guid dc_visual_id = {0x4d93059d,0x097b,0x4651,{0x9a,0x60,0xf0,0xf2,0x51,0x16,0xe2,0xf3}};

typedef struct { float m[6]; } Matrix32; // m11 m12 m21 m22 dx dy
typedef struct Visual Visual;
typedef struct {
    float x, y;
    Matrix32 matrix;
    int clipped;
    float clip[4];
    Swap *content;
    Visual **children; // bottom to top, each entry holds a reference
    unsigned count;
} VisualState;
typedef struct CompDevice CompDevice;
struct Visual {
    Object base;
    CompDevice *device;
    Visual *next, *parent;
    int rooted, changed;
    VisualState pending, live;
};
static const void *const visual_methods[20];
typedef struct Target Target;
typedef struct Scene {
    struct Scene *next;
    uintptr_t window;
    Target *targets[2]; // below and above the child windows
    int width, height;
    uint32_t *store, *under, *shown; // one allocation
} Scene;
struct Target {
    Object base;
    CompDevice *device;
    Target *next;
    Scene *scene;
    unsigned top;
    Visual *pending, *live;
};
struct CompDevice {
    Object base;
    Visual *visuals;
    Target *targets;
};

static unsigned comp_locked;
static Scene *scenes;
static void swap_lock(void) {
    while (__atomic_exchange_n(&comp_locked, 1, __ATOMIC_ACQUIRE)) Sleep(0);
}
static void swap_unlock(void) { __atomic_store_n(&comp_locked, 0, __ATOMIC_RELEASE); }

static const Matrix32 identity = {{1, 0, 0, 1, 0, 0}};
static Matrix32 multiply(const Matrix32 *a, const Matrix32 *b) {
    const float *p = a->m, *q = b->m;
    return (Matrix32){{p[0] * q[0] + p[1] * q[2], p[0] * q[1] + p[1] * q[3],
                       p[2] * q[0] + p[3] * q[2], p[2] * q[1] + p[3] * q[3],
                       p[4] * q[0] + p[5] * q[2] + q[4], p[4] * q[1] + p[5] * q[3] + q[5]}};
}
static int floor_of(float v) {
    if (!(v > -1e9f)) return -1000000000;
    if (v > 1e9f) return 1000000000;
    int n = (int)v;
    return n > v ? n - 1 : n;
}
typedef struct { int l, t, r, b; } Box;
static void intersect(Box *a, float l, float t, float r, float b) {
    // Pixel centers decide, as for every aliased Direct3D rectangle.
    int v[4] = {floor_of(l + .5f), floor_of(t + .5f), floor_of(r + .5f), floor_of(b + .5f)};
    if (v[0] > a->l) a->l = v[0];
    if (v[1] > a->t) a->t = v[1];
    if (v[2] < a->r) a->r = v[2];
    if (v[3] < a->b) a->b = v[3];
}
// The axis-aligned bounds of a transformed rectangle.
static void bound(Box *box, const Matrix32 *m, float l, float t, float r, float b) {
    float x[4] = {l, r, l, r}, y[4] = {t, t, b, b}, lo[2] = {0, 0}, hi[2] = {0, 0};
    for (int i = 0; i < 4; ++i) {
        float p[2] = {x[i] * m->m[0] + y[i] * m->m[2] + m->m[4],
                      x[i] * m->m[1] + y[i] * m->m[3] + m->m[5]};
        for (int k = 0; k < 2; ++k) {
            if (!i || p[k] < lo[k]) lo[k] = p[k];
            if (!i || p[k] > hi[k]) hi[k] = p[k];
        }
    }
    intersect(box, lo[0], lo[1], hi[0], hi[1]);
}
static uint32_t blend_over(uint32_t s, uint32_t d) {
    unsigned a = 255 - (s >> 24);
    if (!a) return s;
    if (a == 255 && !s) return d;
    uint32_t rb = (d & 0xff00ff) * a + 0x800080, ag = ((d >> 8) & 0xff00ff) * a + 0x800080;
    rb = ((rb + ((rb >> 8) & 0xff00ff)) >> 8) & 0xff00ff;
    ag = (ag + ((ag >> 8) & 0xff00ff)) & 0xff00ff00;
    // Premultiplied sources stay in range. Clamp the ones that do not.
    uint32_t x = (s & 0xff00ff) + rb, y = ((s >> 8) & 0xff00ff) + (ag >> 8);
    x |= 0x1000100 - ((x >> 8) & 0xff00ff);
    y |= 0x1000100 - ((y >> 8) & 0xff00ff);
    return (x & 0xff00ff) | ((y & 0xff00ff) << 8);
}
static void draw_visual(const Visual *v, const Matrix32 *above, Box box, uint32_t *out, int w) {
    const VisualState *s = &v->live;
    // Offsets apply after the visual's own transform.
    Matrix32 move = identity, m;
    move.m[4] = s->x;
    move.m[5] = s->y;
    m = multiply(&s->matrix, &move);
    m = multiply(&m, above);
    if (s->clipped) bound(&box, &m, s->clip[0], s->clip[1], s->clip[2], s->clip[3]);
    if (box.l >= box.r || box.t >= box.b) return;
    const CpuSurface *src = s->content ? s->content->front : NULL;
    float det = m.m[0] * m.m[3] - m.m[1] * m.m[2];
    if (src && det) {
        Box at = box;
        unsigned opaque = s->content->alpha == ALPHA_PREMULTIPLIED &&
                          dx_linear_format(src->desc.format) != DX_BGRX8 ? 0 : 0xff000000u;
        bound(&at, &m, 0, 0, src->desc.width, src->desc.height);
        for (int y = at.t; y < at.b; ++y) {
            uint32_t *row = out + (size_t)y * w;
            for (int x = at.l; x < at.r; ++x) {
                float px = x + .5f - m.m[4], py = y + .5f - m.m[5];
                int sx = floor_of((px * m.m[3] - py * m.m[2]) / det);
                int sy = floor_of((py * m.m[0] - px * m.m[1]) / det);
                if (sx < 0 || sy < 0 || (unsigned)sx >= src->desc.width || (unsigned)sy >= src->desc.height)
                    continue;
                const uint32_t *line = (const uint32_t *)(src->pixels + (size_t)sy * src->pitch);
                row[x] = blend_over(swap_pixel(src, line[sx]) | opaque, row[x]);
            }
        }
    }
    for (unsigned i = 0; i < s->count; ++i) draw_visual(s->children[i], &m, box, out, w);
}
static int scene_resize(Scene *s, int w, int h) {
    if (s->store && s->width == w && s->height == h) return 1;
    size_t n = (size_t)w * h;
    uint32_t *store = HeapAlloc(GetProcessHeap(), 8, n * 8);
    if (!store) return 0;
    if (s->store) HeapFree(GetProcessHeap(), 0, s->store);
    s->store = s->under = store;
    s->shown = store + n;
    s->width = w;
    s->height = h;
    return 1;
}
// Called with the composition lock held.
static void compose_scene(Scene *s) {
    uintptr_t dc = WxeGetSurface(s->window);
    void *token = dc ? wxe_begin_present(dc) : NULL;
    int w, h, pitch;
    uint32_t *to = token ? wxe_dc_pixels(dc, &w, &h, &pitch) : NULL;
    if (to && w > 0 && h > 0 && scene_resize(s, w, h)) {
        // Whatever differs from the last frame was drawn by GDI since.
        for (int y = 0; y < h; ++y) {
            const uint32_t *row = to + (ptrdiff_t)y * pitch;
            uint32_t *under = s->under + (size_t)y * w, *shown = s->shown + (size_t)y * w;
            for (int x = 0; x < w; ++x) {
                if (row[x] != shown[x]) under[x] = row[x];
                shown[x] = under[x];
            }
        }
        for (int i = 0; i < 2; ++i)
            if (s->targets[i] && s->targets[i]->live)
                draw_visual(s->targets[i]->live, &identity, (Box){0, 0, w, h}, s->shown, w);
        for (int y = 0; y < h; ++y)
            __builtin_memcpy(to + (ptrdiff_t)y * pitch, s->shown + (size_t)y * w, (size_t)w * 4);
        wxe_dc_dirty(dc);
        wxe_dc_present(dc);
    }
    wxe_end_present(token);
}
static int shows(const Visual *v, const Swap *swap) {
    if (v->live.content == swap) return 1;
    for (unsigned i = 0; i < v->live.count; ++i)
        if (shows(v->live.children[i], swap)) return 1;
    return 0;
}
static void compose_swap(Swap *swap) {
    for (Scene *s = scenes; s; s = s->next)
        for (int i = 0; i < 2; ++i)
            if (s->targets[i] && s->targets[i]->live && shows(s->targets[i]->live, swap)) {
                compose_scene(s);
                break;
            }
}

// A final release can cascade through a tree and back into the lock, so
// objects leave the lists under the lock and drop references outside.
static unsigned comp_release(CompDevice *d) {
    unsigned n = __atomic_sub_fetch(&d->base.refs, 1, __ATOMIC_ACQ_REL);
    if (!n) HeapFree(GetProcessHeap(), 0, d);
    return n;
}
static unsigned visual_release(Visual *v);
static void drop_state(VisualState *s) {
    if (s->content) swap_release(s->content);
    for (unsigned i = 0; i < s->count; ++i) visual_release(s->children[i]);
    if (s->children) HeapFree(GetProcessHeap(), 0, s->children);
    *s = (VisualState){0};
}
static unsigned visual_release(Visual *v) {
    unsigned n = __atomic_sub_fetch(&v->base.refs, 1, __ATOMIC_ACQ_REL);
    if (n) return n;
    swap_lock();
    for (Visual **p = &v->device->visuals; *p; p = &(*p)->next)
        if (*p == v) {
            *p = v->next;
            break;
        }
    for (unsigned i = 0; i < v->pending.count; ++i) v->pending.children[i]->parent = NULL;
    swap_unlock();
    drop_state(&v->pending);
    drop_state(&v->live);
    comp_release(v->device);
    HeapFree(GetProcessHeap(), 0, v);
    return 0;
}
static Hr simple_query(Object *o, const Guid *iid, const Guid *own, void **out) {
    if (!out) return POINTER;
    *out = NULL;
    if (!iid) return POINTER;
    if (!matches(iid, &unknown) && !matches(iid, own)) return NO_INTERFACE;
    retain(o);
    *out = o;
    return 0;
}
static Hr visual_query(Object *o, const Guid *iid, void **out) { return simple_query(o, iid, &dc_visual_id, out); }

static Hr visual_offset_x(Visual *v, float x) {
    swap_lock();
    v->pending.x = x;
    v->changed = 1;
    swap_unlock();
    return 0;
}
static Hr visual_offset_y(Visual *v, float y) {
    swap_lock();
    v->pending.y = y;
    v->changed = 1;
    swap_unlock();
    return 0;
}
static Hr visual_matrix(Visual *v, const Matrix32 *m) {
    if (!m) return DC_INVALID;
    swap_lock();
    v->pending.matrix = *m;
    v->changed = 1;
    swap_unlock();
    return 0;
}
// Transform, effect and clip objects cannot be created yet. NULL resets.
static Hr visual_transform(Visual *v, void *object) {
    return object ? DC_INVALID : visual_matrix(v, &identity);
}
static Hr visual_no_object(Visual *v, void *object) { (void)v; return object ? DC_INVALID : 0; }
static Hr visual_mode(Visual *v, unsigned mode) { (void)v; return mode == UINT32_MAX || mode < 2 ? 0 : DC_INVALID; }
static Hr visual_clip(Visual *v, const float *rect) {
    if (!rect) return DC_INVALID;
    swap_lock();
    v->pending.clipped = v->changed = 1;
    __builtin_memcpy(v->pending.clip, rect, sizeof v->pending.clip);
    swap_unlock();
    return 0;
}
static Hr visual_clip_object(Visual *v, void *object) {
    if (object) return DC_INVALID;
    swap_lock();
    v->pending.clipped = 0;
    v->changed = 1;
    swap_unlock();
    return 0;
}
static Hr visual_content(Visual *v, Object *content) {
    Swap *swap = NULL;
    if (content) {
        // Accept composition chains of this library, through any interface.
        if (content->methods != swap_methods) return DC_INVALID;
        swap = (Swap *)content;
        if (swap->desc.window) return DC_INVALID;
        retain(&swap->base);
    }
    swap_lock();
    Swap *old = v->pending.content;
    v->pending.content = swap;
    v->changed = 1;
    swap_unlock();
    if (old) swap_release(old);
    return 0;
}
static Hr visual_add(Visual *v, Visual *child, int above, Visual *beside) {
    if (!child || child->base.methods != visual_methods || child->device != v->device) return DC_INVALID;
    swap_lock();
    Hr hr = child->parent || child->rooted ? DC_INVALID : 0;
    for (Visual *p = v; p && !hr; p = p->parent) if (p == child) hr = DC_INVALID;
    VisualState *s = &v->pending;
    // Without a sibling, TRUE inserts below all children and FALSE above.
    unsigned at = above ? 0 : s->count;
    if (beside && !hr) {
        for (at = 0; at < s->count && s->children[at] != beside; ++at) {}
        if (at == s->count) hr = DC_INVALID;
        else if (above) ++at;
    }
    if (!hr) {
        Visual **list = HeapAlloc(GetProcessHeap(), 0, (s->count + 1) * sizeof(*list));
        if (!list) hr = NO_MEMORY;
        else {
            for (unsigned i = 0; i < s->count; ++i) list[i + (i >= at)] = s->children[i];
            list[at] = child;
            retain(&child->base);
            child->parent = v;
            if (s->children) HeapFree(GetProcessHeap(), 0, s->children);
            s->children = list;
            ++s->count;
            v->changed = 1;
        }
    }
    swap_unlock();
    return hr;
}
static Hr visual_remove(Visual *v, Visual *child) {
    swap_lock();
    VisualState *s = &v->pending;
    unsigned at = 0;
    while (at < s->count && s->children[at] != child) ++at;
    int found = at < s->count;
    if (found) {
        for (--s->count; at < s->count; ++at) s->children[at] = s->children[at + 1];
        child->parent = NULL;
        v->changed = 1;
    }
    swap_unlock();
    if (found) visual_release(child);
    return found ? 0 : DC_INVALID;
}
static Hr visual_remove_all(Visual *v) {
    swap_lock();
    Visual **list = v->pending.children;
    unsigned count = v->pending.count;
    v->pending.children = NULL;
    v->pending.count = 0;
    for (unsigned i = 0; i < count; ++i) list[i]->parent = NULL;
    v->changed = 1;
    swap_unlock();
    for (unsigned i = 0; i < count; ++i) visual_release(list[i]);
    if (list) HeapFree(GetProcessHeap(), 0, list);
    return 0;
}
static Hr visual_composite(Visual *v, unsigned mode) {
    (void)v;
    return mode == UINT32_MAX || !mode ? 0 : d3d_unsupported(NULL); // source over
}
// Overloads follow the reversed order of the Microsoft C++ vtable: the
// animation, transform object and clip object variants come first.
static const void *const visual_methods[20] = {
    visual_query, retain, visual_release, d3d_unsupported, visual_offset_x, d3d_unsupported,
    visual_offset_y, visual_transform, visual_matrix, visual_no_object, visual_no_object,
    visual_mode, visual_mode, visual_clip_object, visual_clip, visual_content, visual_add,
    visual_remove, visual_remove_all, visual_composite
};

static Hr target_query(Object *o, const Guid *iid, void **out) { return simple_query(o, iid, &dc_target_id, out); }
static unsigned target_release(Target *t) {
    unsigned n = __atomic_sub_fetch(&t->base.refs, 1, __ATOMIC_ACQ_REL);
    if (n) return n;
    swap_lock();
    for (Target **p = &t->device->targets; *p; p = &(*p)->next)
        if (*p == t) {
            *p = t->next;
            break;
        }
    Scene *s = t->scene;
    s->targets[t->top] = NULL;
    compose_scene(s); // uncovers the window
    if (!s->targets[!t->top]) {
        for (Scene **p = &scenes; *p; p = &(*p)->next)
            if (*p == s) {
                *p = s->next;
                break;
            }
    } else s = NULL;
    if (t->pending) t->pending->rooted = 0;
    swap_unlock();
    if (s) {
        if (s->store) HeapFree(GetProcessHeap(), 0, s->store);
        HeapFree(GetProcessHeap(), 0, s);
    }
    if (t->pending) visual_release(t->pending);
    if (t->live) visual_release(t->live);
    comp_release(t->device);
    HeapFree(GetProcessHeap(), 0, t);
    return 0;
}
static Hr target_root(Target *t, Visual *v) {
    if (v && (v->base.methods != visual_methods || v->device != t->device)) return DC_INVALID;
    swap_lock();
    Visual *old = t->pending;
    if (v && v != old && (v->parent || v->rooted)) {
        swap_unlock();
        return DC_INVALID;
    }
    if (v) {
        retain(&v->base);
        v->rooted = 1;
    }
    if (old && old != v) old->rooted = 0;
    t->pending = v;
    swap_unlock();
    if (old) visual_release(old);
    return 0;
}
static const void *const target_methods[] = {target_query, retain, target_release, target_root};

static Hr comp_query(Object *o, const Guid *iid, void **out) { return simple_query(o, iid, &dc_device_id, out); }
static Hr comp_target(CompDevice *d, uintptr_t window, int top, void **out) {
    if (!out) return DC_INVALID;
    *out = NULL;
    unsigned process = 0;
    if (!window || !GetWindowThreadProcessId(window, &process)) return DC_INVALID;
    if (process != GetCurrentProcessId()) return DC_DENIED;
    Target *t = HeapAlloc(GetProcessHeap(), 8, sizeof(*t));
    Scene *fresh = HeapAlloc(GetProcessHeap(), 8, sizeof(*fresh)), *s;
    Hr hr = t && fresh ? 0 : NO_MEMORY;
    top = !!top;
    if (!hr) {
        swap_lock();
        for (s = scenes; s && s->window != window; s = s->next) {}
        if (s && s->targets[top]) hr = DC_COMPOSED;
        else {
            if (!s) {
                s = fresh;
                fresh = NULL;
                s->window = window;
                s->next = scenes;
                scenes = s;
            }
            t->base = (Object){target_methods, 1};
            t->device = d;
            t->scene = s;
            t->top = top;
            t->next = d->targets;
            d->targets = t;
            s->targets[top] = t;
            retain(&d->base);
            *out = t;
        }
        swap_unlock();
    }
    if (fresh) HeapFree(GetProcessHeap(), 0, fresh);
    if (hr && t) HeapFree(GetProcessHeap(), 0, t);
    return hr;
}
static Hr comp_visual(CompDevice *d, void **out) {
    if (!out) return DC_INVALID;
    *out = NULL;
    Visual *v = HeapAlloc(GetProcessHeap(), 8, sizeof(*v));
    if (!v) return NO_MEMORY;
    v->base = (Object){visual_methods, 1};
    v->device = d;
    v->pending.matrix = v->live.matrix = identity;
    retain(&d->base);
    swap_lock();
    v->next = d->visuals;
    d->visuals = v;
    swap_unlock();
    *out = v;
    return 0;
}
// Replace the live state. The previous one leaves through *old, because its
// references may only be dropped outside the lock.
static int commit_visual(Visual *v, VisualState *old) {
    VisualState next = v->pending;
    if (next.count) {
        next.children = HeapAlloc(GetProcessHeap(), 0, next.count * sizeof(*next.children));
        if (!next.children) return 0;
        for (unsigned i = 0; i < next.count; ++i) {
            next.children[i] = v->pending.children[i];
            retain(&next.children[i]->base);
        }
    } else next.children = NULL;
    if (next.content) retain(&next.content->base);
    *old = v->live;
    v->live = next;
    v->changed = 0;
    return 1;
}
static Hr comp_commit(CompDevice *d) {
    typedef struct { VisualState state; Visual *root; } Old;
    swap_lock();
    unsigned count = 0, n = 0;
    Hr hr = 0;
    for (Visual *v = d->visuals; v; v = v->next) count += !!v->changed;
    for (Target *t = d->targets; t; t = t->next) ++count;
    Old *old = count ? HeapAlloc(GetProcessHeap(), 8, count * sizeof(*old)) : NULL;
    if (count && !old) hr = NO_MEMORY;
    for (Visual *v = d->visuals; v && !hr; v = v->next)
        if (v->changed && !commit_visual(v, &old[n++].state)) hr = NO_MEMORY;
    for (Target *t = d->targets; t && !hr; t = t->next) {
        old[n++].root = t->live;
        t->live = t->pending;
        if (t->live) retain(&t->live->base);
    }
    if (!hr)
        for (Scene *s = scenes; s; s = s->next)
            if ((s->targets[0] && s->targets[0]->device == d) ||
                (s->targets[1] && s->targets[1]->device == d)) compose_scene(s);
    swap_unlock();
    for (unsigned i = 0; i < n; ++i) {
        drop_state(&old[i].state);
        if (old[i].root) visual_release(old[i].root);
    }
    if (old) HeapFree(GetProcessHeap(), 0, old);
    return hr;
}
static Hr comp_wait(CompDevice *d) { (void)d; return 0; } // commits are synchronous
typedef struct {
    uint64_t last;
    unsigned numerator, denominator;
    uint64_t now, frequency, next;
} CompStatistics;
_Static_assert(sizeof(CompStatistics) == 40, "DirectComposition statistics");
static Hr comp_statistics(CompDevice *d, CompStatistics *out) {
    (void)d;
    if (!out) return DC_INVALID;
    *out = (CompStatistics){.numerator = 60, .denominator = 1};
    if (!QueryPerformanceCounter(&out->now) || !QueryPerformanceFrequency(&out->frequency) ||
        out->frequency < 60) return DC_INVALID;
    uint64_t period = out->frequency / 60;
    out->last = out->now - out->now % period;
    out->next = out->last + period;
    return 0;
}
static Hr comp_state(CompDevice *d, int *valid) {
    (void)d;
    if (!valid) return DC_INVALID;
    *valid = 1;
    return 0;
}
// Surfaces, transform objects, effects and animations are not available.
static const void *const comp_methods[27] = {
    comp_query, retain, comp_release, comp_commit, comp_wait, comp_statistics, comp_target,
    comp_visual, [8 ... 25] = d3d_unsupported, [26] = comp_state
};
__declspec(dllexport) Hr DCompositionCreateDevice(Object *dxgi, const Guid *iid, void **out) {
    if (!out) return DC_INVALID;
    *out = NULL;
    if (!iid) return DC_INVALID;
    if (dxgi && dxgi->methods != dx_device_methods) return DC_INVALID;
    CompDevice *d = HeapAlloc(GetProcessHeap(), 8, sizeof(*d));
    if (!d) return NO_MEMORY;
    d->base = (Object){comp_methods, 1};
    Hr hr = comp_query(&d->base, iid, out);
    comp_release(d);
    return hr;
}
// The second generation needs IDCompositionDevice2 and its surfaces.
__declspec(dllexport) Hr DCompositionCreateDevice2(Object *rendering, const Guid *iid, void **out) {
    (void)rendering;
    if (!out) return DC_INVALID;
    *out = NULL;
    return iid ? NO_INTERFACE : DC_INVALID;
}
