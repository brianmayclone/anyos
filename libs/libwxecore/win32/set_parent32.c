// SPDX-License-Identifier: MIT
// SetParent for 32-bit programs: child windows of one top-level window. A
// move between top-level windows is refused, as is a top-level window that
// should become a child.
#include "dispatcher.h"
int wxe_own_window(uintptr_t);
uintptr_t __stdcall GetParent(uintptr_t);
void wxe_parent_changed(uintptr_t, uintptr_t);
enum { REPARENT_CHILD = 0x0175, NOT_SUPPORTED = 50, BAD_WINDOW = 1400 };

uintptr_t WIN(SetParent, 8) SetParent(uintptr_t h, uintptr_t parent) {
    if (!wxe_own_window(h) || (parent && !wxe_own_window(parent))) {
        SetLastError(BAD_WINDOW);
        return 0;
    }
    const uintptr_t before = GetParent(h);
    if (before == parent) return before;
    if (parent && wxe_call(REPARENT_CHILD, h, parent, 0, 0)) {
        wxe_parent_changed(h, parent);
        return before;
    }
    SetLastError(NOT_SUPPORTED);
    return 0;
}
