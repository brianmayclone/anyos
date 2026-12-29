// SPDX-License-Identifier: MIT
#pragma once
#include "button.h"

// Match the native host's creation order even when a window slot was reused.
// The queue lock protects the style pointers throughout the update.
#ifdef _M_IX86
typedef Owner RadioWindow;
#define RADIO_WINDOWS owners
static u32 *radio_style(RadioWindow *b, uintptr_t parent) {
    return b->h && (b->info.style & 0x40000000u) && b->info.parent == parent
        ? &b->info.style : NULL;
}
static int automatic_radio(RadioWindow *b) {
    return b->info.button && (b->info.style & 15) == 9;
}
#else
typedef Window64 RadioWindow;
#define RADIO_WINDOWS bindings
static u32 *radio_style(RadioWindow *b, uintptr_t parent) {
    return b->h && child_parent(b) == parent ? &b->style : NULL;
}
static int automatic_radio(RadioWindow *b) {
    return !b->proc && (b->style & 15) == 9 && is_button((uintptr_t)b->class_name, 1);
}
#endif

// Native BN_CLICKED already changed the selection. Mirror WS_TABSTOP before
// exposing the notification, without issuing another click or calling the host.
static void radio_click(uintptr_t parent, uintptr_t sender) {
    if (!parent) return;
    enter();
#ifdef _M_IX86
    RadioWindow *target = find_window(sender);
#else
    RadioWindow *target = binding(sender);
#endif
    u32 tid = me();
    if (target && target->tid == tid && radio_style(target, parent) && automatic_radio(target)) {
        u32 first = 0, next = 0;
        for (unsigned i = 0; i < WINDOWS; ++i) {
            RadioWindow *b = &RADIO_WINDOWS[i];
            if (b->tid != tid) continue;
            u32 *style = radio_style(b, parent);
            if (!style || !(*style & 0x20000u)) continue;
            if (b->serial <= target->serial) {
                if (b->serial > first) first = b->serial;
            } else if (!next || b->serial < next) next = b->serial;
        }
        for (unsigned i = 0; i < WINDOWS; ++i) {
            RadioWindow *b = &RADIO_WINDOWS[i];
            if (b->tid != tid || b->serial < first || (next && b->serial >= next)) continue;
            u32 *style = radio_style(b, parent);
            if (style && automatic_radio(b))
                *style = (*style & ~0x10000u) | (b == target ? 0x10000u : 0);
        }
    }
    leave();
}
#undef RADIO_WINDOWS
