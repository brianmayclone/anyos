// SPDX-License-Identifier: MIT
// Keys that a control drawn by the desktop does not use itself, such as Enter
// and Escape, come with its top-level window. If the program put a procedure
// of its own before the focused control, they go there, as on Windows.
// Radio buttons also report Space through the root queue. Their native
// change callback owns activation, so only redirect the key messages.
// Included by messages.c.
static int radio_space(int space, u32 style) {
    return space && ((style & 15) == 4 || (style & 15) == 9);
}
#ifdef _M_X64
static int watched_control(uintptr_t h, uintptr_t root, int space) {
    Window64 *b = binding(h);
    if (!b || b->proc || b->ending || b->tid != me()) return 0;
    if (!b->front && !(radio_space(space, b->style) && is_button((uintptr_t)b->class_name, 1)))
        return 0;
    for (unsigned depth = 0; b && depth < WINDOWS; ++depth) {
        const uintptr_t parent = child_parent(b);
        if (parent == root) return 1;
        b = parent ? binding(parent) : NULL;
    }
    return 0;
}
#else
static int watched_control(uintptr_t h, uintptr_t root, int space) {
    const Owner *o = find_window((u32)h);
    return o && o->tid == me() && o->root == root &&
           (o->info.proc || (!o->ending && o->info.button && radio_space(space, o->info.style)));
}
uintptr_t __stdcall GetFocus(void);
// The top-level window of a field that keys are passed on to, or 0.
u32 wxe_key_root(u32 h) {
    enter();
    const Owner *o = find_window(h);
    const u32 root = o && o->root != h && watched_control(h, o->root, 0) ? o->root : 0;
    leave();
    return root;
}
#endif
static void target_key(uint64_t *event) {
    if (event[1] < 0x100 || event[1] > 0x105) return; // WM_KEYDOWN to WM_SYSKEYUP
    const uintptr_t focus = GetFocus();
    if (!focus || focus == event[0]) return;
    const int space = (event[1] == 0x100 || event[1] == 0x101) && event[2] == 0x20;
    enter();
    if (watched_control(focus, (uintptr_t)event[0], space)) event[0] = focus;
    leave();
}
