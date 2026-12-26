// SPDX-License-Identifier: MIT
// The close button of a window, included by messages.c. Windows sends the
// command SC_CLOSE first, and DefWindowProc makes WM_CLOSE of it. Some games
// only listen to the command. The desktop marks its WM_CLOSE for that. Dialogs
// and windows without a procedure of the program get WM_CLOSE as before.
#pragma once
enum { SYSTEM_COMMAND = 0x112, SC_CLOSE = 0xf060 };

static void close_command(uint64_t *event) {
    if (event[1] != 0x10 || event[2] != SC_CLOSE) return;
    enter();
#ifdef _M_IX86
    const Owner *w = find_window((u32)event[0]);
    int own = w && w->info.proc && !w->info.dialog_proc;
#else
    const Window64 *w = binding((uintptr_t)event[0]);
    int own = w && w->proc && !w->dialog_unit;
#endif
    leave();
    if (own) event[1] = SYSTEM_COMMAND;
    else event[2] = 0;
}
