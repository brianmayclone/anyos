// SPDX-License-Identifier: MIT
#include "app_activation.h"
#include "window_table.h"

enum { MOMENT = 100 };
typedef struct {
    u32 tid, since;
    int active, leaving;
} App;
static App apps[THREADS];

// A slot can go to a new thread, which starts in the background.
static App *app(u32 slot, u32 tid) {
    if (slot >= THREADS) return NULL;
    if (apps[slot].tid != tid) apps[slot] = (App){.tid = tid};
    return &apps[slot];
}
int app_entered(u32 slot, u32 tid) {
    App *a = app(slot, tid);
    if (!a) return 0;
    int first = !a->active;
    a->active = 1, a->leaving = 0;
    return first;
}
void app_left(u32 slot, u32 tid, u32 now) {
    App *a = app(slot, tid);
    if (a && a->active) a->leaving = 1, a->since = now;
}
u32 app_rest(u32 slot, u32 tid, u32 now) {
    App *a = app(slot, tid);
    if (!a || !a->leaving) return UINT32_MAX;
    u32 spent = now - a->since;
    return spent < MOMENT ? MOMENT - spent : 0;
}
int app_settle(u32 slot, u32 tid, int still_active) {
    App *a = app(slot, tid);
    if (!a || !a->leaving) return 0;
    a->leaving = 0;
    if (!still_active) a->active = 0;
    return !still_active;
}
