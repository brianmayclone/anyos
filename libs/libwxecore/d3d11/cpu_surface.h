// SPDX-License-Identifier: MIT
// CPU-accessible backing store, also available to standalone D2D targets.
#pragma once
#include "object.h"
#include "../dxgi_surface.h"

// All supported formats use four raw bytes per pixel. Only typed clears and
// presentation interpret their channel order. D2D still requires BGRA8.
enum {
    DX_RGBA8 = 28, DX_RGBA8_SRGB = 29, DX_BGRA8 = 87, DX_BGRX8 = 88,
    DX_BGRA8_SRGB = 91, DX_BGRX8_SRGB = 93,
};
typedef struct {
    Object base;
    SurfaceDesc desc;
    unsigned pitch, mapped;
    unsigned char pixels[];
} CpuSurface;
extern const Guid iid_surface, iid_subobject;
// A pixel in the byte order of the desktop. RGBA says how it is stored.
#define BGRA_PIXEL(rgba, p) \
    ((rgba) ? ((p) & 0xff00ff00u) | (((p) & 255) << 16) | (((p) >> 16) & 255) : (p))

unsigned dx_linear_format(unsigned format);
int dx_color_format(unsigned format);
int cpu_surface_rgba(const CpuSurface *s);
Hr cpu_surface_desc(CpuSurface *s, SurfaceDesc *out);
__declspec(dllexport) Hr WxeCreateSoftwareSurface(const SurfaceDesc *desc, void **out);
