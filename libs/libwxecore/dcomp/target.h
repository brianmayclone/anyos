// SPDX-License-Identifier: MIT
// IDCompositionTarget: the root of a visual tree in a window.
#pragma once
#include "device.h"
#include "scene.h"

struct Target {
    Object base;
    CompDevice *device;
    Target *next;
    Scene *scene;
    unsigned top;
    Visual *pending, *live;
};

Hr comp_target(CompDevice *d, uintptr_t window, int top, void **out);
