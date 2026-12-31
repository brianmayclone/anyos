// SPDX-License-Identifier: MIT
// STATIC drawn in the process, see static_box.c.
#pragma once
#include <stdint.h>
uintptr_t __stdcall wxe_static_proc(uintptr_t h, uint32_t message, uintptr_t w, uintptr_t l);

// Without a parent, or empty and meant for windows of the program inside it
// (WS_CLIPCHILDREN). The desktop holds none in the STATIC that it draws.
static inline int own_static_box(uint32_t style, const void *title, int wide) {
    enum { CHILD = 0x40000000, CLIP_CHILDREN = 0x02000000, TYPE = 31 };
    if (!(style & CHILD)) return 1;
    if (!(style & CLIP_CHILDREN) || (style & TYPE)) return 0;
    return !title || !(wide ? *(const uint16_t *)title : *(const uint8_t *)title);
}
