// SPDX-License-Identifier: MIT
// What the files of USER32 share: the lock and the narrow views of the
// window and thread tables that messages.c owns.
#pragma once
#include "dispatcher.h"
enum { THREADS = 128, WINDOWS = 256 };
typedef struct {
    int min, max, pos;
    u32 page;
    int dragged, track; // the thumb follows the pointer, and where it is
} ScrollState;

DISPATCH_IMPORT u32 __stdcall GetCurrentThreadId(void);
void wxe_window_lock(void);
void wxe_window_unlock(void);

// Everything below is called, and its result used, under that lock.

// The slot of a thread with a message queue, or THREADS.
unsigned wxe_queue_slot(u32 tid);
// The thread of a window of this process, or 0.
u32 wxe_window_thread(uintptr_t h);
// One of the three scroll bars of a window, or NULL.
ScrollState *wxe_window_scroll(uintptr_t h, u32 bar);
// How a window expects its texts. SetWindowLongPtrA and W decide with a new
// procedure, before that the class does.
enum { TEXT_OF_CLASS, TEXT_ANSI, TEXT_WIDE };
int wxe_window_text_kind(uintptr_t h);
#ifdef _M_IX86
// Whether the window gave up its input context, or NULL.
int *wxe_window_imc_detached(u32 h);
#else
// Whether a window of the calling thread has captured the mouse.
int wxe_window_captured(void);
#endif
