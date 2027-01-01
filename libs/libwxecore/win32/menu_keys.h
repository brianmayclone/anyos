// SPDX-License-Identifier: MIT
// Per-queue keyboard menu state. Included by messages.c for both widths.
#pragma once

// The application may consume only the down message. In that case the
// default procedure must leave the corresponding release to the application.
u32 wxe_menu_pending(uintptr_t target, u32 key) {
    if (key && !ensure_queue()) return 0;
    enter();
    unsigned i = queue_slot(me());
    u32 old = i < THREADS && menu_target[i] == target ? menu_key[i] : 0;
    if (i < THREADS) {
        menu_target[i] = target;
        menu_key[i] = key;
    }
    leave();
    return old;
}

// A consumed release can leave the preceding press armed. Only the
// default procedure for a new press may arm it again. Called under lock.
static void menu_key_removed(u32 tid, u32 message) {
    if (message == 0x100 || message == 0x104) {
        unsigned slot = queue_slot(tid);
        if (slot < THREADS) menu_key[slot] = 0;
    }
}
