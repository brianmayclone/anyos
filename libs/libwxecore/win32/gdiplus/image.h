// SPDX-License-Identifier: MIT
// Color adjustments and the drawing of bitmaps.
#pragma once
#include "graphics.h"

typedef struct {
    int matrix, key, flags, off;
    float color[25], gray[25];
    u32 low, high;
    float gamma, threshold; // 0 and below 0: not in use
    u32 *remap; // pairs of old and new
    int remap_count;
} Adjustment;
typedef struct {
    Adjustment category[5];
    int wrap, clamp;
    u32 outside;
} ImageAttributes;
// The adjustment for bitmaps, NULL if there is nothing to change.
const Adjustment *gp_adjustment(const ImageAttributes *a);
u32 gp_adjust(const Adjustment *adj, u32 color);

typedef struct {
    unsigned width, height;
    int stride, format;
    u32 *pixels;
    uintptr_t reserved;
} BitmapData;
// Rows of a lock in a format other than the one of the bitmap itself.
int gp_lock_converted(Bitmap *b, int x, int y, int w, int h, unsigned flags, int format, BitmapData *out);
void gp_unlock_converted(Bitmap *b, const BitmapData *data);
int gp_bitmap_convert(int w, int h, int stride, int format, const void *bits, Bitmap **out);
int gp_format_bits(int format); // for each pixel, 0 for one that is not known
int gp_read_row(int format, const u8 *row, int first, int count, const u32 *palette, u32 *out);
// Palettes: NULL for a format without one. Flags and count come first.
const u32 *gp_palette(Bitmap *b);
int gp_palette_copy(const Bitmap *from, Bitmap *to);
u32 gp_nearest(const u32 *entries, u32 count, u32 color);
// Reads the kind of a file and its resolution.
void gp_image_about(const u8 *bytes, u32 size, Bitmap *about);
