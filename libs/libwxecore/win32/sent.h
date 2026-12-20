// SPDX-License-Identifier: MIT
// SendMessage between threads is synchronous and is not a posted MSG.
// Keep pointer-sized parameters in the PE address space. A slot survives
// nested calls and is reclaimed by the sender or its queue destructor.
enum { SENT_FREE, SENT_WAITING, SENT_RUNNING, SENT_DONE };
typedef struct {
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
        else if (s->target == tid && (s->state == SENT_WAITING || s->state == SENT_RUNNING))
            finish_send(s, 0, s->sender ? SENT_DONE : SENT_FREE);
    }
}

// Dispatch in FIFO order before a filtered peek. A blocked sender pumps
// incoming calls too, so callbacks may synchronously reply to another HWND.
static int dispatch_sent(void) {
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
    uintptr_t result = valid ? control_message(m.h, m.msg, m.w, m.l, call.wide) : 0;
    enter();
    if (s->ticket == call.ticket && s->state == SENT_RUNNING)
        finish_send(s, result, call.sender ? SENT_DONE : SENT_FREE);
    leave();
    return 1;
}

static uintptr_t queue_send(WinMessage message, int wide, u32 serial, int notify) {
    if (!ensure_queue())
        return 0;
    u32 tid = me();
    enter();
    SendBinding *b = send_binding(message.h);
    if (!b || b->serial != serial) {
        leave();
        return fail(1400);
    }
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
    __atomic_add_fetch(&pending_sends, 1, __ATOMIC_RELEASE);
    // A notification belongs to the receiver even if its sender exits.
    if (notify) {
        leave();
        return 1;
    }
    for (;;) {
        if (s->state == SENT_DONE || (s->state == SENT_WAITING && b->serial != serial)) {
            uintptr_t result = s->result;
            finish_send(s, 0, SENT_FREE);
            leave();
            return result;
        }
        leave();
        if (!dispatch_sent())
            Sleep(1);
        enter();
    }
}

static uintptr_t send_to_owner(WinMessage message, int wide, u32 serial) {
    return queue_send(message, wide, serial, 0);
}
