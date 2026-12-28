// SPDX-License-Identifier: MIT
// WM_SETICON and WM_GETICON of 64-bit windows. A window keeps the small and
// the large icon the program set, and the one of its class or program file.
// The Dock shows the large one, else the small one, else the last.
#pragma once
extern uintptr_t wxe_bind_icon(uintptr_t window, uintptr_t icon, int main_window);
extern int wxe_show_icon(uintptr_t window, uintptr_t icon);

// No owner, or WS_EX_APPWINDOW, and not WS_EX_TOOLWINDOW.
static int main_window64(uintptr_t owner, u32 extended) {
    return extended & 0x40000 || (!owner && !(extended & 0x80));
}

// Called once for a new window.
static void first_icon64(uintptr_t h, uintptr_t icon) {
    enter();
    const Window64 *b = binding(h);
    const int main_window = b && !child_parent(b) && main_window64(b->parent, b->extended);
    leave();
    icon = wxe_bind_icon(h, icon, main_window);
    enter();
    Window64 *now = binding(h);
    if (now) now->icons[2] = icon;
    leave();
}

static uintptr_t icon_message64(uintptr_t h, int set, uintptr_t kind, uintptr_t icon) {
    if (!set && kind == 2) kind = 0; // ICON_SMALL2
    if (kind > 1) return 0;
    enter();
    Window64 *b = binding(h);
    uintptr_t previous = 0, shown = 0;
    int visible = 0;
    if (b) {
        previous = b->icons[kind];
        if (set) b->icons[kind] = icon;
        shown = b->icons[1] ? b->icons[1] : b->icons[0] ? b->icons[0] : b->icons[2];
        // A dialog of the program does not replace the icon of its owner.
        visible = !child_parent(b) && main_window64(b->parent, b->extended);
    }
    leave();
    if (set && visible) wxe_show_icon(h, shown);
    return previous;
}
