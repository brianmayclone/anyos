// SPDX-License-Identifier: MIT
// Keys that a control drawn by the desktop does not use itself, such as Enter
// and Escape, come with its top-level window. If the program put a procedure
// of its own before the focused control, they go there, as on Windows.
// Included by messages.c.
#ifdef _M_X64
static int watched_control(uintptr_t h, uintptr_t root) {
    Window64 *b = binding(h);
    if (!b || b->proc || !b->front || b->ending || b->tid != me()) return 0;
    for (unsigned depth = 0; b && depth < WINDOWS; ++depth) {
        const uintptr_t parent = child_parent(b);
        if (parent == root) return 1;
        b = parent ? binding(parent) : NULL;
    }
    return 0;
}
#else
static int watched_control(uintptr_t h, uintptr_t root) {
    const Owner *o = find_window((u32)h);
    return o && o->tid == me() && o->info.proc && o->root == root;
}
uintptr_t __stdcall GetFocus(void);
#endif
static void target_key(uint64_t *event) {
    if (event[1] < 0x100 || event[1] > 0x105) return; // WM_KEYDOWN to WM_SYSKEYUP
    const uintptr_t focus = GetFocus();
    if (!focus || focus == event[0]) return;
    enter();
    if (watched_control(focus, (uintptr_t)event[0])) event[0] = focus;
    leave();
}
