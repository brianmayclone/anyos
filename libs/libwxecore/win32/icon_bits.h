// SPDX-License-Identifier: MIT
#ifndef WXE_ICON_BITS_H
#define WXE_ICON_BITS_H
#include <stdint.h>
// Publish an icon or cursor from the data of one image. The image measures
// width by height, the result w by h with its hot spot in image units.
uintptr_t wxe_icon_from_bits(const uint8_t *bits, unsigned size, unsigned width, unsigned height,
                             unsigned w, unsigned h, int cursor, unsigned x, unsigned y);
#endif
