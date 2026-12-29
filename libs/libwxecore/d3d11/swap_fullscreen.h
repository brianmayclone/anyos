// SPDX-License-Identifier: MIT
// The exclusive full screen mode of a swap chain with a window.
#pragma once
#include "swapchain.h"

typedef struct { unsigned width, height, numerator, denominator, format, scan, scaling; } ModeDesc;
_Static_assert(sizeof(ModeDesc) == 28, "DXGI_MODE_DESC");

Hr swap_set_fullscreen(Swap *s, int on, void *output);
Hr swap_fullscreen(Swap *s, int *out, void **output);
Hr swap_fullscreen_desc(Swap *s, FullscreenDesc *out);
Hr swap_resize_target(Swap *s, const ModeDesc *mode);
void swap_leave_screen(Swap *s); // before the chain goes away
