// SPDX-License-Identifier: MIT
// ARM64 USER queues. Window procedures are called on their owning thread,
// outside the queue lock, including when a blocked sender receives a send.
#include <stdint.h>
#include <stddef.h>

typedef uint32_t u32;
typedef struct {
    uintptr_t h;
    u32 msg;
    uintptr_t w, l;
    u32 ticks;
    int x, y;
    u32 reserved;
} WinMessage;
_Static_assert(sizeof(WinMessage) == 48 && offsetof(WinMessage, w) == 16, "MSG64 ABI");
typedef struct { u32 tid, category, seen; WinMessage data; } Message;
enum { LIMIT = 128, POSTED = 10000, WM_QUIT = 18, WM_PAINT = 15,
       QS_PAINT = 32, QS_POST = 0x108, QS_SEND = 64 };
static u32 count, reserved;

#define DISPATCH_IMPORT __declspec(dllimport)
#define EXPORT __declspec(dllexport)
#define WIN(name, bytes) EXPORT
DISPATCH_IMPORT u32 GetCurrentThreadId(void);
DISPATCH_IMPORT u32 GetTickCount(void);
DISPATCH_IMPORT uintptr_t WxeUpdateRegion(uintptr_t, void *, uintptr_t);
DISPATCH_IMPORT void SetLastError(u32);
DISPATCH_IMPORT void AcquireSRWLockExclusive(uintptr_t *);
DISPATCH_IMPORT void ReleaseSRWLockExclusive(uintptr_t *);
DISPATCH_IMPORT u32 FlsAlloc(void (*)(void *));
DISPATCH_IMPORT int FlsSetValue(u32, void *);
DISPATCH_IMPORT int WxeTryMessage(WinMessage *);
DISPATCH_IMPORT int WxeTranslateMessage(const WinMessage *);
DISPATCH_IMPORT void WxePostQuit(int);
extern u32 wxe_owner(uintptr_t);
extern int wxe_size_reported(uintptr_t, u32, u32);
extern uintptr_t wxe_dispatch(uintptr_t, u32, uintptr_t, uintptr_t, int);

static uintptr_t lock;
static void enter(void) { AcquireSRWLockExclusive(&lock); }
static void leave(void) { ReleaseSRWLockExclusive(&lock); }
static u32 me(void) { return GetCurrentThreadId(); }
static int fail(u32 e) { SetLastError(e); return 0; }
static int filter_takes(uintptr_t target, uintptr_t h) {
    return target == UINTPTR_MAX ? !h : target == h;
}
static u32 raw_owner(uintptr_t h) { return wxe_owner(h); }
int wxe_queue_init(void);
static int ensure_queue(void) { return wxe_queue_init(); }

#include "../win32/message_queue.h"
// Select the PE32+ imports in the shared wait helper.
#define _M_X64 1
#include "../win32/news.h"
#undef _M_X64
#include "../win32/user_timers.h"
u32 wxe_loop_pause(void) { return loop_pause(); }
typedef uint16_t u16;
#include "../win32/clipboard64.h"

typedef struct Send Send;
struct Send {
    Send *next, *parent;
    u32 from, to;
    int running, answered, ansi;
    uintptr_t result;
    WinMessage data;
};
typedef struct {
    u32 tid, time, pos;
    int quitting, code;
    Send *active;
} Thread;
static Thread threads[LIMIT];
static Send *sends;
static u32 slot = UINT32_MAX;

static Thread *find(u32 tid) {
    for (unsigned i = 0; i < LIMIT; ++i)
        if (threads[i].tid == tid) return threads + i;
    return NULL;
}

enum { THREADS = LIMIT, WINDOWS = 256 };
static unsigned queue_slot(u32 tid) {
    Thread *t = find(tid);
    return t ? (unsigned)(t - threads) : THREADS;
}
extern int IsWindowEnabled(uintptr_t);
extern int GetWindowLongW(uintptr_t, int);
extern uintptr_t GetParent(uintptr_t);
extern int IsChild(uintptr_t, uintptr_t);
extern u32 GetWindowThreadProcessId(uintptr_t, u32 *);
EXPORT uintptr_t SendMessageW(uintptr_t, u32, uintptr_t, uintptr_t);
#include "focus.h"
void wxe_focus_activation(uintptr_t h, uintptr_t w) { focus_activation(h, w); }

// A reply may arrive before the receiving procedure has returned. Keep the
// call until neither side uses it. Both sides may exit via an FLS destructor.
static void answer(Send *s, uintptr_t result) {
    if (s->answered) return;
    s->answered = 1;
    s->result = result;
    if (s->from) news_tell(s->from);
}
static void reap(void) {
    for (Send **p = &sends; *p; ) {
        Send *s = *p;
        if (!s->from && !s->running) {
            *p = s->next;
            queue_free(s);
        } else p = &s->next;
    }
}

static void discard(u32 tid, uintptr_t hwnd) {
    for (u32 i = 0; i < count; ) {
        if (hwnd ? queue[i].data.h == hwnd : queue[i].tid == tid)
            queue_remove(i);
        else ++i;
    }
    for (Send *s = sends; s; s = s->next) {
        if (hwnd) {
            if (s->data.h == hwnd && !s->running) answer(s, 0);
        } else {
            if (s->from == tid) s->from = 0;
            if (s->to == tid) {
                s->running = 0;
                answer(s, 0);
            }
        }
    }
    reap();
    discard_user_timers(tid, hwnd);
}

extern void wxe_release_positions(u32 tid);
static void cleanup(void *value) {
    Thread *t = value;
    wxe_release_positions(t->tid);
    enter();
    discard(t->tid, 0);
    focus_states[t - threads] = (FocusState){0};
    t->tid = 0;
    leave();
}

int wxe_queue_init(void) {
    u32 tid = me();
    enter();
    if (find(tid)) { leave(); return 1; }
    Thread *t = find(0);
    if (slot == UINT32_MAX) slot = FlsAlloc(cleanup);
    if (!t || slot == UINT32_MAX || !FlsSetValue(slot, t)) {
        leave();
        return fail(8);
    }
    *t = (Thread){.tid = tid};
    leave();
    return 1;
}

void wxe_queue_destroy(uintptr_t hwnd) {
    if (!hwnd) return;
    enter();
    discard(me(), hwnd);
    leave();
}
void wxe_queue_validate(uintptr_t hwnd) {
    enter();
    for (u32 i = 0; i < count; ++i)
        if (queue[i].category == QS_PAINT && queue[i].data.h == hwnd) {
            queue_remove(i);
            break;
        }
    leave();
}
static int painted(uintptr_t hwnd) {
    for (u32 i = 0; i < count; ++i)
        if (queue[i].category == QS_PAINT && queue[i].data.h == hwnd) return 1;
    return 0;
}
static int post(u32 tid, uintptr_t h, u32 msg, uintptr_t w, uintptr_t l, u32 category) {
    enter();
    if (h) tid = raw_owner(h);
    if (!tid || !find(tid)) { leave(); return fail(h ? 1400 : 1444); }
    if (category == QS_PAINT && painted(h)) { leave(); return 1; }
    if (queue_length(tid) >= POSTED || !queue_room(1)) { leave(); return fail(1816); }
    queue[count++] = (Message){.tid = tid, .category = category,
        .data = {.h = h, .msg = msg, .w = w, .l = l, .ticks = GetTickCount()}};
    leave();
    if (tid != me()) news_tell(tid);
    return 1;
}

int wxe_queue_paint(uintptr_t hwnd) { return post(0, hwnd, WM_PAINT, 0, 0, QS_PAINT); }
EXPORT int PostMessageW(uintptr_t h, u32 msg, uintptr_t w, uintptr_t l) {
    if (!h && !ensure_queue()) return 0;
    return post(me(), h, msg, w, l, QS_POST);
}
EXPORT int PostThreadMessageW(u32 tid, u32 msg, uintptr_t w, uintptr_t l) {
    if (tid == me() && !ensure_queue()) return 0;
    return post(tid, 0, msg, w, l, QS_POST);
}
EXPORT void PostQuitMessage(int code) {
    if (!ensure_queue()) return;
    enter();
    Thread *t = find(me());
    t->quitting = 1;
    t->code = code;
    leave();
    WxePostQuit(code);
}

static int dispatch_sent(void) {
    u32 tid = me();
    enter();
    Send *s = sends;
    while (s && (s->to != tid || s->running || s->answered)) s = s->next;
    if (!s) { leave(); return 0; }
    Thread *t = find(tid);
    s->running = 1;
    s->parent = t->active;
    t->active = s;
    leave();
    uintptr_t result = wxe_dispatch(s->data.h, s->data.msg, s->data.w, s->data.l, s->ansi);
    enter();
    t->active = s->parent;
    s->running = 0;
    answer(s, result);
    reap();
    leave();
    return 1;
}

EXPORT u32 InSendMessageEx(void *unused) {
    (void)unused;
    enter();
    Thread *t = find(me());
    u32 flags = t && t->active ? (t->active->answered ? 9 : 1) : 0;
    leave();
    return flags;
}
EXPORT int InSendMessage(void) { return InSendMessageEx(NULL) != 0; }
EXPORT int ReplyMessage(uintptr_t value) {
    enter();
    Thread *t = find(me());
    int ok = t && t->active && !t->active->answered;
    if (ok) answer(t->active, value);
    leave();
    return ok;
}

static uintptr_t send_timeout(int ansi, uintptr_t h, u32 msg, uintptr_t w, uintptr_t l,
                                     u32 flags, u32 ms, uintptr_t *out) {
    if (!ensure_queue()) return 0;
    u32 from = me(), start = GetTickCount();
    enter();
    u32 to = raw_owner(h);
    if (!to || !find(to)) { leave(); return fail(1400); }
    if (from == to) {
        leave();
        uintptr_t value = wxe_dispatch(h, msg, w, l, ansi);
        if (out) *out = value;
        return 1;
    }
    Send *s = queue_alloc(sizeof(*s));
    if (!s) { leave(); return fail(8); }
    *s = (Send){.from = from, .to = to, .ansi = ansi, .data = {.h = h, .msg = msg, .w = w, .l = l}};
    Send **tail = &sends;
    while (*tail) tail = &(*tail)->next;
    *tail = s;
    leave();
    news_tell(to);
    for (;;) {
        u32 seen = news_number();
        enter();
        if (s->answered || (ms != UINT32_MAX && GetTickCount() - start >= ms)) {
            uintptr_t value = s->result;
            int ok = s->answered;
            s->from = 0;
            reap();
            leave();
            if (!ok) return fail(1460);
            if (out) *out = value;
            return 1;
        }
        leave();
        if (!(flags & 1) && dispatch_sent()) continue; // SMTO_BLOCK
        news_answer(seen, start, ms);
    }
}
EXPORT uintptr_t SendMessageTimeoutW(uintptr_t h, u32 msg, uintptr_t w, uintptr_t l,
                                     u32 flags, u32 ms, uintptr_t *out) {
    return send_timeout(0, h, msg, w, l, flags, ms, out);
}
EXPORT uintptr_t SendMessageW(uintptr_t h, u32 msg, uintptr_t w, uintptr_t l) {
    uintptr_t value = 0;
    SendMessageTimeoutW(h, msg, w, l, 0, UINT32_MAX, &value);
    return value;
}

static u32 category(u32 msg) {
    if (msg == WM_PAINT) return QS_PAINT;
    if (msg >= 0x100 && msg <= 0x109) return 1;
    if (msg == 0x200) return 2;
    if (msg >= 0x201 && msg <= 0x20e) return 4;
    return QS_POST;
}

// Reserve before consuming the kernel's nonblocking event, since other
// threads may grow or compact the shared queue while we are in the kernel.
static int poll_native(void) {
    u32 tid = me();
    enter();
    if (queue_length(tid) >= POSTED || !queue_room(1)) { leave(); return 0; }
    ++reserved;
    leave();
    WinMessage data = {0};
    int status = WxeTryMessage(&data);
    int known_size = status == 1 && data.msg == 5 && data.h &&
                     wxe_size_reported(data.h, (u32)data.w, (u32)data.l);
    enter();
    --reserved;
    if (known_size) { leave(); return 1; }
    if (status != 1 && !(status == 0 && data.msg == WM_QUIT)) { leave(); return 0; }
    if (data.msg == WM_PAINT && painted(data.h)) { leave(); return 0; }
    data.ticks = GetTickCount();
    if (data.msg >= 0x200 && data.msg <= 0x20e) {
        data.x = (int16_t)data.l;
        data.y = (int16_t)(data.l >> 16);
    }
    queue[count++] = (Message){.tid = tid, .category = category(data.msg), .data = data};
    leave();
    return 1;
}

static int take(WinMessage *out, uintptr_t h, u32 lo, u32 hi, u32 flags) {
    u32 tid = me(), mask = flags >> 16;
    enter();
    Thread *t = find(tid);
    u32 best = count, priority = 4;
    for (u32 i = 0; i < count; ++i) {
        Message *m = queue + i;
        if (m->tid != tid) continue;
        if (m->data.msg != WM_QUIT &&
            ((mask && !(mask & m->category)) ||
             (h && !filter_takes(h, m->data.h)) ||
             ((lo || hi) && (m->data.msg < lo || m->data.msg > hi)))) continue;
        u32 rank = m->category == QS_TIMER ? 3 : m->category == QS_PAINT ? 2 : 0;
        if (rank < priority) { best = i; priority = rank; }
        if (!rank) break;
    }
    WinMessage data;
    int consume_paint = 0;
    if (t->quitting && priority > 0) {
        data = (WinMessage){.msg = WM_QUIT, .w = (uintptr_t)t->code, .ticks = GetTickCount()};
        if (flags & 1) t->quitting = 0;
    } else if (best != count) {
        data = queue[best].data;
        consume_paint = (flags & 1) && queue[best].category == QS_PAINT;
        queue[best].seen = queue[best].category;
        if (flags & 1) queue_remove(best);
    } else { leave(); return 0; }
    if (flags & 1) {
        t->time = data.ticks;
        t->pos = (u32)(uint16_t)data.x | (u32)data.y << 16;
    }
    leave();
    if (consume_paint) WxeUpdateRegion(data.h, NULL, 0);
    *out = data;
    return 1;
}

static int read_message(WinMessage *out, uintptr_t h, u32 lo, u32 hi, u32 flags, int block) {
    if (!out) { fail(87); return -1; }
    if (!ensure_queue()) return -1;
    for (;;) {
        u32 seen = news_number();
        while (dispatch_sent()) {}
        if (h && h != UINTPTR_MAX && raw_owner(h) != me()) { fail(1400); return -1; }
        if (take(out, h, lo, hi, flags)) return 1;
        for (u32 n = 0; n < LIMIT && poll_native(); ++n)
            if (take(out, h, lo, hi, flags)) return 1;
        if (stage_user_timer(h, lo, hi, flags >> 16) && take(out, h, lo, hi, flags)) return 1;
        if (!block) return 0;
        news_wait(seen, 0, NULL, loop_pause());
    }
}

EXPORT int PeekMessageW(WinMessage *out, uintptr_t h, u32 lo, u32 hi, u32 flags) {
    return read_message(out, h, lo, hi, flags, 0) > 0;
}
EXPORT int GetMessageW(WinMessage *out, uintptr_t h, u32 lo, u32 hi) {
    return read_message(out, h, lo, hi, 1, 1) < 0 ? -1 : out->msg != WM_QUIT;
}
EXPORT int WaitMessage(void) {
    WinMessage data;
    return read_message(&data, 0, 0, 0, 0, 1) > 0;
}
EXPORT int TranslateMessage(const WinMessage *m) {
    if (!m) return 0;
    if (m->msg == 0x100 || m->msg == 0x104) return WxeTranslateMessage(m);
    return m->msg == 0x101 || m->msg == 0x105;
}
EXPORT uintptr_t DispatchMessageW(const WinMessage *m) {
    if (!m) return 0;
    if (m->msg == WM_TIMER && m->l) {
        typedef void (*TimerProc)(uintptr_t, u32, uintptr_t, u32);
        ((TimerProc)m->l)(m->h, WM_TIMER, m->w, GetTickCount());
        return 0;
    }
    if (!m->h || m->msg == WM_QUIT) return 0;
    return wxe_dispatch(m->h, m->msg, m->w, m->l, 0);
}

EXPORT u32 GetMessageTime(void) {
    enter();
    Thread *t = find(me());
    u32 time = t ? t->time : 0;
    leave();
    return time;
}
EXPORT u32 GetMessagePos(void) {
    enter();
    Thread *t = find(me());
    u32 pos = t ? t->pos : 0;
    leave();
    return pos;
}
EXPORT u32 GetQueueStatus(u32 flags) {
    if (!ensure_queue()) return 0;
    poll_native();
    stage_user_timer(0, 0, 0, flags);
    u32 tid = me(), present = 0, changed = 0;
    enter();
    for (u32 i = 0; i < count; ++i) {
        Message *m = queue + i;
        if (m->tid != tid) continue;
        present |= m->category;
        changed |= m->category & ~m->seen;
        m->seen |= flags;
    }
    for (Send *s = sends; s; s = s->next)
        if (s->to == tid && !s->running && !s->answered) present |= QS_SEND;
    if (find(tid)->quitting) present |= QS_POST;
    leave();
    return ((present & flags) << 16) | (changed & flags);
}

DISPATCH_IMPORT u32 WaitForMultipleObjectsEx(u32, const uintptr_t *, int, u32, int);
DISPATCH_IMPORT u32 SleepEx(u32, int);

// Observe one matching category without removing its message. A wait with
// MWMO_INPUTAVAILABLE also accepts input already observed by PeekMessage.
static int input_ready(u32 mask, int available, int observe) {
    u32 tid = me();
    enter();
    int ready = find(tid)->quitting;
    for (u32 i = 0; !ready && i < count; ++i) {
        Message *m = queue + i;
        if (m->tid != tid || !(mask & m->category & (available ? ~0u : ~m->seen))) continue;
        if (observe) m->seen |= mask & m->category;
        ready = 1;
    }
    leave();
    return ready;
}

EXPORT u32 MsgWaitForMultipleObjectsEx(u32 n, const uintptr_t *handles, u32 ms, u32 mask, u32 flags) {
    if (n >= 64 || (n && !handles) || (flags & ~7u)) { fail(87); return UINT32_MAX; }
    if (!ensure_queue()) return UINT32_MAX;
    u32 start = GetTickCount();
    int all = n && (flags & 1), sent = 0;
    for (;;) {
        u32 seen = news_number();
        if (n && !all) {
            u32 status = WaitForMultipleObjectsEx(n, handles, 0, 0, flags & 2);
            if (status != 258) return status;
        } else if ((flags & 2) && SleepEx(0, 1) == 0xc0) return 0xc0;
        if ((mask & QS_SEND) && dispatch_sent()) sent = 1;
        int ready = sent;
        if (mask && !ready) {
            poll_native();
            ready = input_ready(mask, flags & 4, !all);
            if (!ready && (mask & QS_TIMER) && stage_user_timer(0, 0, 0, mask))
                ready = input_ready(mask, flags & 4, !all);
        }
        if (!all && ready) return n;
        // Only this thread can retrieve its input. Leave it fresh until
        // the atomic wait-all succeeds, and never consume an auto-reset
        // event while the requested queue category is absent.
        if (all && (ready || !mask)) {
            u32 status = WaitForMultipleObjectsEx(n, handles, 1, 0, 0);
            if (status != 258) {
                if (!sent && mask && (status == 0 || (status >= 0x80 && status < 0x80 + n)))
                    input_ready(mask, flags & 4, 1);
                return status;
            }
        }
        // Handle waits can include user-space objects. Recheck those and
        // alertable waits frequently, using the news counter for wakeups.
        u32 pause = n || (flags & 2) ? NEWS_FOREIGN : loop_pause();
        if (ms != UINT32_MAX) {
            u32 spent = GetTickCount() - start;
            if (spent >= ms) return 258;
            if (pause > ms - spent) pause = ms - spent;
        }
        news_wait(seen, 0, NULL, pause);
    }
}
EXPORT u32 MsgWaitForMultipleObjects(u32 n, const uintptr_t *handles, int all, u32 ms, u32 mask) {
    return MsgWaitForMultipleObjectsEx(n, handles, ms, mask, !!all);
}

// The MSG structure and scalar message payloads have identical A/W layouts.
EXPORT int PeekMessageA(WinMessage *out, uintptr_t h, u32 lo, u32 hi, u32 flags) {
    return PeekMessageW(out, h, lo, hi, flags);
}
EXPORT int GetMessageA(WinMessage *out, uintptr_t h, u32 lo, u32 hi) {
    return GetMessageW(out, h, lo, hi);
}
EXPORT int PostMessageA(uintptr_t h, u32 msg, uintptr_t w, uintptr_t l) {
    return PostMessageW(h, msg, w, l);
}
EXPORT int PostThreadMessageA(u32 tid, u32 msg, uintptr_t w, uintptr_t l) {
    return PostThreadMessageW(tid, msg, w, l);
}
EXPORT uintptr_t SendMessageA(uintptr_t h, u32 msg, uintptr_t w, uintptr_t l) {
    uintptr_t value = 0;
    send_timeout(1, h, msg, w, l, 0, UINT32_MAX, &value);
    return value;
}
EXPORT uintptr_t SendMessageTimeoutA(uintptr_t h, u32 msg, uintptr_t w, uintptr_t l,
                                     u32 flags, u32 ms, uintptr_t *out) {
    return send_timeout(1, h, msg, w, l, flags, ms, out);
}
EXPORT uintptr_t DispatchMessageA(const WinMessage *m) { return DispatchMessageW(m); }

// ACCEL and MSG use the same layouts on ARM64 and x64. Keep table access
// under the queue lock and use the queue's process heap for table storage.
typedef uint8_t u8;
extern short GetKeyState(int);
#define malloc queue_alloc
#define free queue_free
#include "../win32/accelerator64.h"
#undef free
#undef malloc
