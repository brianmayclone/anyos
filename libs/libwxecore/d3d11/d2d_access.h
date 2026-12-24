// SPDX-License-Identifier: MIT
// Private D2D access to render targets. Do not expose CPU map permission on
// DEFAULT resources to callers of IDXGISurface::Map.
#pragma once
#include "object.h"
#include "../dxgi_surface.h"

int wxe_d3d_backend(Surface *s, unsigned options);
Hr wxe_d3d_draw(Surface *s, MappedRect *out);
Hr wxe_d3d_read(Surface *s, MappedRect *out);
Hr wxe_d3d_bitmap_write(Surface *s, MappedRect *out);
