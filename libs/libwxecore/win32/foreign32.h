// SPDX-License-Identifier: MIT
// Windows of other processes in 32-bit programs, included by messages.c. A
// program can take such a window into its own and place it there, as hosts of
// browser controls do. The thread of the window carries the requests out.
// 64-bit programs have the same rules in dialog64.h and controls64.h.
int wxe_peer_window(u32 h) {
    PeerInfo peer;
    return !own_window(h) && peer_info(h, &peer);
}
u32 wxe_peer_parent(u32 h) {
    PeerInfo peer;
    return !own_window(h) && peer_info(h, &peer) ? (u32)peer.parent : 0;
}
// The window of another process that shows H, a window of this one, or 0.
u32 wxe_foreign_container(u32 h) {
    if (!h || h == DESKTOP_WINDOW || h >= 0x7ffe0000u) return 0; // message-only
    const u32 parent = wxe_call(PEERS, PEER_CONTAINER, h, 0, 0);
    return parent && !own_window(parent) ? parent : 0;
}
// PLACE is the WINDOWPOS of SetWindowPos.
int wxe_peer_place(u32 h, const void *place, u32 flags) {
    const WinMessage m = {.h = h, .msg = PLACE_WINDOW, .l = U(place)};
    if (flags & 0x4000) return peer_send(m, 1, PEER_POSTED | PEER_NOTIFY, 0, NULL) != 0; // SWP_ASYNCWINDOWPOS
    return peer_send(m, 1, 0, UINT32_MAX, NULL) != 0;
}
// Data that everybody may read. Only the owner changes it.
static u32 peer_long(u32 h, int index, int write) {
    PeerInfo peer;
    if (!peer_info(h, &peer)) return fail(1400);
    if (write) return fail(5);
    switch (index) {
    case -20: return peer.extended;
    case -16: return (peer.style & ~0x10000000u) | (peer.visible ? 0x10000000u : 0);
    case -8: return (u32)peer.parent;
    }
    return fail(5);
}
