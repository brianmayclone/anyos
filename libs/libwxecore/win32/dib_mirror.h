// SPDX-License-Identifier: MIT
// WXE draws on 32-bit rows from the top. A program can ask for a bitmap
// section with 24 bits, with a color table, or with the last row first. It then gets memory in
// its own layout, and the two are kept equal around each drawing.
#pragma once
#include <stdint.h>

typedef struct {
    uint8_t *rows;    // what the program sees, NULL without a mirror
    uint32_t *pixels; // what WXE draws on
    int width, height, stride, depth, bottom_up;
    uint32_t opaque; // set in pixels that come from 24 bits
    int drawing;     // GDI+ draws on pixels, they are newer than rows
    uint32_t *colors; // 256 entries 0x00RRGGBB, for up to 8 bits
} DibMirror;

int wxe_dib_stride(int width, int depth);
unsigned wxe_dib_index(const uint8_t *row, int x, int depth); // up to 8 bits
// Read or replace entries of the color table and return how many.
unsigned wxe_dib_colors(DibMirror *, unsigned first, unsigned count, uint32_t *out, const uint32_t *in);
void wxe_dib_load(DibMirror *);  // before pixels are read or drawn on
void wxe_dib_store(DibMirror *); // after a drawing
