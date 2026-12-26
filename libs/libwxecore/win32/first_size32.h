// SPDX-License-Identifier: MIT
// The first size and place of a top-level window. PE32 only, included by
// messages.c.
//
// Windows tells both before the call returns that shows the window for the
// first time. The desktop reports the same size again. first_size_told drops
// that report, another size is a real change.
#pragma once
void wxe_first_shown(u32 h) {
    int bounds[4], origin[2] = {0, 0};
    enter();
    Owner *o = find_window(h);
    int first = o && o->tid == me() && !(o->info.style & STYLE_CHILD) && o->info.proc && !o->shown;
    u32 serial = first ? o->serial : 0;
    if (first) o->shown = 1;
    leave();
    if (!first) return;
    if (GetClientRect(h, bounds)) {
        u32 size = (u16)bounds[2] | (u32)(u16)bounds[3] << 16;
        enter();
        if ((o = find_window(h)) && o->serial == serial) o->first_size = size;
        leave();
        SendMessageW(h, 5, 0, size);
    }
    enter();
    o = find_window(h);
    int same = o && o->serial == serial;
    leave();
    if (same && ClientToScreen(h, origin))
        SendMessageW(h, 3, 0, (u16)origin[0] | (u32)(u16)origin[1] << 16);
}
// Call with the queue lock.
static int first_size_told(u32 h, u32 size) {
    Owner *o = find_window(h);
    u32 told = o ? o->first_size : 0;
    if (told) o->first_size = 0;
    return told && told == size;
}
