// SPDX-License-Identifier: MIT
// The window has one pixel store, which GDI shares. The scene therefore keeps
// the pixels below its visuals and restores them when a visual moves away.
#pragma once
#include "../d3d11/swapchain.h"

typedef struct Target Target;
typedef struct Scene {
    struct Scene *next;
    uintptr_t window;
    Target *targets[2]; // below and above the child windows
    int width, height, clear; // the window has no picture of its own
    uint32_t *store, *under, *shown; // one allocation
} Scene;
extern Scene *comp_scenes; // guarded by the composition lock

void comp_lock(void);
void comp_unlock(void);
void compose_scene(Scene *s);
void compose_swap(Swap *swap);
