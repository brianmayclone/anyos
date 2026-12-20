// SPDX-License-Identifier: MIT
// Process-local application packets and Win64 overlapped file completions.
// File associations live on the kernel's open file description, preventing
// an unrelated handle reusing the descriptor from inheriting the key.
#include "dispatcher.h"

#ifdef _M_IX86
void *malloc(size_t);
void free(void *);
#define packet_alloc malloc
#define packet_free free
#else
DISPATCH_IMPORT u32 WxeDescriptor(uintptr_t, u32, uintptr_t);
DISPATCH_IMPORT uintptr_t GetProcessHeap(void);
DISPATCH_IMPORT void *HeapAlloc(uintptr_t, u32, size_t);
DISPATCH_IMPORT int HeapFree(uintptr_t, u32, void *);
static void *packet_alloc(size_t bytes) { return HeapAlloc(GetProcessHeap(), 0, bytes); }
static void packet_free(void *p) { HeapFree(GetProcessHeap(), 0, p); }
#endif
DISPATCH_IMPORT DispatchHandle __stdcall CreateEventW(const u32 *, int, int, const u16 *);
DISPATCH_IMPORT int __stdcall SetEvent(DispatchHandle);
DISPATCH_IMPORT int __stdcall ResetEvent(DispatchHandle);

typedef struct Packet {
    u32 bytes, error;
    uintptr_t key, overlapped;
    struct Packet *next;
} Packet;
typedef struct {
    DispatchHandle handle, ready;
    u32 waiters;
    Packet *head, *tail;
} Port;

enum { COUNT = 64 };
static Port ports[COUNT];
static u32 generation, lock;
static void enter(void) {
    while (__atomic_exchange_n(&lock, 1, __ATOMIC_ACQUIRE))
        Sleep(0);
}
static void leave(void) { __atomic_store_n(&lock, 0, __ATOMIC_RELEASE); }
static int fail(u32 e) {
    SetLastError(e);
    return 0;
}

DispatchHandle WIN(CreateIoCompletionPort, 16)
    CreateIoCompletionPort(DispatchHandle file, DispatchHandle existing, uintptr_t key, u32 concurrency) {
    (void)key;
    (void)concurrency; // This implementation does not throttle worker threads.
    if (file != UINTPTR_MAX) {
#ifdef _M_IX86
        return fail(50);
#else
        if (file >= UINT32_MAX)
            return fail(50);
        DispatchHandle h = existing ? existing : CreateIoCompletionPort(UINTPTR_MAX, 0, 0, concurrency);
        if (!h)
            return 0;
        uintptr_t binding[2] = {h, key};
        enter();
        u32 error = ports[h % COUNT].handle == h ? WxeDescriptor(file, 3, (uintptr_t)binding) : 6;
        leave();
        if (error) {
            if (!existing)
                close_port(h);
            return fail(error);
        }
        return h;
#endif
    }
    if (existing)
        return fail(87);
    DispatchHandle ready = CreateEventW(NULL, 1, 0, NULL);
    if (!ready)
        return 0;
    enter();
    for (unsigned i = 0; i < COUNT; i++) {
        DispatchHandle handle = DISPATCH_PORT | (generation++ & DISPATCH_ID_MASK);
        Port *p = &ports[handle % COUNT];
        if (p->ready)
            continue;
        *p = (Port){handle, ready, 0, NULL, NULL};
        leave();
        return handle;
    }
    leave();
    dispatch_close(ready);
    return fail(4);
}
static int post_packet(DispatchHandle h, u32 bytes, uintptr_t key, uintptr_t overlapped, u32 error) {
    Packet *packet = packet_alloc(sizeof *packet);
    if (!packet)
        return fail(8);
    *packet = (Packet){bytes, error, key, overlapped, NULL};
    Port *p = &ports[h % COUNT];
    enter();
    if (!h || p->handle != h) {
        leave();
        packet_free(packet);
        return fail(6);
    }
    if (!p->head) {
        if (!SetEvent(p->ready)) {
            leave();
            packet_free(packet);
            return 0;
        }
        p->head = packet;
    } else
        p->tail->next = packet;
    p->tail = packet;
    leave();
    return 1;
}

int WIN(PostQueuedCompletionStatus, 16)
    PostQueuedCompletionStatus(DispatchHandle h, u32 bytes, uintptr_t key, uintptr_t overlapped) {
    return post_packet(h, bytes, key, overlapped, 0);
}

#ifndef _M_IX86
#include "directory_watch.h"
#endif

// The event is held until the last waiter has observed closure, even
// when another thread reuses the same slot immediately afterwards.
int close_port(DispatchHandle h) {
    enter();
    Port *p = &ports[h % COUNT];
    if (!h || p->handle != h) {
        leave();
        return fail(6);
    }
    Packet *packet = p->head;
    p->head = p->tail = NULL;
    p->handle = 0;
    if (p->waiters)
        SetEvent(p->ready);
    else {
        dispatch_close(p->ready);
        p->ready = 0;
    }
    leave();
    while (packet) {
        Packet *next = packet->next;
        packet_free(packet);
        packet = next;
    }
    return 1;
}

int WIN(GetQueuedCompletionStatus, 20)
    GetQueuedCompletionStatus(DispatchHandle h, u32 *bytes, uintptr_t *key, uintptr_t *overlapped, u32 ms) {
    if (!overlapped || !bytes || !key)
        return fail(87);
    *overlapped = 0;
    u32 start = GetTickCount();
#ifndef _M_IX86
    poll_watches(h);
#endif
    Port *p = &ports[h % COUNT];
    enter();
    if (!h || p->handle != h) {
        leave();
        return fail(6);
    }
    while (!p->head) {
        u32 elapsed = GetTickCount() - start;
        if (ms != UINT32_MAX && elapsed >= ms) {
            leave();
            return fail(258);
        }
        p->waiters++;
        DispatchHandle event = p->ready;
        leave();
        u32 interval = ms == UINT32_MAX ? ms : ms - elapsed;
#ifndef _M_IX86
        // A watch may be registered after the consumer has gone to sleep.
        if (interval > 100)
            interval = 100;
#endif
        u32 result = dispatch_wait(event, interval);
#ifndef _M_IX86
        if (result == 258) {
            poll_watches(h);
            result = 0;
        }
#endif
        enter();
        p->waiters--;
        if (!p->handle) {
            if (!p->waiters) {
                dispatch_close(event);
                p->ready = 0;
            }
            leave();
            return fail(735); // ERROR_ABANDONED_WAIT_0
        }
        if (result) {
            leave();
            return fail(result == 258 ? 258 : 6);
        }
    }
    Packet *packet = p->head;
    p->head = packet->next;
    if (!p->head) {
        p->tail = NULL;
        ResetEvent(p->ready);
    }
    leave();
    *bytes = packet->bytes;
    *key = packet->key;
    *overlapped = packet->overlapped;
    u32 error = packet->error;
    packet_free(packet);
    return error ? fail(error) : 1;
}
