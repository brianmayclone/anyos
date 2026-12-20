// SPDX-License-Identifier: MIT
// Process-local AFD polling. Only Win64 SOCKETs published by WS2_32 are
// accepted. No device file, driver control or host socket is exposed.
typedef struct {
    uint16_t length, capacity;
    const u16 *buffer;
} AfdString;
typedef struct {
    u32 size;
    uintptr_t root;
    const AfdString *name;
    u32 flags;
    void *security, *qos;
} AfdAttributes;
typedef struct {
    int64_t timeout;
    u32 count, exclusive;
    uintptr_t socket;
    u32 events, status;
} AfdPoll;
_Static_assert(sizeof(AfdPoll) == 32, "Win64 AFD_POLL_INFO");
typedef struct {
    uintptr_t file, port, key;
} AfdDevice;
typedef struct {
    uintptr_t file, port, key, context, *io;
    AfdPoll *out;
    uintptr_t socket;
    u32 events;
} AfdRequest;
static AfdDevice devices[32];
static AfdRequest requests[128];
static u32 afd_serial, afd_lock;
typedef int (*SocketReady)(uintptr_t, u32, u32);
static SocketReady readiness;

// The device lock may nest the port lock to publish a completion. No
// path that holds the port lock enters this lock.
static void afd_enter(void) {
    while (__atomic_exchange_n(&afd_lock, 1, __ATOMIC_ACQUIRE))
        Sleep(0);
}
static void afd_leave(void) { __atomic_store_n(&afd_lock, 0, __ATOMIC_RELEASE); }
static int device_name(const AfdAttributes *oa) {
    static const u16 name[] = L"\\Device\\Afd";
    if (!oa || oa->size != sizeof *oa || oa->root || !oa->name)
        return 0;
    const AfdString *s = oa->name;
    if (!s->buffer || (s->length & 1) || s->length > s->capacity || s->length < sizeof name - 2)
        return 0;
    for (u32 i = 0; i < sizeof name / 2 - 1; ++i) {
        u16 c = s->buffer[i], expected = name[i];
        if (oa->flags & 64) {
            if (c >= 'A' && c <= 'Z')
                c += 32;
            if (expected >= 'A' && expected <= 'Z')
                expected += 32;
        }
        if (c != expected)
            return 0;
    }
    return s->length == sizeof name - 2 || s->buffer[sizeof name / 2 - 1] == '\\';
}
DISPATCH_IMPORT u32 WxeNtCreateFile(uintptr_t *, u32, const AfdAttributes *, uintptr_t *, void *, u32, u32,
                                    u32, u32, void *, u32);
__declspec(dllexport) u32 NtCreateFile(uintptr_t *out, u32 access, const AfdAttributes *oa, uintptr_t *io,
                                       void *size, u32 attr, u32 share, u32 disposition, u32 options,
                                       void *ea, u32 ea_size) {
    if (!device_name(oa))
        return WxeNtCreateFile(out, access, oa, io, size, attr, share, disposition, options, ea, ea_size);
    if (!io || !out)
        return 0xc000000d;
    io[1] = 0;
    if (access != 0x100000 || size || attr || share != 3 || disposition != 1 || options || ea || ea_size ||
        oa->security || oa->qos || (oa->flags & ~64u))
        return io[0] = 0xc00000bb;
    SocketReady poll = (SocketReady)socket_provider("WxePollSocket");
    if (!poll)
        return io[0] = 0xc00000bb;
    afd_enter();
    readiness = poll;
    for (u32 i = 0; i < 32; ++i) {
        uintptr_t h = DISPATCH_AFD | (++afd_serial & DISPATCH_ID_MASK);
        AfdDevice *d = &devices[h & 31];
        if (d->file)
            continue;
        *d = (AfdDevice){h, 0, 0};
        *out = h;
        io[1] = 1;
        io[0] = 0;
        afd_leave();
        return 0;
    }
    afd_leave();
    return io[0] = 0xc000009a;
}
static int afd_bind(uintptr_t file, uintptr_t port, uintptr_t key) {
    afd_enter();
    AfdDevice *d = &devices[file & 31];
    int ok = d->file == file && !d->port && valid_job_port(port);
    if (ok) {
        d->port = port;
        d->key = key;
    }
    afd_leave();
    return ok;
}
static int afd_modes(uintptr_t file, u32 modes) {
    afd_enter();
    int ok = devices[file & 31].file == file;
    afd_leave();
    // AFD publishes only to the port. No implicit file object is signalled.
    return !ok ? fail(6) : (modes & ~2u) ? fail(50) : 1;
}
static void afd_finish(AfdRequest *r, u32 events, int cancelled, int notify) {
    u32 bytes = cancelled ? 0 : sizeof(AfdPoll);
    if (!cancelled) {
        r->out->count = 1;
        r->out->socket = r->socket;
        r->out->events = events;
        r->out->status = 0;
    }
    r->io[1] = bytes;
    __atomic_store_n(r->io, cancelled ? 0xc0000120u : 0, __ATOMIC_RELEASE);
    if (notify)
        post_packet(r->port, bytes, r->key, r->context, cancelled ? 995 : 0);
    r->file = 0;
}
static u32 afd_cancel(uintptr_t file, uintptr_t *request, uintptr_t *io) {
    afd_enter();
    u32 status = devices[file & 31].file == file ? 0xc0000225 : 0xc0000008;
    for (u32 i = 0; i < 128; ++i) {
        AfdRequest *r = &requests[i];
        if (r->file == file && (!request || r->io == request)) {
            afd_finish(r, 0, 1, 1);
            status = 0;
        }
    }
    io[0] = status;
    io[1] = 0;
    afd_leave();
    return status;
}
static void afd_close_port(uintptr_t port) {
    afd_enter();
    for (u32 i = 0; i < 128; ++i)
        if (requests[i].file && requests[i].port == port)
            afd_finish(&requests[i], 0, 1, 0);
    afd_leave();
}
int close_afd(uintptr_t file) {
    afd_enter();
    if (devices[file & 31].file != file) {
        afd_leave();
        return fail(6);
    }
    devices[file & 31].file = 0;
    for (u32 i = 0; i < 128; ++i)
        if (requests[i].file == file)
            afd_finish(&requests[i], 0, 1, 1);
    afd_leave();
    return 1;
}
__declspec(dllexport) u32 NtDeviceIoControlFile(uintptr_t file, uintptr_t event, void *apc, uintptr_t context,
                                                uintptr_t *io, u32 code, const AfdPoll *in, u32 in_bytes,
                                                AfdPoll *out, u32 out_bytes) {
    if (!io)
        return 0xc000000d;
    io[1] = 0;
    // No implicit endpoint, callbacks or unrelated device control codes.
    if (event || apc || code != 0x12024 || (file & ~DISPATCH_ID_MASK) != DISPATCH_AFD)
        return io[0] = 0xc00000bb;
    if (!in || !out || in_bytes != sizeof *in || out_bytes < sizeof *out || in->count != 1 || in->exclusive ||
        in->timeout != INT64_MAX || (in->events & ~0x1bfu))
        return io[0] = 0xc000000d;
    afd_enter();
    AfdDevice *d = &devices[file & 31];
    if (d->file != file || !d->port || !valid_job_port(d->port)) {
        afd_leave();
        return io[0] = 0xc0000008;
    }
    AfdRequest *slot = NULL;
    for (u32 i = 0; i < 128; ++i) {
        if (requests[i].file && requests[i].io == io) {
            afd_leave();
            return 0xc000000d;
        }
        if (!requests[i].file && !slot)
            slot = &requests[i];
    }
    if (!slot) {
        afd_leave();
        return io[0] = 0xc000009a;
    }
    int events = readiness(in->socket, in->events, 1);
    if (events < 0) {
        afd_leave();
        return io[0] = 0xc0000008;
    }
    *slot = (AfdRequest){file, d->port, d->key, context, io, out, in->socket, in->events};
    io[0] = 0x103;
    if (events)
        afd_finish(slot, events, 0, 1);
    afd_leave();
    return events ? 0 : 0x103;
}
static int poll_afd(uintptr_t port) {
    afd_enter();
    int pending = 0, first = 1;
    for (u32 i = 0; i < 128; ++i) {
        AfdRequest *r = &requests[i];
        if (!r->file || r->port != port)
            continue;
        int events = readiness(r->socket, r->events, first);
        first = 0;
        if (events)
            afd_finish(r, events < 0 ? 32 : events, 0, 1);
        else
            pending = 1;
    }
    afd_leave();
    return pending;
}
