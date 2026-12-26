// SPDX-License-Identifier: MIT
// USER timers belong to an owning GUI thread. Synthesize at most one
// low-priority WM_TIMER per timer when the queue is actually inspected.
typedef struct {
    uintptr_t hwnd, id, callback;
    u32 tid, period, slack, due;
} UserTimer;
enum { USER_TIMERS = 256, QS_TIMER = 0x10, WM_TIMER = 0x113 };
static UserTimer user_timers[USER_TIMERS];
static unsigned timer_count;
static uintptr_t next_timer_id;

// Called under the message queue lock. Reuse an existing wakeup only
// when its deadline falls in the caller's permitted tolerance interval.
static void schedule_user_timer(UserTimer *timer, u32 now) {
    u32 wait = timer->period;
    if (timer->slack) {
        for (unsigned i = 0; i < timer_count; ++i) {
            UserTimer *other = &user_timers[i];
            u32 delta = other->due - now;
            if (other != timer && other->tid == timer->tid && delta >= timer->period &&
                delta <= INT32_MAX && delta - timer->period <= timer->slack &&
                (wait == timer->period || delta < wait)) {
                wait = delta;
                if (wait == timer->period) break;
            }
        }
    }
    timer->due = now + wait;
}

static UserTimer *lookup_user_timer(u32 tid, uintptr_t hwnd, uintptr_t id) {
    for (unsigned i = 0; i < timer_count; ++i) {
        UserTimer *t = &user_timers[i];
        if (t->tid == tid && t->hwnd == hwnd && t->id == id)
            return t;
    }
    return NULL;
}
static void discard_user_timers(u32 tid, uintptr_t hwnd) {
    for (unsigned i = 0; i < timer_count; ) {
        UserTimer *t = &user_timers[i];
        if (t->tid == tid && (!hwnd || t->hwnd == hwnd))
            *t = user_timers[--timer_count];
        else
            ++i;
    }
}

uintptr_t WIN(SetCoalescableTimer, 20)
SetCoalescableTimer(uintptr_t hwnd, uintptr_t id, u32 ms, uintptr_t callback, u32 tolerance) {
    if (tolerance == UINT32_MAX) tolerance = 0; // TIMERV_NO_COALESCING
    if (tolerance > 0x7ffffff5u)
        return fail(87);
    if (!hwnd && !ensure_queue()) return 0;
    u32 now = GetTickCount();
    enter();
    // Any thread of the process may set the timer of a window. The thread of
    // the window receives its messages.
    u32 tid = hwnd ? raw_owner(hwnd) : me();
    if (!tid) {
        leave();
        return fail(1400);
    }
    UserTimer *t = lookup_user_timer(tid, hwnd, id);
    if (!t) {
        if (timer_count == USER_TIMERS) {
            leave();
            return fail(1158);
        }
        if (!hwnd || !id) {
            do {
                id = ++next_timer_id;
            } while (!id || lookup_user_timer(tid, hwnd, id));
        }
        t = &user_timers[timer_count++];
    }
    if (ms < 10) ms = 10;
    if (ms > INT32_MAX) ms = INT32_MAX;
    *t = (UserTimer){hwnd, id, callback, tid, ms, tolerance, 0};
    schedule_user_timer(t, now);
    leave();
    if (tid != me()) news_tell(tid);
    return id;
}
uintptr_t WIN(SetTimer, 16) SetTimer(uintptr_t hwnd, uintptr_t id, u32 ms, uintptr_t callback) {
    return SetCoalescableTimer(hwnd, id, ms, callback, 0);
}
int WIN(KillTimer, 8) KillTimer(uintptr_t hwnd, uintptr_t id) {
    enter();
    UserTimer *t = lookup_user_timer(hwnd ? raw_owner(hwnd) : me(), hwnd, id);
    if (t) *t = user_timers[--timer_count];
    leave();
    // A message already materialized by PM_NOREMOVE remains in the queue.
    return t != NULL;
}

// How long a message loop of this thread may sleep: until its next timer.
static u32 loop_pause(void) {
    u32 tid = me(), pause = NEWS_LOOP;
    enter();
    u32 now = GetTickCount();
    for (unsigned i = 0; i < timer_count; ++i) {
        int32_t left = (int32_t)(user_timers[i].due - now);
        // One that is long due waits behind other messages, or the caller
        // filters it. One that has just become due was not seen yet.
        if (user_timers[i].tid == tid && left > -16 && left < (int32_t)pause)
            pause = left > 0 ? (u32)left : 1;
    }
    leave();
    return pause;
}

static int stage_user_timer(uintptr_t hwnd, u32 low, u32 high, u32 mask) {
    if ((mask && !(mask & QS_TIMER)) || ((low || high) && (low > WM_TIMER || high < WM_TIMER)))
        return 0;
    u32 tid = me();
    enter();
    if (!timer_count || !queue_room(1)) {
        leave();
        return 0;
    }
    u32 now = GetTickCount();
    for (unsigned i = 0; i < timer_count; ++i) {
        UserTimer *t = &user_timers[i];
        if (t->tid != tid || (int32_t)(now - t->due) < 0 ||
            (hwnd && !filter_takes(hwnd, t->hwnd)))
            continue;
        unsigned j = 0;
        for (; j < count; ++j)
            if (queue[j].category == QS_TIMER && queue[j].tid == tid &&
                queue[j].data.h == t->hwnd && queue[j].data.w == t->id)
                break;
        if (j != count) continue;
        queue[count++] = (Message){.tid = tid, .category = QS_TIMER,
            .data = {.h = t->hwnd, .msg = WM_TIMER, .w = t->id, .l = t->callback, .ticks = now}};
        schedule_user_timer(t, now);
        leave();
        return 1;
    }
    leave();
    return 0;
}
