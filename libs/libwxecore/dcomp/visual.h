// SPDX-License-Identifier: MIT
// IDCompositionVisual3 and its pending and committed state.
#pragma once
#include "device.h"
#include "value.h"

typedef struct {
    float x, y, opacity;
    Matrix32 matrix;
    int clipped, hidden;
    float clip[12]; // left, top, right, bottom and the radii of the corners
    // Property objects of the pending state. A commit takes their values.
    Value *transform, *clipper, *effect;
    Object *content; // a composition chain or a surface
    Visual **children; // bottom to top, each entry holds a reference
    unsigned count;
} VisualState;
struct Visual {
    Object base;
    CompDevice *device;
    Visual *next, *parent;
    int rooted, changed;
    VisualState pending, live;
};
extern const void *const visual_methods[34];

void visual_drop_state(VisualState *s);
unsigned visual_release(Visual *v);
Hr comp_visual(Object *o, void **out);
int commit_visual(Visual *v, VisualState *old);
int visual_due(const Visual *v);
