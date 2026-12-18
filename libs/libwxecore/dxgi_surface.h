// SPDX-License-Identifier: MIT
// Win64 IDXGISurface ABI shared by the software surface and Direct2D.
#pragma once
#include <stdint.h>
#include <stddef.h>

typedef struct {
    uint32_t width, height, format, samples, quality;
} SurfaceDesc;

typedef struct {
    int32_t pitch;
    void *bits;
} MappedRect;

typedef struct { const void *const *methods; } Surface;
_Static_assert(sizeof(SurfaceDesc) == 20 && offsetof(MappedRect, bits) == 8,
               "DXGI surface ABI");
enum { MAP_READ = 1, MAP_WRITE = 2, MAP_DISCARD = 4 };
