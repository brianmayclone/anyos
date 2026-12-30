// SPDX-License-Identifier: MIT
// Children of windows without pixels, included by messages.c: a message-only
// window or a hidden popup of no size. Windows Forms creates every control
// without a parent in such a window and moves it into its form later. The
// child lives in a hidden native window, its carrier, until SetParent shows it
// elsewhere. The program only sees the parent it named. As in window64.h.
enum { NO_PIXELS = 0x7ffe0000, NATIVE_PARENT = 0x12c, REPARENT_CHILD = 0x175, DESTROY_NATIVE = 0x119 };

u32 wxe_make_carrier(u32 parent, u32 style) {
    if (!(style & 0x40000000u) || parent < NO_PIXELS || parent == UINT32_MAX - 2) return 0;
    enter();
    const Owner *o = find_window(parent);
    int own = o && o->tid == me();
    leave();
    return own ? wxe_call12(0x112, 0, U(L"Static"), U(L""), 0x80000000u, 0, 0, 1, 1, 0, 0, 0, 0) : 0;
}
void wxe_drop_carrier(u32 carrier) {
    if (carrier) wxe_call(DESTROY_NATIVE, carrier, 0, 0, 0);
}
void wxe_keep_carrier(u32 h, u32 carrier) {
    enter();
    Owner *o = find_window(h);
    if (o) o->carrier = carrier;
    leave();
}
// The parent of a child whose native window has another one, or 0.
u32 wxe_named_parent(u32 h) {
    enter();
    const Owner *o = h ? find_window(h) : NULL;
    u32 parent = o && (o->carrier || o->moved) ? o->info.parent : 0;
    leave();
    return parent;
}
// SetParent moved the window. It ends with its new parent, and so do the
// windows in it.
static void parent_changed(u32 h, u32 parent, int moved) {
    enter();
    Owner *o = find_window(h);
    const Owner *up = find_window(parent);
    if (o && up) {
        const u32 root = up->root;
        for (unsigned i = 0; i < WINDOWS; ++i)
            if (owners[i].h == h || child_locked(h, owners[i].h)) owners[i].root = root;
        o->info.parent = parent, o->moved = moved, o->drawn = ++highest_layer;
    }
    leave();
}
int wxe_move_child(u32 h, u32 parent) {
    enter();
    const Owner *o = find_window(h), *up = find_window(parent);
    u32 error = !o || !up ? 1400 : up->tid != o->tid ? 50 : h == parent || child_locked(h, parent) ? 87 : 0;
    const u32 carrier = o ? o->carrier : 0;
    leave();
    if (error) return fail(error);
    const int elsewhere = wxe_call(PEERS, PEER_CONTAINER, h, 0, 0) != 0;
    if (carrier && parent >= NO_PIXELS) { // back into its carrier
        if (elsewhere && !wxe_call(PEERS, PEER_EMBED, h, 0, 0)) return fail(50);
        parent_changed(h, parent, 0);
        return 1;
    }
    // Keep an outstanding loan until the original host accepts the child.
    // For another host EMBED checks the new destination before replacing it.
    u32 original = !carrier && elsewhere ? wxe_call(NATIVE_PARENT, h, 0, 0, 0) : 0;
    if (!carrier && (!elsewhere || original) && wxe_call(REPARENT_CHILD, h, parent, 0, 0)) {
        if (elsewhere && !wxe_call(PEERS, PEER_EMBED, h, 0, 0)) {
            if (original != parent) wxe_call(REPARENT_CHILD, h, original, 0, 0);
            return fail(50);
        }
        parent_changed(h, parent, 0);
        return 1;
    }
    // Another top-level window: the hidden one shows its child there.
    if (!wxe_call(PEERS, PEER_EMBED, h, parent, 0)) return fail(50);
    parent_changed(h, parent, 1);
    return 1;
}
