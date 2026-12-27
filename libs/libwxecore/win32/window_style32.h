// SPDX-License-Identifier: MIT
// Style changes after the creation of a window. PE32 only, included by
// messages.c. window_style64.h has the same rules: the new bits count at once,
// the frame follows with SetWindowPos(SWP_FRAMECHANGED) or the next show.
#pragma once
typedef struct { int index; u32 value, old; } StyleChange;
u32 __stdcall GetWindowLongW(u32, int);
u32 __stdcall GetLastError(void);
void wxe_repaint_layer(u32 window);

// Only the owning thread changes a style, as it hears the two messages.
static u32 change_style(u32 h, int index, u32 value) {
    enter();
    Owner *o = find_window(h);
    u32 old = !o ? 0 : index == GWL_STYLE ? o->info.style : o->info.extended, serial = o ? o->serial : 0;
    // WS_CHILD changes with SetParent only. Controls drawn by the desktop keep
    // the style of their creation.
    int own = o && o->info.proc && o->tid == me() && (index != GWL_STYLE || !((old ^ value) & 0x40000000u));
    leave();
    if (!own) return fail(o ? 50 : 1400);
    if (index == GWL_STYLE) old = GetWindowLongW(h, GWL_STYLE);
    struct { u32 before, after; } styles = {old, value};
    SendMessageW(h, 0x7c, (u32)index, U(&styles)); // WM_STYLECHANGING
    enter();
    o = find_window(h);
    own = o && o->serial == serial;
    if (own && index == GWL_STYLE) // ShowWindow owns the visible bit
        o->info.style = (styles.after & ~0x10000000u) | (o->info.style & 0x10000000u);
    else if (own)
        o->info.extended = styles.after;
    if (own) o->restyled = 1;
    // A window that is no longer layered forgets its opacity and color key.
    int plain = own && o->layer[1] >> 8 && !(o->info.extended & 0x80000);
    if (plain) o->layer[0] = o->layer[1] = 0;
    leave();
    if (!own) return fail(1400);
    if (plain) {
        wxe_call(0x184, h, 2, 0, 255); // CHILD_LAYER
        wxe_repaint_layer(h);
    }
    styles.before = old;
    SendMessageW(h, 0x7d, (u32)index, U(&styles)); // WM_STYLECHANGED
    SetLastError(0);
    return old;
}

static u32 request_style(u32 h, int index, u32 value) {
    if (!wxe_elsewhere(h)) return change_style(h, index, value);
    StyleChange c = {index, value, 0};
    return SendMessageW(h, CHANGE_STYLE, 0, U(&c)) ? c.old : 0;
}

// From another thread of the program.
static int wxe_style_requested(u32 h, void *data) {
    StyleChange *c = data;
    SetLastError(0);
    c->old = change_style(h, c->index, c->value);
    return c->old || !GetLastError();
}

// Give the desktop the style that the frame is made for.
void wxe_apply_style(u32 h) {
    enter();
    Owner *o = find_window(h);
    int due = o && o->restyled && !(o->info.style & 0x40000000u) && o->tid == me();
    u32 style = due ? o->info.style : 0, ex = due ? o->info.extended : 0;
    if (due) o->restyled = 0;
    leave();
    if (due) wxe_call(0x18b, h, style, ex, 0); // WINDOW_STYLE
}
