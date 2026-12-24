// SPDX-License-Identifier: MIT
// Shows the frames of a swap chain in its window or in the visuals.
#pragma once
#include "swapchain.h"

Hr swap_present(Swap *s, unsigned sync, unsigned flags);
Hr swap_present1(Swap *s, unsigned sync, unsigned flags, const PresentInfo *info);
