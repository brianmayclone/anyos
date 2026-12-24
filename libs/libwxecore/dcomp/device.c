// SPDX-License-Identifier: MIT
// DirectComposition for Win64: devices and atomic commits. A commit copies the
// pending state of every visual of the device. Only committed state reaches
// the window.
#include "device.h"
#include "scene.h"
#include "surface.h"
#include "surface_factory.h"
#include "target.h"
#include "value.h"
#include "visual.h"
#include "../d3d11/dxgi_device.h"
#include "../d3d11/provider.h"

__declspec(dllimport) int QueryPerformanceCounter(uint64_t *);
__declspec(dllimport) int QueryPerformanceFrequency(uint64_t *);
static const Guid dc_device_id = {0xc37ea93a,0xe7aa,0x450d,{0xb1,0x6f,0x97,0x46,0xcb,0x04,0x07,0xf3}};
static const Guid dc_device2_id = {0x75f6468d,0x1b8e,0x447c,{0x9b,0xc6,0x75,0xfe,0xa8,0x0b,0x5b,0x25}};
static const Guid dc_desktop_id = {0x5f4633fe,0x1e08,0x4cb8,{0x8c,0x75,0xce,0x24,0x33,0x3f,0x56,0x02}};
static const Guid dc_device3_id = {0x0987cb06,0xf916,0x48bf,{0x8d,0x35,0xce,0x76,0x41,0x78,0x1b,0xd9}};
static const void *const comp2_methods[27], *const comp3_methods[37];

CompDevice *comp_of(Object *o) {
    return (CompDevice *)(o->methods == comp3_methods ? (char *)o - offsetof(CompDevice, third) : (char *)o);
}

// A final release can cascade through a tree and back into the lock, so
// objects leave the lists under the lock and drop references outside.
unsigned comp_release(CompDevice *d) {
    unsigned n = __atomic_sub_fetch(&d->base.refs, 1, __ATOMIC_ACQ_REL);
    if (!n) {
        real_release(d->real);
        HeapFree(GetProcessHeap(), 0, d);
    }
    return n;
}
Hr simple_query(Object *o, const Guid *iid, const Guid *own, void **out) {
    if (!out) return POINTER;
    *out = NULL;
    if (!iid) return POINTER;
    if (!guid_equal(iid, &iid_unknown) && !guid_equal(iid, own)) return NO_INTERFACE;
    com_retain(o);
    *out = o;
    return 0;
}
static Hr comp_query(Object *o, const Guid *iid, void **out) {
    CompDevice *d = comp_of(o);
    if (d->base.methods != comp2_methods) return simple_query(&d->base, iid, &dc_device_id, out);
    if (!out) return POINTER;
    *out = NULL;
    if (!iid) return POINTER;
    int third = guid_equal(iid, &dc_device3_id);
    if (!third && !guid_equal(iid, &iid_unknown) && !guid_equal(iid, &dc_device2_id) && !guid_equal(iid, &dc_desktop_id))
        return NO_INTERFACE;
    com_retain(&d->base);
    *out = third ? &d->third : &d->base;
    return 0;
}
static unsigned comp_retain(Object *o) { return com_retain(&comp_of(o)->base); }
static unsigned comp_drop(Object *o) { return comp_release(comp_of(o)); }
static Hr comp_commit(Object *o) {
    CompDevice *d = comp_of(o);
    typedef struct { VisualState state; Visual *root; } Old;
    comp_lock();
    unsigned count = 0, n = 0;
    Hr hr = 0;
    for (Visual *v = d->visuals; v; v = v->next) count += visual_due(v);
    for (Target *t = d->targets; t; t = t->next) ++count;
    Old *old = count ? HeapAlloc(GetProcessHeap(), 8, count * sizeof(*old)) : NULL;
    if (count && !old) hr = NO_MEMORY;
    for (Visual *v = d->visuals; v && !hr; v = v->next)
        if (visual_due(v) && !commit_visual(v, &old[n++].state)) hr = NO_MEMORY;
    for (Target *t = d->targets; t && !hr; t = t->next) {
        old[n++].root = t->live;
        t->live = t->pending;
        if (t->live) com_retain(&t->live->base);
    }
    if (!hr) surfaces_commit(d);
    if (!hr)
        for (Scene *s = comp_scenes; s; s = s->next)
            if ((s->targets[0] && s->targets[0]->device == d) ||
                (s->targets[1] && s->targets[1]->device == d)) compose_scene(s);
    comp_unlock();
    for (unsigned i = 0; i < n; ++i) {
        visual_drop_state(&old[i].state);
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
#define COMP_VALUES comp_translate, comp_scale, comp_rotate, comp_skew, comp_matrix, comp_group, \
    com_unsupported, com_unsupported, com_unsupported, com_unsupported, com_unsupported, \
    comp_effect, comp_clip, com_unsupported
// 3D transform objects, animations, filter effects and surfaces of a handle
// or of another window are not available.
static const void *const comp_methods[27] = {
    comp_query, comp_retain, comp_drop, comp_commit, comp_wait, comp_statistics, comp_target,
    comp_visual, comp_surface, comp_virtual, com_unsupported, com_unsupported, COMP_VALUES, comp_state
};
#define COMP_SECOND comp_query, comp_retain, comp_drop, comp_commit, comp_wait, comp_statistics, \
    comp_visual, comp_surfaces, comp_surface, comp_virtual, COMP_VALUES
static const void *const comp2_methods[27] = {COMP_SECOND, comp_target, com_unsupported, com_unsupported};
static const void *const comp3_methods[37] = {COMP_SECOND, [24 ... 36] = com_unsupported};
static Hr comp_create(Object *rendering, const void *const *methods, const Guid *iid, void **out) {
    CompDevice *d = HeapAlloc(GetProcessHeap(), 8, sizeof(*d));
    if (!d) return NO_MEMORY;
    d->base = (Object){methods, 1};
    d->third = (Object){comp3_methods, 0};
    d->real = real_device(rendering);
    Hr hr = comp_query(&d->base, iid, out);
    comp_release(d);
    return hr;
}
__declspec(dllexport) Hr DCompositionCreateDevice(Object *dxgi, const Guid *iid, void **out) {
    if (!out) return DC_INVALID;
    *out = NULL;
    if (!iid) return DC_INVALID;
    if (dxgi && dxgi->methods != dx_device_methods) {
        Object *real = real_device(dxgi);
        if (!real) return DC_INVALID;
        real_release(real);
    }
    return comp_create(dxgi, comp_methods, iid, out);
}
// The rendering device may be missing or belong to Direct2D. Such a device
// composes swap chains, and a surface factory names the device to draw with.
__declspec(dllexport) Hr DCompositionCreateDevice2(Object *rendering, const Guid *iid, void **out) {
    if (!out) return DC_INVALID;
    *out = NULL;
    return iid ? comp_create(rendering, comp2_methods, iid, out) : DC_INVALID;
}
