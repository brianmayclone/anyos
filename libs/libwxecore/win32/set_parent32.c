// SPDX-License-Identifier: MIT
// SetParent for 32-bit programs: child windows, see carrier32.h for the way
// between top-level windows. A top-level window that should become a child is
// refused, and so is the opposite.
#include "dispatcher.h"
int wxe_own_window(uintptr_t);
uintptr_t __stdcall GetParent(uintptr_t);
int wxe_move_child(u32, u32); // sets the error
enum { NOT_SUPPORTED = 50, BAD_WINDOW = 1400 };

uintptr_t WIN(SetParent, 8) SetParent(uintptr_t h, uintptr_t parent) {
    if (!wxe_own_window(h) || (parent && !wxe_own_window(parent))) {
        SetLastError(BAD_WINDOW);
        return 0;
    }
    const uintptr_t before = GetParent(h);
    if (before == parent) return before;
    if (parent) return wxe_move_child(h, parent) ? before : 0;
    SetLastError(NOT_SUPPORTED);
    return 0;
}
