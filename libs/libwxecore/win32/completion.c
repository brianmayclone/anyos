// SPDX-License-Identifier: MIT
// Process-local Win32 completion ports for application-posted packets.
// WXE only exposes synchronous files here. A file association therefore
// fails explicitly until overlapped transfers can report their completion.
#include "runtime.h"

void *malloc(size_t);
void free(void *);
u32 __stdcall CreateEventW(const u32 *, int, int, const u16 *);
int __stdcall SetEvent(u32);
int __stdcall ResetEvent(u32);
u32 __stdcall WaitForSingleObject(u32, u32);
int __stdcall CloseHandle(u32);

typedef struct Packet {
    u32 bytes, key, overlapped;
    struct Packet *next;
} Packet;
typedef struct {
    u32 handle, ready, waiters;
    Packet *head, *tail;
} Port;

enum { BASE = 0x53000000, COUNT = 64 };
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

u32 WIN(CreateIoCompletionPort, 16) CreateIoCompletionPort(u32 file, u32 existing, u32 key, u32 concurrency) {
    (void)key;
    (void)concurrency; // This implementation does not throttle worker threads.
    if (file != UINT32_MAX)
        return fail(50);
    if (existing)
        return fail(87);
    u32 ready = CreateEventW(NULL, 1, 0, NULL);
    if (!ready)
        return 0;
    enter();
    for (unsigned i = 0; i < COUNT; i++) {
        u32 handle = BASE + (generation++ & 0xffffff);
        Port *p = &ports[handle % COUNT];
        if (p->ready)
            continue;
        *p = (Port){handle, ready, 0, NULL, NULL};
        leave();
        return handle;
    }
    leave();
    CloseHandle(ready);
    return fail(4);
}
int WIN(PostQueuedCompletionStatus, 16)
    PostQueuedCompletionStatus(u32 h, u32 bytes, u32 key, u32 overlapped) {
    Packet *packet = malloc(sizeof *packet);
    if (!packet)
        return fail(8);
    *packet = (Packet){bytes, key, overlapped, NULL};
    Port *p = &ports[h % COUNT];
    enter();
    if (!h || p->handle != h) {
        leave();
        free(packet);
        return fail(6);
    }
    if (!p->head) {
        if (!SetEvent(p->ready)) {
            leave();
            free(packet);
            return 0;
        }
        p->head = packet;
    } else
        p->tail->next = packet;
    p->tail = packet;
    leave();
    return 1;
}

// The event is held until the last waiter has observed closure, even
// when another thread reuses the same slot immediately afterwards.
int close_port(u32 h) {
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
        CloseHandle(p->ready);
        p->ready = 0;
    }
    leave();
    while (packet) {
        Packet *next = packet->next;
        free(packet);
        packet = next;
    }
    return 1;
}

int WIN(GetQueuedCompletionStatus, 20)
    GetQueuedCompletionStatus(u32 h, u32 *bytes, u32 *key, u32 *overlapped, u32 ms) {
    if (!overlapped || !bytes || !key)
        return fail(87);
    *overlapped = 0;
    u32 start = GetTickCount();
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
        u32 event = p->ready;
        leave();
        u32 result = WaitForSingleObject(event, ms == UINT32_MAX ? ms : ms - elapsed);
        enter();
        p->waiters--;
        if (!p->handle) {
            if (!p->waiters) {
                CloseHandle(event);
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
    free(packet);
    return 1;
}
