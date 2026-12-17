// SPDX-License-Identifier: MIT
// Application-posted messages stay in process. WXE's single-reader
// surface queue is drained only by its owner. No user pointer crosses
// the kernel boundary when another thread posts a message.
#include "dispatcher.h"

enum { THREADS = 128, WINDOWS = 128, LIMIT = 512 };
typedef struct {
    uintptr_t h;
    u32 msg;
    uintptr_t w, l;
    u32 ticks;
    int x, y;
#ifdef _M_X64
    u32 reserved;
#endif
} WinMessage;
_Static_assert(sizeof(WinMessage) == (sizeof(uintptr_t) == 8 ? 48 : 28), "MSG ABI");
typedef struct {
    u32 tid, category, seen;
    WinMessage data;
} Message;
static u32 threads[THREADS], count, lock, reserved;
static Message queue[LIMIT];
#ifdef _M_IX86
typedef struct {
    u32 h, tid;
} Owner;
static Owner owners[WINDOWS];
static u32 me(void) { return DWORD(teb() + 0x24); }
#else
DISPATCH_IMPORT u32 WxeWindowOwner(uintptr_t);
DISPATCH_IMPORT int WxeTryMessage(uint64_t *);
DISPATCH_IMPORT void WxePostQuit(int);
DISPATCH_IMPORT u32 GetCurrentThreadId(void);
DISPATCH_IMPORT u32 GetCurrentProcessId(void);
DISPATCH_IMPORT u32 FlsAlloc(void (*)(void *));
DISPATCH_IMPORT int FlsSetValue(u32, void *);
static u32 me(void) { return GetCurrentThreadId(); }
// PE32 cleans up at thread exit in its bootstrap. Win64 uses the same
// FLS destructor path as its COM apartments.
static u32 slot = UINT32_MAX;
static void release_queue(void *);
#endif
static void enter(void) {
    while (__atomic_exchange_n(&lock, 1, __ATOMIC_ACQUIRE))
        Sleep(0);
}
static void leave(void) { __atomic_store_n(&lock, 0, __ATOMIC_RELEASE); }
static int fail(u32 e) {
    SetLastError(e);
    return 0;
}
static int ensure_queue(void) {
    u32 tid = me();
    enter();
    int free_slot = -1;
    for (int i = 0; i < THREADS; i++) {
        if (threads[i] == tid) {
            leave();
            return 1;
        }
        if (!threads[i])
            free_slot = i;
    }
#ifndef _M_IX86
    if (free_slot >= 0) {
        if (slot == UINT32_MAX)
            slot = FlsAlloc(release_queue);
        if (slot == UINT32_MAX || !FlsSetValue(slot, (void *)(uintptr_t)tid)) {
            leave();
            return fail(8);
        }
    }
#endif
    if (free_slot >= 0)
        threads[free_slot] = tid;
    leave();
    return free_slot >= 0 ? 1 : fail(8);
}
#ifdef _M_IX86
int bind_window(u32 h) {
    if (!ensure_queue())
        return 0;
    enter();
    for (unsigned i = 0; i < WINDOWS; i++)
        if (!owners[i].h) {
            owners[i] = (Owner){h, me()};
            leave();
            return 1;
        }
    leave();
    return fail(8);
}
#endif
static void discard(u32 tid, uintptr_t h) {
    u32 keep = 0;
    for (u32 i = 0; i < count; i++)
        if (queue[i].tid != tid || (h && queue[i].data.h != h))
            queue[keep++] = queue[i];
    count = keep;
}
#ifdef _M_IX86
void unbind_window(u32 h) {
    enter();
    for (unsigned i = 0; i < WINDOWS; i++)
        if (owners[i].h == h && owners[i].tid == me())
            owners[i] = (Owner){0};
    discard(me(), h);
    leave();
}
void release_queue(void) {
    u32 tid = me();
    enter();
    for (unsigned i = 0; i < WINDOWS; i++)
        if (owners[i].tid == tid)
            owners[i] = (Owner){0};
#else
static void release_queue(void *token) {
    u32 tid = (u32)(uintptr_t)token;
    enter();
#endif
    for (unsigned i = 0; i < THREADS; i++)
        if (threads[i] == tid)
            threads[i] = 0;
    discard(tid, 0);
    leave();
}
u32 WIN(GetWindowThreadProcessId, 8) GetWindowThreadProcessId(uintptr_t h, u32 *pid) {
    if (!h)
        return fail(1400);
#ifdef _M_IX86
    enter();
    u32 tid = 0;
    for (unsigned i = 0; i < WINDOWS; i++)
        if (owners[i].h == h) {
            tid = owners[i].tid;
            break;
        }
    leave();
#else
    u32 tid = WxeWindowOwner(h);
#endif
    if (!tid)
        return fail(1400);
    if (pid)
#ifdef _M_IX86
        *pid = DWORD(teb() + 0x20);
#else
        *pid = GetCurrentProcessId();
#endif
    return tid;
}
static int enqueue(u32 tid, uintptr_t h, u32 msg, uintptr_t w, uintptr_t l, u32 category) {
    u32 ticks = GetTickCount();
    enter();
    unsigned i = 0;
    while (i < THREADS && threads[i] != tid)
        i++;
    if (i == THREADS || !tid) {
        leave();
        return fail(1444);
    }
    if (count + reserved == LIMIT) {
        leave();
        return fail(1816);
    }
    queue[count++] = (Message){.tid = tid, .category = category,
                               .data = {.h = h, .msg = msg, .w = w, .l = l, .ticks = ticks}};
    leave();
    return 1;
}
int WIN(PostMessageW, 16) PostMessageW(uintptr_t h, u32 msg, uintptr_t w, uintptr_t l) {
    if (!ensure_queue())
        return 0;
    u32 tid = h ? GetWindowThreadProcessId(h, NULL) : me();
    return tid && enqueue(tid, h, msg, w, l, 0x108);
}
int WIN(PostMessageA, 16) PostMessageA(uintptr_t h, u32 msg, uintptr_t w, uintptr_t l) { return PostMessageW(h, msg, w, l); }
int WIN(PostThreadMessageW, 16) PostThreadMessageW(u32 tid, u32 msg, uintptr_t w, uintptr_t l) {
    return enqueue(tid, 0, msg, w, l, 0x108);
}
int WIN(PostThreadMessageA, 16) PostThreadMessageA(u32 tid, u32 msg, uintptr_t w, uintptr_t l) {
    return PostThreadMessageW(tid, msg, w, l);
}
void WIN(PostQuitMessage, 4) PostQuitMessage(int code) {
    if (ensure_queue() && enqueue(me(), 0, 0x12, code, 0, 0x108)) {
#ifndef _M_IX86
        WxePostQuit(code); // Preserve native surface shutdown.
#endif
    }
}

// Stage one native event. Peek without removal and filtered waits must
// preserve the event until it matches an actual dequeue.
static void poll_native(void) {
    enter();
    if (count + reserved == LIMIT) {
        leave();
        return;
    }
    // Reserve capacity across the native dequeue. A simultaneous post
    // must not displace a key or button event already removed from anyUI.
    ++reserved;
    leave();
    uint64_t event[6];
#ifdef _M_IX86
    int status = wxe_call(0x14c, U(event), 0, 0, 0);
#else
    int status = WxeTryMessage(event);
#endif
    enter();
    --reserved;
    if (status < 0 || status == 2) {
        leave();
        return;
    }
    u32 msg = event[1];
    u32 category = msg == 15                      ? 32
                   : msg == 0x113                 ? 16
                   : msg >= 0x100 && msg <= 0x109 ? 1
                   : msg == 0x200                 ? 2
                   : msg > 0x200 && msg <= 0x20e  ? 4
                                                  : 0x108;
    queue[count++] = (Message){.tid = me(), .category = category,
                               .data = {.h = event[0], .msg = msg, .w = event[2], .l = event[3],
                                        .ticks = GetTickCount()}};
    leave();
}
static int find(WinMessage *out, uintptr_t h, u32 low, u32 high, u32 flags, u32 mask, int waiting) {
    u32 tid = me();
    enter();
    for (u32 i = 0; i < count; i++) {
        Message *m = queue + i;
        if (m->tid != tid)
            continue;
        if (waiting) {
            if (!(mask & m->category) || (m->seen && !(flags & 4)))
                continue;
            m->seen = 1;
            leave();
            return 1;
        }
        if (m->data.msg != 0x12) {
            if (h && m->data.h != (h == UINTPTR_MAX ? 0 : h))
                continue;
            if ((low || high) && (m->data.msg < low || m->data.msg > high))
                continue;
            if (mask && !(m->category & mask))
                continue;
        }
        *out = m->data;
        m->seen = 1;
        if (flags & 1) {
            --count;
            for (u32 j = i; j < count; j++)
                queue[j] = queue[j + 1];
        }
        leave();
        return 1;
    }
    leave();
    return 0;
}
int WIN(PeekMessageW, 20) PeekMessageW(WinMessage *out, uintptr_t h, u32 low, u32 high, u32 flags) {
    if (!out)
        return fail(87);
    if (!ensure_queue())
        return 0;
    if (find(out, h, low, high, flags, flags >> 16, 0))
        return 1;
    poll_native();
    return find(out, h, low, high, flags, flags >> 16, 0);
}
int WIN(PeekMessageA, 20) PeekMessageA(WinMessage *out, uintptr_t h, u32 low, u32 high, u32 flags) {
    return PeekMessageW(out, h, low, high, flags);
}
int WIN(GetMessageW, 16) GetMessageW(WinMessage *out, uintptr_t h, u32 low, u32 high) {
    if (!out || (h && h != UINTPTR_MAX && GetWindowThreadProcessId(h, NULL) != me())) {
        SetLastError(!out ? 87 : 1400);
        return -1;
    }
    if (!ensure_queue())
        return -1;
    while (!PeekMessageW(out, h, low, high, 1))
        Sleep(1);
    return out->msg != 0x12;
}
extern u32 __stdcall WaitForMultipleObjectsEx(u32, const uintptr_t *, int, u32, int);
u32 WIN(MsgWaitForMultipleObjectsEx, 20)
    MsgWaitForMultipleObjectsEx(u32 n, const uintptr_t *handles, u32 ms, u32 mask, u32 flags) {
    if (n >= 64 || (n && !handles) || (flags & ~7u)) {
        fail(87);
        return UINT32_MAX;
    }
    if ((n && (flags & 1)) || (flags & 2)) {
        fail(50);
        return UINT32_MAX;
    }
    if (!ensure_queue())
        return UINT32_MAX;
    u32 start = GetTickCount();
    for (;;) {
        if (n) {
            u32 status = WaitForMultipleObjectsEx(n, handles, 0, 0, flags & 2);
            if (status != 258)
                return status;
        }
        if (mask) {
            poll_native();
            if (find(NULL, 0, 0, 0, flags, mask, 1))
                return n;
        }
        if (ms != UINT32_MAX && GetTickCount() - start >= ms)
            return 258;
        Sleep(1);
    }
}
u32 WIN(MsgWaitForMultipleObjects, 20)
    MsgWaitForMultipleObjects(u32 n, const uintptr_t *handles, int all, u32 ms, u32 mask) {
    return MsgWaitForMultipleObjectsEx(n, handles, ms, mask, !!all);
}
