// SPDX-License-Identifier: MIT
// Both GDI backends overlay the caret for the synchronous frame transfer
// and undo it afterwards, including failed transfers. Widen before adding
// dimensions because caret coordinates can be outside the client area.
#pragma once
#include "../gdi_raster.h"

typedef struct {
    int x, y, width, height, gray;
} CaretPixels;

static void invert_caret_pixels(Image *im, CaretPixels caret) {
    if (!caret.width || !im->bits) return;
    int64_t right = (int64_t)caret.x + caret.width;
    int64_t bottom = (int64_t)caret.y + caret.height;
    for (int y = max_i(caret.y, 0); y < bottom && y < im->h; ++y)
        for (int x = max_i(caret.x, 0); x < right && x < im->w; ++x)
            if (!caret.gray || !((x ^ y) & 1)) row(im, y)[x] ^= 0xffffff;
}
