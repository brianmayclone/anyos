// SPDX-License-Identifier: MIT
// Locking of windows. PE32 only, included by messages.c.
// The host knows whether a control is enabled. WS_DISABLED of a top-level
// window lives here, and its input ends in the message queue.
#pragma once
enum { STYLE_CHILD = 0x40000000, STYLE_DISABLED = 0x08000000 };

// Call with the queue lock.
static Owner *enable_root(u32 h) {
    Owner *o = find_window(h);
    return o && !(o->info.style & STYLE_CHILD) ? o : NULL;
}
static int locked_target(u32 h) {
    for (unsigned depth = 0; depth < WINDOWS; ++depth) {
        const Owner *o = find_window(h);
        if (!o) return 0;
        if (!(o->info.style & STYLE_CHILD)) return !!(o->info.style & STYLE_DISABLED);
        h = o->info.parent;
    }
    return 0;
}
int WIN(IsWindowEnabled, 4) IsWindowEnabled(u32 h) {
    enter();
    const Owner *o = enable_root(h);
    int enabled = o ? !(o->info.style & STYLE_DISABLED) : -1;
    leave();
    return enabled < 0 ? (int)wxe_call(0x148, h, 0, 0, 0) : enabled;
}
int WIN(EnableWindow, 8) EnableWindow(u32 h, int enable) {
    enter();
    Owner *o = enable_root(h);
    if (!o) {
        leave();
        if (wxe_elsewhere(h)) return SendMessageW(h, ENABLE_CONTROL, enable, 0);
        return wxe_call(0x147, h, enable, 0, 0);
    }
    int disabled = !!(o->info.style & STYLE_DISABLED);
    u32 serial = o->serial;
    leave();
    if (!enable) SendMessageW(h, 0x1f, 0, 0); // WM_CANCELMODE
    enter();
    o = enable_root(h);
    if (!o || o->serial != serial) {
        leave();
        return fail(1400);
    }
    int changed = !!(o->info.style & STYLE_DISABLED) == !!enable;
    o->info.style = enable ? o->info.style & ~STYLE_DISABLED : o->info.style | STYLE_DISABLED;
    leave();
    if (changed) wxe_call(0x18d, h, 1, !enable, 0); // WINDOW_RELATION
    if (changed) SendMessageW(h, 0x0a, !!enable, 0); // WM_ENABLE
    return disabled;
}
