// SPDX-License-Identifier: MIT
// cc -std=c11 -Wall -Wextra -Werror tests/compat/windows_carrier32_host.c -o /tmp/carrier32
// Model the native host separately from GetParent's process-local record.
#include <assert.h>
#include <stddef.h>
#include <stdint.h>
typedef uint32_t u32;
enum { WINDOWS = 6, PEERS = 0x317, PEER_EMBED = 6, PEER_CONTAINER = 7 };
enum { HOST = 1, MIDDLE, CHILD, LOAN, OTHER };
typedef struct {
    u32 h, tid, root, carrier, moved, drawn;
    struct { u32 parent; } info;
} Owner;
static Owner owners[WINDOWS];
static u32 highest_layer, container, error, detaches;
static int visible, refuse_return;
static u32 native_parent = MIDDLE;
static void enter(void) {}
static void leave(void) {}
static u32 me(void) { return 1; }
static Owner *find_window(u32 h) { return h && h < WINDOWS ? &owners[h] : NULL; }
static int child_locked(u32 parent, u32 child) {
    return child && parent && owners[child].info.parent == parent;
}
static int fail(u32 e) { error = e; return 0; }
#define U(x) ((u32)(uintptr_t)(x))
#define wxe_call12(...) 0
static u32 wxe_call(u32, u32, u32, u32, u32);
#include "../../libs/libwxecore/win32/carrier32.h"

static u32 wxe_call(u32 nr, u32 op, u32 h, u32 target, u32 unused) {
    (void)unused;
    if (nr == NATIVE_PARENT) return native_parent;
    if (nr == REPARENT_CHILD) {
        if (op != CHILD || (h != MIDDLE && h != HOST)) return 0;
        native_parent = h;
        return 1;
    }
    assert(nr == PEERS && h == CHILD);
    if (op == PEER_CONTAINER) return container;
    assert(op == PEER_EMBED);
    if (target ? visible : refuse_return) return 0;
    if (!target) ++detaches;
    u32 before = container ? container : MIDDLE;
    container = target;
    return before;
}

int main(void) {
    for (u32 h = 1; h < WINDOWS; ++h) {
        owners[h].h = owners[h].root = h;
        owners[h].tid = 1;
    }
    owners[MIDDLE].root = owners[CHILD].root = HOST;
    owners[MIDDLE].info.parent = HOST;
    owners[CHILD].info.parent = MIDDLE;
    assert(wxe_move_child(CHILD, LOAN) && container == LOAN);
    visible = 1;
    assert(!wxe_move_child(CHILD, OTHER) && error == 50);
    assert(container == LOAN && !detaches);
    assert(wxe_named_parent(CHILD) == LOAN && owners[CHILD].root == LOAN);
    visible = 0;
    assert(wxe_move_child(CHILD, OTHER) && container == OTHER && !detaches);
    visible = 1;
    refuse_return = 1;
    assert(!wxe_move_child(CHILD, HOST) && error == 50);
    assert(container == OTHER && native_parent == MIDDLE && !detaches);
    assert(wxe_named_parent(CHILD) == OTHER);
    refuse_return = 0;
    assert(wxe_move_child(CHILD, MIDDLE) && !container && detaches == 1);
    assert(!wxe_named_parent(CHILD) && owners[CHILD].root == HOST);
}
