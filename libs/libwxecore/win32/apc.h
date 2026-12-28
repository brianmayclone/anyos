// SPDX-License-Identifier: MIT
// User APCs of this process for PE32 and PE32+. A routine runs in the next
// alertable wait of its thread. The including file declares the imports and
// fail(), and names an event or thread handle ApcHandle.
#pragma once
uint32_t wxe_apc_thread(uintptr_t handle);
void wxe_tell(uint32_t thread); // messages.c
static uint32_t lock;
static void enter(void) {
    while (__atomic_exchange_n(&lock, 1, __ATOMIC_ACQUIRE)) Sleep(0);
}
static void leave(void) { __atomic_store_n(&lock, 0, __ATOMIC_RELEASE); }

// ---- User APCs of this process, in the order of their arrival.
typedef struct Apc {
    struct Apc *next;
    uint32_t thread;
    void *proc;
    uintptr_t args[3];
    int io;
} Apc;
static Apc *first, **last = &first;
static uint32_t queued;

static int queue_apc(uint32_t thread, void *proc, int io, uintptr_t a, uintptr_t b, uintptr_t c) {
    Apc *apc = HeapAlloc(GetProcessHeap(), 0, sizeof *apc);
    if (!apc) return fail(8);
    *apc = (Apc){NULL, thread, proc, {a, b, c}, io};
    enter();
    *last = apc;
    last = &apc->next;
    __atomic_add_fetch(&queued, 1, __ATOMIC_RELEASE);
    leave();
    return 1;
}
// Run what is due for the calling thread. Routines run outside the lock and
// may queue further ones, which belong to the same alertable wait.
int wxe_run_apcs(void) {
    int ran = 0;
    if (!__atomic_load_n(&queued, __ATOMIC_ACQUIRE)) return 0;
    uint32_t me = GetCurrentThreadId();
    for (;;) {
        enter();
        Apc **link = &first;
        while (*link && (*link)->thread != me) link = &(*link)->next;
        Apc *apc = *link;
        if (apc) {
            if (!(*link = apc->next)) last = link;
            __atomic_sub_fetch(&queued, 1, __ATOMIC_RELEASE);
        }
        leave();
        if (!apc) return ran;
        Apc copy = *apc;
        HeapFree(GetProcessHeap(), 0, apc);
        if (copy.io) ((void (__stdcall *)(uint32_t, uint32_t, void *))copy.proc)((uint32_t)copy.args[0], (uint32_t)copy.args[1],
                                                                                      (void *)copy.args[2]);
        else ((void (__stdcall *)(uintptr_t))copy.proc)(copy.args[0]);
        ran = 1;
    }
}
// Threads that sleep until a routine arrives, each with its own event.
typedef struct Sleeper {
    struct Sleeper *next;
    uint32_t thread;
    ApcHandle event;
} Sleeper;
static Sleeper *sleepers;

// Sleep until a routine for this thread is due or the time is over.
uint32_t wxe_alertable_sleep(uint32_t ms) {
    Sleeper me = {NULL, GetCurrentThreadId(), CreateEventW(NULL, 0, 0, NULL)};
    if (!me.event) return 0;
    enter();
    me.next = sleepers;
    sleepers = &me;
    leave();
    // A routine queued before this point is still found by the first look.
    int ran = wxe_run_apcs();
    // The wake for a routine that has already run may arrive in the next sleep.
    // It must not end that one.
    for (uint32_t begin = GetTickCount(), past = 0; !ran && past <= ms; past = GetTickCount() - begin) {
        if (WaitForSingleObject(me.event, ms == UINT32_MAX ? ms : ms - past)) break;
        ran = wxe_run_apcs();
    }
    enter();
    Sleeper **link = &sleepers;
    while (*link != &me) link = &(*link)->next;
    *link = me.next;
    leave();
    CloseHandle(me.event);
    return ran ? 0xc0 : 0; // WAIT_IO_COMPLETION
}
// The thread runs the routine in its next alertable wait. What a thread has
// not run when it ends is dropped with it.
void wxe_drop_apcs(void) {
    if (!__atomic_load_n(&queued, __ATOMIC_ACQUIRE)) return;
    uint32_t me = GetCurrentThreadId();
    enter();
    for (Apc **link = &first; *link;) {
        Apc *apc = *link;
        if (apc->thread != me) {
            link = &apc->next;
            continue;
        }
        if (!(*link = apc->next)) last = link;
        __atomic_sub_fetch(&queued, 1, __ATOMIC_RELEASE);
        HeapFree(GetProcessHeap(), 0, apc);
    }
    leave();
}
static void wake(uint32_t thread) {
    enter();
    for (Sleeper *s = sleepers; s; s = s->next)
        if (s->thread == thread) SetEvent(s->event);
    leave();
    wxe_tell(thread); // it may wait for messages as well
}
// The routine of a transfer that ended while its thread went on.
int wxe_queue_transfer(uint32_t thread, void *routine, uint32_t error, uint32_t bytes, void *ov) {
    if (!queue_apc(thread, routine, 1, error, bytes, (uintptr_t)ov)) return 0;
    wake(thread);
    return 1;
}
uint32_t WIN(QueueUserAPC, 12) QueueUserAPC(void *proc, ApcHandle thread, uintptr_t data) {
    if (!proc) return fail(87);
    uint32_t id = wxe_apc_thread(thread);
    if (!id) return 0;
    if (!queue_apc(id, proc, 0, data, 0, 0)) return 0;
    wake(id);
    return 1;
}
// A special APC interrupts a thread that does not wait. That does not exist
// here, and programs fall back to normal ones.
int WIN(QueueUserAPC2, 16) QueueUserAPC2(void *proc, ApcHandle thread, uintptr_t data, uint32_t flags) {
    if (flags) return fail(flags & ~0x10001u ? 87 : 50);
    return QueueUserAPC(proc, thread, data) != 0;
}
