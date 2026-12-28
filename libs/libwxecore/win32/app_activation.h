// SPDX-License-Identifier: MIT
// WM_ACTIVATEAPP: a thread comes to the foreground or leaves it. The desktop
// reports each window by itself. A change between two windows of one thread
// arrives as "inactive" and "active", so leaving counts after a moment only.
// Callers hold the queue lock. `slot` is the number of the thread's queue.
#pragma once
#include "dispatcher.h"

// A window became active. 1 when the thread was in the background before.
int app_entered(u32 slot, u32 tid);
// A window became inactive.
void app_left(u32 slot, u32 tid, u32 now);
// Milliseconds until the thread counts as gone, 0 now, UINT32_MAX never.
u32 app_rest(u32 slot, u32 tid, u32 now);
// Is any thread about to leave? Needs no lock: the answer spares taking it.
int app_leaving(void);
// The time is over. 1 when the thread has gone to the background.
int app_settle(u32 slot, u32 tid, int still_active);
