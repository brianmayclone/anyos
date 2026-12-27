// SPDX-License-Identifier: MIT
// The two halves of SetFocus around the change in the UI host, focus32.c.
#pragma once
#include <stdint.h>
enum {
    FOCUS_KNOWN, // the window has the focus and knows it, nobody is told
    FOCUS_MOVES, // the old window was told, wxe_focus_arrive tells the new one
    FOCUS_TAKEN, // the handler of the old window decided otherwise
};
int wxe_focus_leave(uint32_t h, uint32_t old);
void wxe_focus_arrive(uint32_t h, uint32_t old);
