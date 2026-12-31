// SPDX-License-Identifier: MIT
// Process-local application packets and Win64 overlapped file completions.
// File associations live on the kernel's open file description, preventing
// an unrelated handle reusing the descriptor from inheriting the key.
#include "dispatcher.h"

#ifdef _M_IX86
u32 __stdcall GetFileType(uintptr_t);
void *malloc(size_t);
void free(void *);
#define packet_alloc malloc
#define packet_free free
#define WxeDescriptor(fd, op, flags) wxe_call(0x2a4, fd, op, flags, 0)
#define WxeNamedPipe(op, h, arg, attrs) wxe_call(0x30d, op, h, arg, U(attrs))
u32 __stdcall CreateThread(const u32 *, u32, u32 (__stdcall *)(void *), void *, u32, u32 *);
u32 __stdcall GetCurrentThreadId(void);
u32 __stdcall GetLastError(void);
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

#ifdef _M_IX86
u32 WxeSocketCompletionModes(uintptr_t, u32);
u32 WxeBindCompletionPort(uintptr_t, uintptr_t, uintptr_t);
int WIN(SetFileCompletionNotificationModes, 8)
    SetFileCompletionNotificationModes(DispatchHandle file, uint8_t modes) {
    if (modes & ~3u) return fail(87);
    if ((file >> 24) != 0x4e) return fail(50);
    u32 error = WxeSocketCompletionModes(file, modes);
    return error ? fail(error) : 1;
}
#else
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
        // Sockets, named pipes and files complete at a port here.
        int socket = (file >> 24) == 0x4e;
        if (!socket && !WxeNamedPipe(15, file, 0, NULL) && GetFileType(file) != 1) return fail(50);
        DispatchHandle h = existing ? existing : CreateIoCompletionPort(UINTPTR_MAX, 0, 0, concurrency);
        if (!h) return 0;
        uint64_t binding[2] = {h, key};
        enter();
        u32 error = ports[h % COUNT].handle != h ? 6 :
                    socket ? WxeBindCompletionPort(file, h, key) : WxeDescriptor(file, 3, U(binding));
        leave();
        if (!error) return h;
        if (!existing) close_port(h);
        return fail(error);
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
__declspec(dllexport)
#endif
int WxeSocketPacket(DispatchHandle port, u32 bytes, uintptr_t key, uintptr_t ov, u32 error) {
    return post_packet(port, bytes, key, ov, error);
}
#ifndef _M_IX86
DISPATCH_IMPORT uintptr_t WxeNamedPipe(u32, uintptr_t, uintptr_t, const void *);
DISPATCH_IMPORT uintptr_t CreateThread(const u32 *, uintptr_t, u32 (*)(void *), void *, u32, u32 *);
DISPATCH_IMPORT u32 GetCurrentThreadId(void);
DISPATCH_IMPORT u32 GetLastError(void);
#endif

// Keep caller memory in the issuing process. One worker services all transfers,
// including when the client waits on an event instead of dequeuing a packet.
typedef struct {
    uintptr_t file, ticket;
    uintptr_t request; // Waits for a client and reads nothing, or 0.
    uintptr_t port, key, *ov, event;
    uint64_t args[2];
    u32 owner;
    u32 write, done; // Bytes of a write that the pipe has already taken
    void *routine;   // Runs in an alertable wait of the owner instead of a signal
} PipeRead;
enum { OV_EVENT = sizeof(void *) == 4 ? 4 : 3 }; // hEvent of OVERLAPPED
static PipeRead pending[128];
static unsigned pending_count, worker_active;
static u32 pending_lock;
static void lock_reads(void) {
    while (__atomic_exchange_n(&pending_lock, 1, __ATOMIC_ACQUIRE))
        Sleep(0);
}
static void unlock_reads(void) { __atomic_store_n(&pending_lock, 0, __ATOMIC_RELEASE); }

// Without an event of its own, an operation is awaited on the pipe handle:
// clear while it is under way, set at its end.
static void signal_pipe(const PipeRead *r, uintptr_t set) {
    u32 before = GetLastError();
    WxeNamedPipe(17, r->file, r->ticket, (void *)set);
    SetLastError(before);
}

int wxe_queue_transfer(u32 thread, void *routine, u32 error, u32 bytes, void *ov);
static void finish_read(PipeRead *r, u32 bytes, u32 error) {
    uintptr_t status = !error ? 0 : error == 995 ? 0xc0000120u :
        error == 109 ? 0xc000014bu : error == 234 ? 0x80000005u : 0xc0070000u | error;
    r->ov[1] = bytes;
    __atomic_store_n(r->ov, status, __ATOMIC_RELEASE);
    if (r->routine) {
        wxe_queue_transfer(r->owner, r->routine, error, bytes, r->ov);
        return;
    }
    if (r->event) SetEvent(r->event);
    else signal_pipe(r, 1);
    if (r->port) post_packet(r->port, bytes, r->key, (uintptr_t)r->ov, error);
}

// One step of a transfer. Returns 232 as long as it has to wait.
static u32 advance(PipeRead *r, u32 *bytes) {
    for (;;) {
        // An error next to a result is ERROR_MORE_DATA.
        SetLastError(0);
        uintptr_t result = WxeNamedPipe(r->write ? 16 : 9, r->file, r->ticket, r->args);
        u32 error = GetLastError();
        *bytes = r->write ? r->done : (u32)result;
        if (!r->write || error) return error;
        *bytes = r->done += (u32)result;
        r->args[0] += (u32)result;
        r->args[1] -= (u32)result;
        if (!r->args[1]) return 0;
    }
}
// Transfers in one direction of a pipe keep their order.
static int waits_behind(const PipeRead *r, unsigned count) {
    for (unsigned i = 0; i < count; i++)
        if (pending[i].ticket == r->ticket && pending[i].write == r->write && !pending[i].request) return 1;
    return 0;
}

// The kernel counts what happens to the pipes with requests of this process.
// Waits until the count is no longer `seen` and returns it.
static u32 pipe_news(u32 seen, u32 ms) { return (u32)WxeNamedPipe(19, 0, seen, (void *)(uintptr_t)ms); }
// Lets the worker look again although nothing happened to a pipe
static void look_again(void) { WxeNamedPipe(20, 0, 0, NULL); }

static u32 __stdcall service_reads(void *unused) {
    (void)unused;
    // The next request often follows soon, so the worker stays for a while.
    enum { STAY = 2000 };
    u32 last = GetTickCount();
    for (u32 seen = pipe_news(0, 0);; seen = pipe_news(seen, 100)) {
        lock_reads();
        unsigned keep = 0;
        for (unsigned i = 0; i < pending_count; ++i) {
            PipeRead *r = &pending[i];
            u32 bytes = 0, error = 232;
            if (r->request) {
                SetLastError(0);
                WxeNamedPipe(2, r->file, r->request, NULL);
                error = GetLastError();
            } else if (!waits_behind(r, keep))
                error = advance(r, &bytes);
            if (error == (r->request ? 997 : 232)) {
                pending[keep++] = *r;
                continue;
            }
            finish_read(r, bytes, error == 6 ? 995 : error);
        }
        pending_count = keep;
        if (keep) last = GetTickCount();
        int leave = GetTickCount() - last > STAY;
        if (leave) worker_active = 0;
        unlock_reads();
        if (leave) return 0;
    }
}

// The low bit of the event asks for no packet at the completion port.
static int prepare(PipeRead *r) {
    if (r->event & 1) r->port = 0;
    r->event &= ~(uintptr_t)1;
    signal_pipe(r, 0);
    return !r->event || ResetEvent(r->event);
}
// Called with the lock held, which it releases.
static int enqueue(const PipeRead *r) {
    if (!worker_active) {
        uintptr_t thread = CreateThread(NULL, 0, service_reads, NULL, 0, NULL);
        if (!thread) {
            unlock_reads();
            return 0;
        }
        dispatch_close(thread);
        worker_active = 1;
    }
    r->ov[1] = 0;
    r->ov[0] = 0x103;
    pending[pending_count++] = *r;
    unlock_reads();
    return fail(997);
}
static int admit(const uintptr_t *ov) {
    lock_reads();
    u32 error = pending_count == sizeof pending / sizeof *pending ? 8 : 0;
    for (unsigned i = 0; i < pending_count; i++)
        if (pending[i].ov == ov) error = 87;
    if (!error) return 1;
    unlock_reads();
    return fail(error);
}

static int submit(uintptr_t file, uintptr_t ticket, const uint64_t *binding, void *data, u32 len,
                  uintptr_t *ov, u32 *count, int write, void *routine) {
    if (!admit(ov)) return 0;
    // The event member belongs to the application if there is a routine.
    PipeRead r = {file, ticket, 0, (uintptr_t)binding[0], (uintptr_t)binding[1], ov, routine ? 0 : ov[OV_EVENT],
                  {(uintptr_t)data, len}, GetCurrentThreadId(), (u32)write, 0, routine};
    if (!prepare(&r)) {
        unlock_reads();
        return 0;
    }
    if (!waits_behind(&r, pending_count)) {
        u32 bytes, error = advance(&r, &bytes);
        if (!error || error == 234) {
            if (count) *count = bytes;
            finish_read(&r, bytes, error);
            unlock_reads();
            return error ? fail(error) : 1;
        }
        if (error != 232) {
            unlock_reads();
            return 0;
        }
    }
    if (count) *count = 0;
    return enqueue(&r);
}
int submit_pipe_transfer(uintptr_t file, uintptr_t ticket, const uint64_t *binding,
                         void *data, u32 len, uintptr_t *ov, u32 *count, int write) {
    return submit(file, ticket, binding, data, len, ov, count, write, NULL);
}
// ReadFileEx and WriteFileEx on a pipe opened for overlapped transfers. They
// succeed as soon as the transfer has started and leave the last error alone.
int submit_pipe_routine(uintptr_t file, uintptr_t ticket, void *data, u32 len, void *ov, int write, void *routine) {
    static const uint64_t unbound[2];
    u32 before = GetLastError();
    if (!submit(file, ticket, unbound, data, len, ov, NULL, write, routine)) {
        u32 error = GetLastError();
        if (error != 997 && error != 234) return 0;
    }
    SetLastError(before);
    return 1;
}

// ConnectNamedPipe on an overlapped pipe: request is the kernel's number for
// this wait, binding the completion port or NULL.
int submit_pipe_connection(uintptr_t file, uintptr_t ticket, uintptr_t request,
                           const uint64_t *binding, uintptr_t *ov) {
    if (!admit(ov)) return 0;
    PipeRead r = {file, ticket, request, binding ? (uintptr_t)binding[0] : 0, binding ? (uintptr_t)binding[1] : 0,
                  ov, ov[OV_EVENT], {0, 0}, GetCurrentThreadId(), 0, 0, NULL};
    if (!prepare(&r)) {
        unlock_reads();
        return 0;
    }
    int result = enqueue(&r);
    // The client may have come before the request was in the list.
    u32 error = GetLastError();
    look_again();
    SetLastError(error);
    return result;
}

int wxe_cancel_reads(uintptr_t file, uintptr_t *ov, int current_thread_only) {
    uintptr_t ticket = WxeNamedPipe(8, file, 0, NULL);
    if (!ticket) return fail(6);
    u32 owner = GetCurrentThreadId();
    lock_reads();
    unsigned keep = 0;
    for (unsigned i = 0; i < pending_count; ++i) {
        PipeRead *r = &pending[i];
        if (r->file == file && r->ticket == ticket && (!ov || ov == r->ov) &&
            (!current_thread_only || owner == r->owner)) {
            if (r->request) WxeNamedPipe(7, r->file, r->request, NULL);
            finish_read(r, 0, 995);
        } else
            pending[keep++] = *r;
    }
    int found = keep != pending_count;
    pending_count = keep;
    unlock_reads();
    if (found && keep) look_again(); // Others may have waited behind them.
    return found || current_thread_only ? 1 : fail(1168);
}
// Before a handle is closed: its requests end now, not some time later when
// their structures may be gone from the stack.
void wxe_end_reads(uintptr_t file) {
    if (!__atomic_load_n(&pending_count, __ATOMIC_ACQUIRE)) return;
    u32 before = GetLastError();
    wxe_cancel_reads(file, NULL, 0);
    SetLastError(before);
}

// Lets a consumer that sleeps without a watch look for this one.
static void wake_port(DispatchHandle h) {
    enter();
    Port *p = &ports[h % COUNT];
    if (p->handle == h && p->waiters) SetEvent(p->ready);
    leave();
}
#ifndef _M_IX86
#define cancel_reads wxe_cancel_reads
#define U(p) ((uintptr_t)(p))
#endif
#include "directory_watch.h"
int valid_job_port(DispatchHandle h) {
    enter();
    int valid = h && ports[h % COUNT].handle == h;
    leave();
    return valid;
}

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
    int watched = poll_watches(h);
#ifndef _M_IX86
    int afd = poll_afd(h);
#endif
    poll_jobs(h);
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
        if (afd && interval > 10) interval = 10;
#endif
        watched = 1; // jobs are looked at too
        if (watched && interval > 100) interval = 100;
        u32 result = dispatch_wait(event, interval);
        if (result == 258 || !result) {
            watched = poll_watches(h);
#ifndef _M_IX86
            afd = poll_afd(h);
#endif
            poll_jobs(h);
            result = 0;
        }
        enter();
        p->waiters--;
        if (p->handle && !p->head) ResetEvent(p->ready); // it was only to wake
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

typedef struct {
    uintptr_t key, overlapped, internal;
    u32 bytes;
} CompletionEntry;
_Static_assert(sizeof(CompletionEntry) == 4 * sizeof(void *), "OVERLAPPED_ENTRY");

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
