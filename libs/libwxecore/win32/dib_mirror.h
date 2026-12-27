// SPDX-License-Identifier: MIT
// WXE draws on 32-bit rows from the top. A program can ask for a bitmap
// section with 24 bits, or with the last row first. It then gets memory in
// its own layout, and the two are kept equal around each drawing.
#pragma once
#include <stdint.h>

typedef struct {
    uint8_t *rows;    // what the program sees, NULL without a mirror
    uint32_t *pixels; // what WXE draws on
    int width, height, stride, depth, bottom_up;
    uint32_t opaque; // set in pixels that come from 24 bits
    int drawing;     // GDI+ draws on pixels, they are newer than rows
} DibMirror;

int wxe_dib_stride(int width, int depth);
void wxe_dib_load(DibMirror *);  // before pixels are read or drawn on
void wxe_dib_store(DibMirror *); // after a drawing
