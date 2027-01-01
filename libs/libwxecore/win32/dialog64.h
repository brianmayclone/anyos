// SPDX-License-Identifier: MIT
// Modeless dialogs and ordinary window classes share the same MSG pump.
// Keep callbacks in the caller's thread and never hold the queue lock
// across a dialog procedure or a round trip to anyUI.
DISPATCH_IMPORT uintptr_t WxeGetParent(uintptr_t);
DISPATCH_IMPORT int WxeReparentChild(uintptr_t, uintptr_t);

uintptr_t WIN(GetParent, 4) GetParent(uintptr_t h) {
    sync_container(h);
    enter();
    Window64 *b = h ? binding(h) : NULL;
    int managed = b && b->proc;
    uintptr_t parent = managed ? b->parent : 0;
    leave();
    PeerInfo peer;
    if (!b && peer_info(h, &peer)) return peer.parent;
    return managed ? parent : WxeGetParent(h);
}

// Registered child windows share the native host of their root. Make
// the native change first, without holding the process queue lock.
static int move_child(uintptr_t h, uintptr_t parent, uintptr_t carrier) {
    // A native child shares its host. Ending a loan with PEER_EMBED(0)
    // cannot give it a desktop surface. Keep both parent links intact.
    if (!parent) return 0;
    int shown_elsewhere = WxePeers(PEER_CONTAINER, h, 0, 0) != 0;
    if (carrier && parent >= 0x7ffe0000)
        return !shown_elsewhere || WxePeers(PEER_EMBED, h, 0, 0);
    if (!carrier) {
        if (shown_elsewhere) WxePeers(PEER_EMBED, h, 0, 0);
        if (WxeReparentChild(h, parent)) return 1;
    }
    // Another top-level window: the hidden host shows its child there.
    return WxePeers(PEER_EMBED, h, parent, 0) != 0;
}
uintptr_t WIN(SetParent, 8) SetParent(uintptr_t h, uintptr_t parent) {
    if (parent == 1) parent = 0;
    sync_container(h);
    enter();
    Window64 *b = h ? binding(h) : NULL;
    if (!b) {
        leave();
        // The window belongs to another process. It learns of its new parent
        // through sync_container.
        PeerInfo peer;
        if (!peer_info(h, &peer) || (parent && !IsWindow(parent))) return fail(1400);
        return WxePeers(PEER_EMBED, h, parent, 0);
    }
    if (!b->proc && parent != b->parent) {
        leave();
        return fail(50);
    }
    // A top-level window can move into a window of another process and back.
    int special = !parent || parent == UINTPTR_MAX - 2;
    int foreign = !special && !binding(parent) && !raw_owner(parent);
    int embedded = b->child_of && !raw_owner(b->child_of);
    uintptr_t given = 0;
    if (b->proc && (foreign || embedded)) {
        uintptr_t before = b->child_of ? b->child_of : 1;
        u32 serial = b->serial;
        PeerInfo peer;
        leave();
        if (foreign && !peer_info(parent, &peer)) return fail(1400);
        // A lent child returns to its own top-level window, nowhere else.
        if (h >= 0x40000000 && !parent) return fail(50);
        if (!WxePeers(PEER_EMBED, h, foreign ? parent : 0, 0)) return 0;
        enter();
        b = binding(h);
        if (!b || b->serial != serial) {
            leave();
            return fail(1400);
        }
        b->parent = b->child_of = foreign ? parent : 0;
        b->reparented = 1;
        if (foreign || !parent) {
            leave();
            return before;
        }
        given = before;
    }
    uintptr_t next = parent;
    for (unsigned depth = 0; next && next != 1 && next != UINTPTR_MAX - 2; ++depth) {
        if (next == h || depth == WINDOWS) {
            leave();
            return fail(87);
        }
        Window64 *ancestor = binding(next);
        if (!ancestor || ancestor->tid != b->tid) {
            leave();
            return fail(ancestor ? 50 : 1400);
        }
        next = ancestor->parent;
    }
    uintptr_t old = b->child_of ? b->child_of :
                    (b->style & 0x40000000 || b->parent == UINTPTR_MAX - 2) ? b->parent : 1;
    if (b->proc && h >= 0x40000000 && h < 0x7ffe0000 && old != parent) {
        u32 serial = b->serial;
        uintptr_t carrier = b->carrier;
        leave();
        if (!move_child(h, parent, carrier)) return fail(50);
        enter();
        b = binding(h);
        if (!b || b->serial != serial) {
            leave();
            return fail(1400);
        }
    }
    if (b->proc) {
        b->parent = parent;
        b->child_of = parent;
        b->drawn = ++highest_layer;
        b->behind = 0;
        b->reparented = 1;
    }
    leave();
    return given ? given : old;
}
DISPATCH_IMPORT short WxeGetKeyState(int);
DISPATCH_IMPORT uintptr_t GetNextDlgTabItem(uintptr_t, uintptr_t, int);
__declspec(dllexport) uintptr_t GetFocus(void);
__declspec(dllexport) uintptr_t SetFocus(uintptr_t);
DISPATCH_IMPORT uintptr_t GetDlgItem(uintptr_t, int);
DISPATCH_IMPORT int WxeIsWindowEnabled(uintptr_t);
DISPATCH_IMPORT int WxeEnableWindow(uintptr_t, int);
uintptr_t WIN(SendMessageW, 16) SendMessageW(uintptr_t, u32, uintptr_t, uintptr_t);
#include "dispatch64.h"

int WIN(ChangeWindowMessageFilterEx, 16)
ChangeWindowMessageFilterEx(uintptr_t h, u32 message, u32 action, u32 *filter) {
    (void)message;
    if (action > 2 || (filter && filter[0] != 8)) {
        SetLastError(87);
        return 0;
    }
    if (filter) filter[1] = 0;
    if (!IsWindow(h)) {
        SetLastError(1400);
        return 0;
    }
    // WXE has no configurable cross-integrity message delivery. Never
    // report that a requested exception to the filter was installed.
    SetLastError(50);
    return 0;
}

uintptr_t WIN(SendDlgItemMessageW, 20)
SendDlgItemMessageW(uintptr_t dialog, int id, u32 message, uintptr_t w, uintptr_t l) {
    uintptr_t child = GetDlgItem(dialog, id);
    return child ? SendMessageW(child, message, w, l) : 0;
}
u32 WIN(IsDlgButtonChecked, 8) IsDlgButtonChecked(uintptr_t dialog, int id) {
    return (u32)SendDlgItemMessageW(dialog, id, 0xf0, 0, 0); // BM_GETCHECK
}
int WIN(CheckDlgButton, 12) CheckDlgButton(uintptr_t dialog, int id, u32 state) {
    uintptr_t child = GetDlgItem(dialog, id);
    if (!child || state > 2) return 0;
    SendMessageW(child, 0xf1, state, 0); // BM_SETCHECK
    return SendMessageW(child, 0xf0, 0, 0) == state;
}

// The native bridge owns built-in widgets. Registered classes retain
// their current style locally, separate from the creation snapshot.
int WIN(IsWindowEnabled, 4) IsWindowEnabled(uintptr_t h) {
    enter();
    Window64 *b = h ? binding(h) : NULL;
    int enabled = b && b->proc ? !(b->style & 0x08000000) : -1;
    leave();
    return enabled < 0 ? WxeIsWindowEnabled(h) : enabled;
}

int WIN(EnableWindow, 8) EnableWindow(uintptr_t h, int enable) {
    enter();
    Window64 *b = h ? binding(h) : NULL;
    if (!b || !b->proc) {
        leave();
        if (wxe_elsewhere(h)) return (int)SendMessageW(h, ENABLE_CONTROL, (uintptr_t)enable, 0);
        return WxeEnableWindow(h, enable);
    }
    int disabled = !!(b->style & 0x08000000);
    u32 serial = b->serial;
    leave();
    if (!enable) SendMessageW(h, 0x1f, 0, 0); // WM_CANCELMODE
    enter();
    b = binding(h);
    if (!b || b->serial != serial) {
        leave();
        return fail(1400);
    }
    int changed = !!(b->style & 0x08000000) == !!enable;
    if (enable) b->style &= ~0x08000000u;
    else b->style |= 0x08000000;
    int top = !child_parent(b);
    leave();
    if (changed && top) WxeWindowRelation(h, 1, !enable);
    if (changed) SendMessageW(h, 0x0a, !!enable, 0); // WM_ENABLE
    return disabled;
}

static int disabled_target(uintptr_t h) {
    for (unsigned depth = 0; h && depth < WINDOWS; ++depth) {
        Window64 *b = binding(h);
        if (!b) break;
        if (b->proc && (b->style & 0x08000000)) return 1;
        h = child_parent(b);
    }
    return 0;
}

// Windows sets all upper bits of a key that is down. Qt looks at 0x80.
enum { KEY_DOWN = -128 };
short WIN(GetKeyState, 4) GetKeyState(int vk) {
    if ((unsigned)vk >= 256) return 0;
    // Shift, Ctrl and Alt are queue input too. Querying the latest host
    // window loses modifiers when an app creates hidden helper windows.
    if (vk && vk != 3 && vk < 7) {
        int down = queue_button(vk);
        if (down < 0) down = WxeGetKeyState(vk) < 0;
        return down ? KEY_DOWN : 0;
    }
    int index = vk == 0x14 ? 0 : vk == 0x90 ? 1 : vk == 0x91 ? 2 : -1;
    short lock = index >= 0 ? WxeGetKeyState(vk) : 0;
    enter();
    unsigned slot = queue_slot(me());
    if (index >= 0) {
        if (slot < THREADS) {
            lock ^= queue_flips[slot][index];
            if (queue_keys[slot][vk] & 0x80) lock |= KEY_DOWN;
        }
        leave();
        return lock;
    }
    unsigned state = slot < THREADS ? queue_keys[slot][vk] : 0;
    leave();
    return (short)((state & 0x80 ? KEY_DOWN : 0) | (state & 1));
}

// Replaces the key state of the calling thread's queue. Mouse buttons stay
// with the native host. The lock keys do too, but this queue sees
// them turned over if the program asked for the other state.
int WIN(SetKeyboardState, 4) SetKeyboardState(const unsigned char *state) {
    if (!state) return fail(87);
    if (!ensure_queue()) return 0;
    const short caps = WxeGetKeyState(0x14), num = WxeGetKeyState(0x90), scroll = WxeGetKeyState(0x91);
    enter();
    unsigned slot = queue_slot(me());
    if (slot < THREADS) {
        __builtin_memcpy(queue_keys[slot], state, 256);
        queue_flips[slot][0] = (caps ^ state[0x14]) & 1;
        queue_flips[slot][1] = (num ^ state[0x90]) & 1;
        queue_flips[slot][2] = (scroll ^ state[0x91]) & 1;
    }
    leave();
    return slot < THREADS ? 1 : fail(8);
}

int WIN(GetKeyboardState, 4) GetKeyboardState(unsigned char *state) {
    if (!state) return fail(87);
    enter();
    unsigned slot = queue_slot(me());
    if (slot < THREADS) __builtin_memcpy(state, queue_keys[slot], 256);
    else __builtin_memset(state, 0, 256);
    leave();
    // Buttons and the lock keys come from the native host.
    static const unsigned char keys[] = {1, 2, 4, 5, 6, 0x14, 0x90, 0x91};
    for (unsigned i = 0; i < sizeof keys; ++i) {
        short value = GetKeyState(keys[i]);
        state[keys[i]] = (value < 0 ? 0x80 : 0) | (value & 1);
    }
    return 1;
}

static int dialog_contains(uintptr_t dialog, uintptr_t h) {
    if (!dialog || !h || WxeWindowOwner(dialog) != me())
        return 0;
    for (unsigned depth = 0; h && depth < WINDOWS; ++depth) {
        if (h == dialog)
            return 1;
        h = GetParent(h);
    }
    return 0;
}

#include "dialog_arrows.h"

static int process_dialog_key(uintptr_t dialog, const WinMessage *msg) {
    uintptr_t key = msg->w;
    if (msg->msg != 0x100 || (key != 9 && key != 13 && key != 27 && (key < 0x25 || key > 0x28)))
        return 0;
    uintptr_t target = msg->h;
    if (target == dialog) {
        uintptr_t focus = GetFocus();
        if (focus && dialog_contains(dialog, focus))
            target = focus;
    }
    uintptr_t code = SendMessageW(target, 0x87, key, (uintptr_t)msg); // WM_GETDLGCODE
    if (key >= 0x25) return radio_arrow(dialog, target, key, code);
    if ((code & 4) || (key == 9 && (code & 2)))
        return 0; // DLGC_WANTALLKEYS / DLGC_WANTTAB
    if (key == 9) {
        uintptr_t next = GetNextDlgTabItem(dialog, target == dialog ? 0 : target,
                                            GetKeyState(0x10) < 0);
        if (!next)
            return 0;
        SetFocus(next);
        return 1;
    }
    u32 id = 2; // IDCANCEL
    if (key == 13) {
        u32 def = (u32)SendMessageW(dialog, 0x400, 0, 0); // DM_GETDEFID
        id = (def >> 16) == 0x534b ? def & 0xffff : 1;
    }
    uintptr_t button = GetDlgItem(dialog, id);
    if (button && !IsWindowEnabled(button))
        return 1;
    SendMessageW(dialog, 0x111, id, button); // WM_COMMAND, BN_CLICKED
    return 1;
}

static int dialog_message(uintptr_t dialog, const WinMessage *msg, int wide) {
    if (!msg || msg->msg == 0x12 || !dialog_contains(dialog, msg->h))
        return 0;
    WinMessage offered = *msg;
    if (CallMsgFilterW(&offered, 0)) return 1; // MSGF_DIALOGBOX
    if (!process_dialog_key(dialog, msg)) {
        TranslateMessage(msg);
        if (wide)
            DispatchMessageW(msg);
        else
            DispatchMessageA(msg);
    }
    return 1;
}

int WIN(IsDialogMessageW, 8) IsDialogMessageW(uintptr_t dialog, const WinMessage *msg) {
    return dialog_message(dialog, msg, 1);
}
int WIN(IsDialogMessageA, 8) IsDialogMessageA(uintptr_t dialog, const WinMessage *msg) {
    return dialog_message(dialog, msg, 0);
}
