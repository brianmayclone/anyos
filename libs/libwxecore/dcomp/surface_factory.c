// SPDX-License-Identifier: MIT
#include "surface_factory.h"
#include "surface.h"
#include "../d3d11/provider.h"

static const Guid dc_surfaces_id = {0xe334bc12,0x3937,0x4e02,{0x85,0xeb,0xfc,0xf4,0xeb,0x30,0xd2,0xc8}};
// A factory makes the surfaces of one more rendering device.
typedef struct {
    Object base;
    CompDevice *device;
    Object *real;
} SurfaceFactory;
static Hr surfaces_query(Object *o, const Guid *iid, void **out) { return simple_query(o, iid, &dc_surfaces_id, out); }
static unsigned surfaces_release(SurfaceFactory *f) {
    unsigned n = __atomic_sub_fetch(&f->base.refs, 1, __ATOMIC_ACQ_REL);
    if (n) return n;
    real_release(f->real);
    comp_release(f->device);
    HeapFree(GetProcessHeap(), 0, f);
    return 0;
}
static Hr surfaces_plain(SurfaceFactory *f, unsigned w, unsigned h, unsigned format, unsigned alpha, void **out) {
    return pane_new(f->device, f->real, w, h, format, alpha, 0, out);
}
static Hr surfaces_virtual(SurfaceFactory *f, unsigned w, unsigned h, unsigned format, unsigned alpha, void **out) {
    return pane_new(f->device, f->real, w, h, format, alpha, 1, out);
}
static const void *const surfaces_methods[5] = {surfaces_query, com_retain, surfaces_release, surfaces_plain,
                                                surfaces_virtual};
Hr comp_surfaces(Object *o, void *rendering, void **out) {
    if (!out) return DC_INVALID;
    *out = NULL;
    Object *real = real_device(rendering);
    if (!real) return DC_INVALID;
    SurfaceFactory *f = HeapAlloc(GetProcessHeap(), 8, sizeof(*f));
    if (!f) {
        real_release(real);
        return NO_MEMORY;
    }
    f->base = (Object){surfaces_methods, 1};
    f->device = comp_of(o);
    f->real = real;
    com_retain(&f->device->base);
    *out = f;
    return 0;
}
