// SPDX-License-Identifier: MIT
// WM_KILLFOCUS and WM_SETFOCUS of PE32 programs around SetFocus, which
// DefWindowProc calls for an activated window without focus. The UI host knows
// which control receives keys, here is what the program was told.
// A change to another program is not reported yet: games answer it by pausing
// or by giving the pointer back.
#include "window_table.h"
#include "focus32.h"
intptr_t __stdcall SendMessageW(uintptr_t, u32, uintptr_t, intptr_t);
extern void *wxe_own_proc(u32 h);
u32 __stdcall GetFocus(void);
int __stdcall IsChild(uintptr_t, uintptr_t);
enum { KILL = 8, SET = 7, ROOT_END = 0x40000000 };
typedef struct { u32 tid, window, away; } Told;
static Told told[THREADS];

// The record of the calling thread, or NULL. Under the window lock.
static Told *record(void) {
    const u32 tid = GetCurrentThreadId();
    const unsigned slot = wxe_queue_slot(tid);
    if (slot >= THREADS) return NULL;
    if (told[slot].tid != tid) told[slot].tid = tid, told[slot].window = told[slot].away = 0;
    return &told[slot];
}
static void send(u32 h, u32 message, u32 other) {
    // A native control without a procedure of the program has no use for it.
    if (wxe_own_proc(h)) SendMessageW(h, message, other, 0);
}

int wxe_focus_leave(u32 h, u32 old) {
    wxe_window_lock();
    Told *known = record();
    const u32 before = known ? known->window : 0;
    // The host names controls only. A top-level window that was told has the
    // focus, however often a game asks for it.
    const int same = !known || (before == h && (!h || h < ROOT_END || old == h));
    if (known) known->window = h, known->away = 0;
    const int alive = before && wxe_window_thread(before) == GetCurrentThreadId();
    wxe_window_unlock();
    if (same) return FOCUS_KNOWN;
    if (alive && before != h) send(before, KILL, h);
    // The handler may have moved the focus or destroyed the new window.
    wxe_window_lock();
    known = record();
    const int current = known && known->window == h && (!h || wxe_window_thread(h));
    wxe_window_unlock();
    return current ? FOCUS_MOVES : FOCUS_TAKEN;
}
void wxe_focus_arrive(u32 h, u32 old) {
    if (h) send(h, SET, old == h ? 0 : old);
}
u32 wxe_focus_target(void) {
    wxe_window_lock();
    const Told *known = record();
    const u32 h = known ? known->window : 0;
    const int mine = h && !known->away && wxe_window_thread(h) == GetCurrentThreadId();
    wxe_window_unlock();
    return mine ? h : 0;
}
int wxe_focus_activated(u32 active) {
    wxe_window_lock();
    Told *known = record();
    if (known) known->away = !active;
    wxe_window_unlock();
    if (!active) return 0;
    // Another top-level window on the same thread can still own the focus.
    const u32 focus = GetFocus();
    return focus != active && (!focus || !IsChild(active, focus));
}
