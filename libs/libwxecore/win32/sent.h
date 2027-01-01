// SPDX-License-Identifier: MIT
// SendMessage between threads is synchronous and is not a posted MSG.
// Keep pointer-sized parameters in the PE address space. A slot survives
// nested calls and is reclaimed by the sender or its queue destructor.
enum { SENT_FREE, SENT_WAITING, SENT_RUNNING, SENT_DONE };
enum SendOperation { SEND_MESSAGE, SEND_INVALIDATE, SEND_UPDATE };
typedef struct {
    enum SendOperation operation;
    int rect[4];
    WinMessage message;
    uint64_t ticket;
    uintptr_t result;
    u32 sender, target, serial, state;
    int wide, reported;
} Sent;
static Sent sends[THREADS];
static uint64_t next_ticket;
static u32 pending_sends;
static uintptr_t control_message(uintptr_t, u32, uintptr_t, uintptr_t, int);

// Called with the queue lock held, including during thread teardown.
static void finish_send(Sent *s, uintptr_t result, u32 state) {
    if (s->state == SENT_WAITING)
        __atomic_sub_fetch(&pending_sends, 1, __ATOMIC_RELAXED);
    s->state = state;
    s->result = result;
}
static void release_sends(u32 tid) {
    for (unsigned i = 0; i < THREADS; ++i) {
        Sent *s = sends + i;
        if (s->sender == tid)
            finish_send(s, 0, SENT_FREE);
        else if (s->target == tid && (s->state == SENT_WAITING || s->state == SENT_RUNNING)) {
            finish_send(s, 0, s->sender ? SENT_DONE : SENT_FREE);
            if (s->sender) news_tell(s->sender);
        }
    }
}

// Dispatch in FIFO order before a filtered peek. A blocked sender pumps
// incoming calls too, so callbacks may synchronously reply to another HWND.
static int dispatch_sent(void) {
    if (peer_dispatch()) return 1;
    if (!__atomic_load_n(&pending_sends, __ATOMIC_ACQUIRE))
        return 0;
    u32 tid = me();
    enter();
    Sent *s = NULL;
    for (unsigned i = 0; i < THREADS; ++i) {
        Sent *candidate = sends + i;
        if (candidate->state == SENT_WAITING && candidate->target == tid &&
            (!s || candidate->ticket < s->ticket))
            s = candidate;
    }
    if (!s) {
        leave();
        return 0;
    }
    Sent call = *s;
    SendBinding *b = send_binding(call.message.h);
    int valid = b && b->serial == call.serial && b->tid == tid;
    finish_send(s, 0, SENT_RUNNING);
    leave();
    WinMessage m = call.message;
    uintptr_t result = 0;
    const int slot = peer_slot();
    PeerMail *outer = slot < 0 ? NULL : peer_current[slot];
    if (slot >= 0) peer_current[slot] = NULL;
    if (valid) {
#ifdef _M_IX86
        if (call.operation == SEND_INVALIDATE)
            result = InvalidateRect(m.h, m.l ? call.rect : NULL, m.w);
        else if (call.operation == SEND_UPDATE)
            result = UpdateWindow(m.h);
        else
#endif
            result = control_message(m.h, m.msg, m.w, m.l, call.wide);
    }
    if (slot >= 0) peer_current[slot] = outer;
    u32 waiting = 0;
    enter();
    if (s->ticket == call.ticket && s->state == SENT_RUNNING) {
        waiting = s->sender; // zero after a timeout
        finish_send(s, result, waiting ? SENT_DONE : SENT_FREE);
    }
    leave();
    if (waiting) news_tell(waiting);
    return 1;
}

// A bounded call clears *done when the receiver has not replied after ms.
static uintptr_t queue_bounded(WinMessage message, int wide, u32 serial, int notify,
                               enum SendOperation operation, u32 ms, int *done) {
    u32 start = done ? GetTickCount() : 0;
    // Invalidation may outlive its caller. Copy the rectangle before locking.
    int rect[4] = {0};
    if (operation == SEND_INVALIDATE && message.l) {
        __builtin_memcpy(rect, (const void *)message.l, sizeof(rect));
        message.l = 1;
    }
    if (!ensure_queue())
        return 0;
    u32 tid = me();
    enter();
    SendBinding *b = send_binding(message.h);
    if (!b || b->serial != serial) {
        leave();
        return fail(1400);
    }
#ifdef _M_IX86
    // Merge consecutive invalidations without crossing a synchronous call.
    if (operation == SEND_INVALIDATE) {
        Sent *last = NULL;
        for (unsigned i = 0; i < THREADS; ++i) {
            Sent *item = sends + i;
            if (item->state == SENT_WAITING && item->target == b->tid &&
                (!last || item->ticket > last->ticket))
                last = item;
        }
        if (last && last->operation == SEND_INVALIDATE && last->serial == serial &&
            last->message.h == message.h && (!message.l || !last->message.l ||
            !__builtin_memcmp(last->rect, rect, sizeof(rect)))) {
            last->message.w |= message.w;
            last->message.l &= message.l;
            leave();
            return 1;
        }
    }
#endif
    Sent *s = NULL;
    for (unsigned i = 0; i < THREADS; ++i)
        if (sends[i].state == SENT_FREE) {
            s = sends + i;
            break;
        }
    if (!s) {
        leave();
        return fail(1816);
    }
    *s = (Sent){.message = message, .ticket = ++next_ticket, .sender = notify ? 0 : tid,
                .target = b->tid, .serial = serial, .state = SENT_WAITING, .wide = wide};
    s->operation = operation;
    __builtin_memcpy(s->rect, rect, sizeof(rect));
    __atomic_add_fetch(&pending_sends, 1, __ATOMIC_RELEASE);
    u32 receiver = b->tid;
    leave();
    news_tell(receiver);
    // A notification belongs to the receiver even if its sender exits.
    if (notify)
        return 1;
    for (;;) {
        u32 seen = news_number();
        enter();
        if (s->state == SENT_DONE || (s->state == SENT_WAITING && b->serial != serial)) {
            uintptr_t result = s->result;
            finish_send(s, 0, SENT_FREE);
            leave();
            return result;
        }
        if (done && ms != UINT32_MAX && GetTickCount() - start >= ms) {
            // A running receiver reclaims the slot itself, like a notification.
            if (s->state == SENT_WAITING) finish_send(s, 0, SENT_FREE);
            else s->sender = 0;
            *done = 0;
            leave();
            return fail(1460); // ERROR_TIMEOUT
        }
        leave();
        peer_look();
        if (!dispatch_sent())
            news_answer(seen, start, done ? ms : UINT32_MAX);
    }
}
static uintptr_t queue_operation(WinMessage message, int wide, u32 serial, int notify,
                                 enum SendOperation operation) {
    return queue_bounded(message, wide, serial, notify, operation, UINT32_MAX, NULL);
}

static uintptr_t queue_send(WinMessage message, int wide, u32 serial, int notify) {
    return queue_operation(message, wide, serial, notify, SEND_MESSAGE);
}

static uintptr_t send_to_owner(WinMessage message, int wide, u32 serial) {
    return queue_send(message, wide, serial, 0);
}

#ifdef _M_X64
static uintptr_t message_timeout(WinMessage m, int wide, u32 flags, u32 ms, uintptr_t *out) {
    int done = 1;
    uintptr_t result;
    (void)flags; // Hung receivers are only recognised by the timeout.
    enter();
    SendBinding *b = m.h ? send_binding(m.h) : NULL;
    u32 tid = b ? b->tid : 0, serial = b ? b->serial : 0;
    int local = tid || (m.h && raw_owner(m.h));
    leave();
    PeerInfo peer;
    if (!local && peer_info(m.h, &peer)) {
        result = peer_send(m, wide, 0, ms, &done);
        if (out) *out = done ? result : 0;
        return done;
    }
    if (!tid && !IsWindow(m.h)) return fail(1400);
    if (tid && tid != me()) result = queue_bounded(m, wide, serial, 0, SEND_MESSAGE, ms, &done);
    else result = control_message(m.h, m.msg, m.w, m.l, wide);
    if (out) *out = done ? result : 0;
    return done;
}
typedef struct { WinMessage m; int wide; u32 flags, ms; } TimedCall;
static int timed_window(uintptr_t h, intptr_t data) {
    TimedCall call = *(const TimedCall *)data;
    call.m.h = h;
    message_timeout(call.m, call.wide, call.flags, call.ms, NULL);
    return 1;
}
static uintptr_t send_timeout(WinMessage m, int wide, u32 flags, u32 ms, uintptr_t *out) {
    if (m.h != 0xffff) return message_timeout(m, wide, flags, ms, out);
    TimedCall call = {m, wide, flags, ms}; // HWND_BROADCAST applies the limit per window
    if (out) *out = 0;
    return EnumWindows(timed_window, (intptr_t)&call);
}
uintptr_t WIN(SendMessageTimeoutW, 28) SendMessageTimeoutW(uintptr_t h, u32 msg, uintptr_t w, uintptr_t l,
                                                           u32 flags, u32 ms, uintptr_t *out) {
    return send_timeout((WinMessage){.h = h, .msg = msg, .w = w, .l = l}, 1, flags, ms, out);
}
uintptr_t WIN(SendMessageTimeoutA, 28) SendMessageTimeoutA(uintptr_t h, u32 msg, uintptr_t w, uintptr_t l,
                                                           u32 flags, u32 ms, uintptr_t *out) {
    return send_timeout((WinMessage){.h = h, .msg = msg, .w = w, .l = l}, 0, flags, ms, out);
}

#endif
// ISMEX_SEND, ISMEX_NOTIFY and ISMEX_REPLIED for the innermost call.
u32 WIN(InSendMessageEx, 4) InSendMessageEx(void *reserved) {
    (void)reserved;
    u32 tid = me(), result = 0;
    uint64_t ticket = 0;
    enter();
    for (unsigned i = 0; i < THREADS; ++i) {
        Sent *s = sends + i;
        if (s->target == tid && s->state == SENT_RUNNING && s->ticket >= ticket) {
            ticket = s->ticket;
            result = s->sender ? 1 : 2;
        }
    }
    for (unsigned i = 0; !result && i < THREADS; ++i)
        if (threads[i] == tid && peer_calls[i]) result = 1;
    leave();
    return result;
}
int WIN(InSendMessage, 0) InSendMessage(void) { return InSendMessageEx(NULL) != 0; }
// Releases the sender of the innermost message this thread is handling.
int WIN(ReplyMessage, 4) ReplyMessage(uintptr_t result) {
    const int peer = peer_reply(result);
    if (peer >= 0) return peer; // a sender further out keeps waiting
    enter();
    Sent *s = NULL;
    for (unsigned i = 0; i < THREADS; ++i)
        if (sends[i].state == SENT_RUNNING && sends[i].target == me() && (!s || sends[i].ticket > s->ticket)) s = sends + i;
    int waiting = s && s->sender;
    if (waiting) finish_send(s, result, SENT_DONE);
    leave();
    return waiting;
}
