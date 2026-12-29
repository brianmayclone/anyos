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
// The top-level window with the focus itself, which the host does not name.
uint32_t wxe_focus_root(void);
// WM_ACTIVATE: whether an activated window still has to get the focus.
int wxe_focus_activated(uint32_t active);
