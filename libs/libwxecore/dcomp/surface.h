// SPDX-License-Identifier: MIT
// Surfaces of DirectComposition. A program draws a rectangle of one with its
// Direct3D 11 device between BeginDraw and EndDraw. The pixels are read back
// then and reach the visuals with the next commit.
#pragma once
#include "device.h"
#include "../d3d11/cpu_surface.h"

typedef struct {
    Object *texture, *staging;
    CpuSurface *work, *front; // the last drawing and the committed one
} Pixels;
struct CompSurface {
    Object base;
    CompDevice *device;
    CompSurface *next;
    Object *real, *context;
    Pixels pixels;
    unsigned width, height, format, alpha;
    int sparse, drawn, drawing; // a virtual surface may be drawn piece by piece
    int rect[4], fresh[4];      // being drawn, and waiting for a commit
};
extern const void *const pane_methods[10];

void surfaces_commit(CompDevice *d);
Hr pane_new(CompDevice *d, Object *real, unsigned w, unsigned h, unsigned format, unsigned alpha,
                      int sparse, void **out);
Hr comp_surface(Object *o, unsigned w, unsigned h, unsigned format, unsigned alpha, void **out);
Hr comp_virtual(Object *o, unsigned w, unsigned h, unsigned format, unsigned alpha, void **out);
