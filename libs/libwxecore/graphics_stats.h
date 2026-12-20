// SPDX-License-Identifier: MIT
// Optional process-local totals for the Win64 renderer. Emit numeric counters
// at presentation boundaries only. No handles, image data or text are logged.
#pragma once
#if defined(WXE_GRAPHICS_STATS) && !defined(_M_IX86) && !defined(WXE_HOST_TEST)
enum {
    GS_GDI_PRESENT, GS_GDI_COPY, GS_GDI_TEXT, GS_GDI_EXT, GS_GDI_MASK, GS_MASK_HIT,
    GS_GDIP_START, GS_GDIP_DRAW, GS_GDIP_IMAGE,
    GS_DWRITE_FACTORY, GS_DWRITE_MEASURE, GS_DWRITE_LAYOUT, GS_DWRITE_GLYPH,
    GS_D2D_FACTORY, GS_D2D_BEGIN, GS_D2D_BITMAP, GS_D2D_GPU, GS_D2D_CPU,
    GS_DXGI_FACTORY, GS_DXGI_PRESENT, GS_D3D10_CREATE, GS_D3D11_CREATE,
    GS_D3D_DEVICE_GPU, GS_D3D_DEVICE_CPU, GS_D3D_CLEAR_GPU, GS_D3D_CLEAR_CPU,
    GS_D2D_FAILURE, GS_D2D_UNSUPPORTED_DRAW, GS_D2D_UNSUPPORTED_CREATE,
    GS_D2D_UNSUPPORTED_BITMAP, GS_D2D_MEMORY, GS_D2D_WIC, GS_D2D_IMAGE, GS_D2D_MAPPED,
    GS_WIC_FACTORY, GS_WIC_DECODE, GS_WIC_DECODED, GS_WIC_UNSUPPORTED,
    GS_D2D_UPLOAD, GS_D2D_COMPOSITE, GS_D2D_DRAW_ATLAS, GS_D2D_DRAW_MATRIX,
    GS_D2D_DRAW_SCALE, GS_D2D_DRAW_OTHER_EFFECT,
    GS_COUNT
};
extern unsigned wxe_graphics_totals[GS_COUNT];
#define GFX_COUNT(name) ((void)__atomic_fetch_add(wxe_graphics_totals + (name), 1, __ATOMIC_RELAXED))
void wxe_graphics_report(void);
#else
#define GFX_COUNT(name) ((void)0)
#define wxe_graphics_report() ((void)0)
#endif
