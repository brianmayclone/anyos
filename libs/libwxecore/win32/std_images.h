// SPDX-License-Identifier: MIT
#pragma once
#include <stdint.h>
// The pictures that Windows offers for tool bars (HINST_COMMCTRL), drawn anew.
// `set` is an IDB_ number. Gives a new image list and the size of one image.
uintptr_t wxe_standard_images(uint32_t set, uint32_t color, int *size, int *count);
