// SPDX-License-Identifier: MIT
// SetParent for 32-bit programs: child windows, see carrier32.h for the way
// between top-level windows, and foreign32.h for windows of other processes. A
// top-level window that should become a child in this program is refused, and
// so is the opposite.
#include "dispatcher.h"
int wxe_own_window(uintptr_t);
uintptr_t __stdcall GetParent(uintptr_t);
int wxe_move_child(u32, u32); // sets the error
int wxe_peer_window(u32);
u32 wxe_foreign_container(u32);
extern u32 wxe_call(u32, u32, u32, u32, u32);
enum { PEER_EMBED = 6, PEERS = 0x317, FIRST_CHILD = 0x40000000, NOT_SUPPORTED = 50, BAD_WINDOW = 1400 };

uintptr_t WIN(SetParent, 8) SetParent(uintptr_t h, uintptr_t parent) {
    if (parent == 1) parent = 0; // the desktop
    const int foreign = parent && !wxe_own_window(parent) && wxe_peer_window(parent);
    if (wxe_peer_window(h)) {
        if (!parent || foreign || wxe_own_window(parent)) return wxe_call(PEERS, PEER_EMBED, h, parent, 0);
    } else if (wxe_own_window(h) && (foreign || (!parent && h < FIRST_CHILD && wxe_foreign_container(h)))) {
        // The kernel names the former parent, 1 for the desktop.
        return wxe_call(PEERS, PEER_EMBED, h, parent, 0);
    }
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
