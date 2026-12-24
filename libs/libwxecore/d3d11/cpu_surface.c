// SPDX-License-Identifier: MIT
// Pixels in memory behind every texture, and the software IDXGISurface.
#include "cpu_surface.h"

unsigned dx_linear_format(unsigned format) {
    switch (format) {
        case DX_RGBA8_SRGB: return DX_RGBA8;
        case DX_BGRA8_SRGB: return DX_BGRA8;
        case DX_BGRX8_SRGB: return DX_BGRX8;
        default: return format;
    }
}
int dx_color_format(unsigned format) {
    format = dx_linear_format(format);
    return format == DX_RGBA8 || format == DX_BGRA8 || format == DX_BGRX8;
}
int cpu_surface_rgba(const CpuSurface *s) {
    return dx_linear_format(s->desc.format) == DX_RGBA8;
}

const Guid iid_surface = {0xcafcb56c,0x6ac3,0x4889,{0xbf,0x47,0x9e,0x23,0xbb,0xd2,0x60,0xec}};
const Guid iid_subobject = {0x3d3e0379,0xf9de,0x4d58,{0xbb,0x6c,0x18,0xd6,0x29,0x92,0xf1,0xa6}};

static Hr surface_query(Object *o, const Guid *iid, void **out) {
    if (!out) return POINTER;
    *out = NULL;
    if (!iid) return POINTER;
    if (!guid_equal(iid, &iid_unknown) && !guid_equal(iid, &iid_dxgi_object) &&
        !guid_equal(iid, &iid_subobject) && !guid_equal(iid, &iid_surface))
        return NO_INTERFACE;
    com_retain(o);
    *out = o;
    return 0;
}
Hr cpu_surface_desc(CpuSurface *s, SurfaceDesc *out) {
    if (!out) return INVALID_CALL;
    *out = s->desc;
    return 0;
}
static Hr map(CpuSurface *s, MappedRect *out, unsigned flags) {
    if (!out || (flags != MAP_READ && flags != MAP_WRITE && flags != (MAP_READ | MAP_WRITE) &&
                 flags != (MAP_WRITE | MAP_DISCARD)))
        return INVALID_CALL;
    if (__atomic_exchange_n(&s->mapped, 1, __ATOMIC_ACQUIRE)) return INVALID_CALL;
    out->pitch = (int32_t)s->pitch;
    out->bits = s->pixels;
    return 0;
}
static Hr unmap(CpuSurface *s) {
    return __atomic_exchange_n(&s->mapped, 0, __ATOMIC_RELEASE) ? 0 : INVALID_CALL;
}
static const void *const surface_methods[] = {
    surface_query, com_retain, com_release, com_set_data, com_set_interface, com_get_data,
    com_no_parent, com_no_parent, cpu_surface_desc, map, unmap
};
__declspec(dllexport) Hr WxeCreateSoftwareSurface(const SurfaceDesc *desc, void **out) {
    if (!out) return INVALID_CALL;
    *out = NULL;
    if (!desc || !desc->width || !desc->height || desc->width > 8192 || desc->height > 8192)
        return INVALID_CALL;
    if (!dx_color_format(desc->format) || desc->samples != 1 || desc->quality)
        return UNSUPPORTED;
    unsigned pitch = (desc->width * 4 + 63) & ~63u;
    CpuSurface *s = HeapAlloc(GetProcessHeap(), 8, sizeof(*s) + (size_t)pitch * desc->height);
    if (!s) return NO_MEMORY;
    s->base = (Object){surface_methods, 1};
    s->desc = *desc;
    s->pitch = pitch;
    *out = s;
    return 0;
}
