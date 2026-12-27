// SPDX-License-Identifier: MIT
#ifndef WXE_SURFACE_DC_H
#define WXE_SURFACE_DC_H
#include <stdbool.h>
#include "d3d9types.h"
struct wxe_surface_dc;

// GDI draws on the locked pixels, or on a copy that closing writes back.
bool wxe_surface_dc_format(D3DFORMAT format);
struct wxe_surface_dc *wxe_surface_dc_open(const D3DLOCKED_RECT *pixels, const D3DSURFACE_DESC *desc);
HDC wxe_surface_dc_handle(const struct wxe_surface_dc *s);
void wxe_surface_dc_close(struct wxe_surface_dc *s, bool store);
#endif
