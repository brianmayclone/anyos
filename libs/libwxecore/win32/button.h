// SPDX-License-Identifier: MIT
#pragma once
// Win32 DRAWITEMSTRUCT. The compiler inserts padding before hwndItem on Win64.
typedef struct {
    u32 type, id, item, action, state;
    uintptr_t hwnd, dc;
    u32 rect[4];
    uintptr_t data;
} DrawItem;
_Static_assert(sizeof(DrawItem) == (sizeof(uintptr_t) == 4 ? 48 : 64), "DRAWITEMSTRUCT");

static inline int is_button(uintptr_t cls, int wide) {
    if (cls <= 65535)
        return cls == 0x80;
    const uint8_t name[] = "button";
    for (unsigned i = 0; i < sizeof(name); ++i) {
        unsigned c = wide ? ((const u16 *)cls)[i] : ((const uint8_t *)cls)[i];
        if ((c >= 'A' && c <= 'Z' ? c + 32 : c) != name[i])
            return 0;
    }
    return 1;
}
