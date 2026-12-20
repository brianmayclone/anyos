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
DISPATCH_IMPORT uintptr_t GetModuleHandleW(const u16 *);
DISPATCH_IMPORT void *GetProcAddress(uintptr_t, const char *);
typedef u32 (*BindSocket)(uintptr_t, uintptr_t, uintptr_t);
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

#ifndef _M_IX86
static void *socket_provider(const char *entry) {
    uintptr_t module = GetModuleHandleW((const u16 *)L"ws2_32.dll");
    return module ? GetProcAddress(module, entry) : NULL;
}

#include "nt_status.h"
#include "keyed_event.h"
#include "address_wait.h"
static int post_packet(DispatchHandle, u32, uintptr_t, uintptr_t, u32);
#include "afd.h"

int WIN(SetFileCompletionNotificationModes, 8)
    SetFileCompletionNotificationModes(DispatchHandle file, uint8_t modes) {
    if (modes & ~3u) return fail(87);
    if ((file & ~DISPATCH_ID_MASK) == DISPATCH_AFD) return afd_modes(file, modes);
    if ((file >> 24) != 0x4e) return fail(50);
    typedef u32 (*SetModes)(uintptr_t, u32);
    SetModes set = (SetModes)socket_provider("WxeSocketCompletionModes");
    u32 error = set ? set(file, modes) : 6;
    return error ? fail(error) : 1;
}
#endif

DispatchHandle WIN(CreateIoCompletionPort, 16)
    CreateIoCompletionPort(DispatchHandle file, DispatchHandle existing, uintptr_t key, u32 concurrency) {
    (void)key;
    (void)concurrency; // This implementation does not throttle worker threads.
    if (file != UINTPTR_MAX) {
#ifdef _M_IX86
        return fail(50);
#else
        if ((file & ~DISPATCH_ID_MASK) == DISPATCH_AFD) {
            DispatchHandle h = existing ? existing : CreateIoCompletionPort(UINTPTR_MAX, 0, 0, concurrency);
            if (!h) return 0;
            if (afd_bind(file, h, key)) return h;
            if (!existing) close_port(h);
            return fail(6);
        }
        if (file >= UINT32_MAX)
            return fail(50);
        DispatchHandle h = existing ? existing : CreateIoCompletionPort(UINTPTR_MAX, 0, 0, concurrency);
        if (!h)
            return 0;
        uintptr_t binding[2] = {h, key};
        // Resolve the Winsock provider only for its tagged sockets. Other
        // dispatcher users need not load WS2_32 or create any endpoints.
        int socket = (file >> 24) == 0x4e;
        BindSocket bind = socket ? (BindSocket)socket_provider("WxeBindCompletionPort") : NULL;
        enter();
        u32 error = 6;
        if (ports[h % COUNT].handle == h) {
            if (bind) error = bind(file, h, key);
            else if (!socket) error = WxeDescriptor(file, 3, (uintptr_t)binding);
        }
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
__declspec(dllexport) int WxeCancelledSocket(DispatchHandle port, uintptr_t key, uintptr_t ov) {
    return post_packet(port, 0, key, ov, 995);
}
#include "directory_watch.h"
int valid_job_port(DispatchHandle h) {
    enter();
    int valid = h && ports[h % COUNT].handle == h;
    leave();
    return valid;
}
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
#ifndef _M_IX86
    afd_close_port(h);
#endif
    while (packet) {
        Packet *next = packet->next;
        packet_free(packet);
        packet = next;
    }
    return 1;
}

// Detach one FIFO batch under the port lock. Packet payloads and caller
// buffers are processed after unlocking, independently of port lifetime.
static int dequeue(DispatchHandle h, u32 ms, u32 limit, Packet **batch) {
    u32 start = GetTickCount();
#ifndef _M_IX86
    int afd = poll_afd(h);
    poll_watches(h);
    poll_jobs(h);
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
        if (afd && interval > 10) interval = 10;
        if (interval > 100)
            interval = 100;
#endif
        u32 result = dispatch_wait(event, interval);
#ifndef _M_IX86
        if (result == 258) {
            afd = poll_afd(h);
            poll_watches(h);
            poll_jobs(h);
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
    *batch = p->head;
    Packet *last = p->head;
    while (--limit && last->next)
        last = last->next;
    p->head = last->next;
    last->next = NULL;
    if (!p->head) {
        p->tail = NULL;
        ResetEvent(p->ready);
    }
    leave();
    return 1;
}

int WIN(GetQueuedCompletionStatus, 20)
    GetQueuedCompletionStatus(DispatchHandle h, u32 *bytes, uintptr_t *key, uintptr_t *overlapped, u32 ms) {
    if (!overlapped || !bytes || !key)
        return fail(87);
    *overlapped = 0;
    Packet *packet;
    if (!dequeue(h, ms, 1, &packet))
        return 0;
    *bytes = packet->bytes;
    *key = packet->key;
    *overlapped = packet->overlapped;
    u32 error = packet->error;
    packet_free(packet);
    return error ? fail(error) : 1;
}

#ifndef _M_IX86
typedef struct {
    uintptr_t key, overlapped, internal;
    u32 bytes;
} CompletionEntry;
_Static_assert(sizeof(CompletionEntry) == 32, "Win64 OVERLAPPED_ENTRY");

int WIN(GetQueuedCompletionStatusEx, 24)
    GetQueuedCompletionStatusEx(DispatchHandle h, CompletionEntry *entries, u32 capacity,
                                u32 *removed, u32 ms, int alertable) {
    // WXE currently has no APC producers, matching WaitForSingleObjectEx.
    (void)alertable;
    if (!removed)
        return fail(87);
    *removed = 0;
    if (!entries || !capacity)
        return fail(87);
    Packet *packet;
    if (!dequeue(h, ms, capacity, &packet))
        return 0;
    u32 n = 0;
    while (packet) {
        Packet *next = packet->next;
        // Match finish_watch's OVERLAPPED.Internal. Posted pointers are
        // opaque tokens, never dereference them to look up the status.
        entries[n++] = (CompletionEntry){packet->key, packet->overlapped,
                                          packet->error ? 0xc0000120u : 0, packet->bytes};
        packet_free(packet);
        packet = next;
    }
    *removed = n;
    return 1;
}
#endif
