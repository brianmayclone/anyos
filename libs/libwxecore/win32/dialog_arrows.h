// SPDX-License-Identifier: MIT
// Shared by the two IsDialogMessage implementations.
#include "button.h"
#ifdef _M_X64
__declspec(dllexport) uintptr_t GetNextDlgGroupItem(uintptr_t, uintptr_t, int);
#else
uintptr_t __stdcall GetNextDlgGroupItem(uintptr_t, uintptr_t, int);
#endif
const u16 *wxe_builtin_name(uintptr_t);

static int radio_kind(uintptr_t h) {
    int kind = GetWindowLongW(h, -16) & 15;
    if (kind != 4 && kind != 9) return 0;
    return is_button((uintptr_t)wxe_builtin_name(h), 1) ? kind : 0;
}

static int radio_arrow(uintptr_t dialog, uintptr_t target, u32 key, u32 code) {
    if ((code & 5) || GetParent(target) != dialog || !radio_kind(target))
        return 0; // DLGC_WANTARROWS or DLGC_WANTALLKEYS
    uintptr_t next = GetNextDlgGroupItem(dialog, target, key == 0x25 || key == 0x26);
    if (!next || next == target) return 1;
    if (!radio_kind(next)) return 0;
    SetFocus(next);
    if (GetFocus() != next || GetParent(next) != dialog || radio_kind(next) != 9)
        return 1; // Focus callbacks may redirect the move. Manual radios keep their marks.

    // BM_SETCHECK is local to one field. Clear automatic peers including disabled
    // siblings in this WS_GROUP, regardless of the numeric order of their IDs.
    uintptr_t first = GetWindow(dialog, 5);
    for (uintptr_t h = first; h; h = GetWindow(h, 2)) {
        if (GetWindowLongW(h, -16) & 0x20000) first = h;
        if (h == next) break;
    }
    for (uintptr_t h = first; h; h = GetWindow(h, 2)) {
        if (h != first && (GetWindowLongW(h, -16) & 0x20000)) break;
        if (radio_kind(h) == 9) SendMessageW(h, 0xf1, h == next, 0);
    }
    if (GetFocus() == next && GetParent(next) == dialog) {
        u32 id = GetWindowLongW(next, -12) & 0xffff;
#ifdef _M_IX86
        if (dialog_for(dialog)) tell(dialog, 0x111, id, next);
        else
#endif
            SendMessageW(dialog, 0x111, id, next); // BN_CLICKED
    }
    return 1;
}
