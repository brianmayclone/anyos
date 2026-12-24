// SPDX-License-Identifier: MIT
// Creates swap chains for windows and for DirectComposition.
#pragma once
#include "swapchain.h"

Hr factory_swapchain(Object *f, void *raw, void *desc, void **out);
Hr swap_for_window(Object *f, void *device, uintptr_t window, const SwapDesc1 *d,
                          const FullscreenDesc *full, void *output, void **out);
Hr swap_for_composition(Object *f, void *device, const SwapDesc1 *d, void *output, void **out);
