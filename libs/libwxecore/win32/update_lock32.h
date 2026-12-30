// SPDX-License-Identifier: MIT
// Defer presentation of the locked PE32 canvas, including full DIB writes.
// On release the owner receives a repaint request for its retained pixels.
#pragma once
int __stdcall IsWindow(u32);
int __stdcall InvalidateRect(u32, const void *, int);
static u32 locked_window;
static int updates_locked(u32 h) {
    return h && __atomic_load_n(&locked_window, __ATOMIC_ACQUIRE) == h;
}
int WIN(LockWindowUpdate, 4) LockWindowUpdate(u32 h) {
    if (!h) {
        u32 old = __atomic_exchange_n(&locked_window, 0, __ATOMIC_ACQ_REL);
        if (old) InvalidateRect(old, NULL, 0);
        return 1;
    }
    if (!IsWindow(h)) { SetLastError(1400); return 0; }
    u32 empty = 0;
    return __atomic_compare_exchange_n(&locked_window, &empty, h, 0, __ATOMIC_ACQ_REL, __ATOMIC_ACQUIRE);
}
static void release_update_lock(u32 h) {
    __atomic_compare_exchange_n(&locked_window, &h, 0, 0, __ATOMIC_ACQ_REL, __ATOMIC_ACQUIRE);
}
