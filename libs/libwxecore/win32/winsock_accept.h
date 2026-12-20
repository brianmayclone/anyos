// SPDX-License-Identifier: MIT
// One bounded queue and one worker per Winsock provider, only while accepts
// are pending. Serialize close against native acceptance, including address
// extraction. Never retain a kernel descriptor after releasing this lock.
typedef struct {
    Socket listener, destination, port, key;
    uint8_t *addresses;
    unsigned remote_offset;
    uintptr_t *ov;
} PendingAccept;
static PendingAccept accepts[SOCKET_COUNT];
static int accept_running;
IMPORT uintptr_t CreateThread(const void *, uintptr_t, unsigned (*)(void *), void *, unsigned, unsigned *);
IMPORT int CloseHandle(uintptr_t);
IMPORT int ResetEvent(uintptr_t);
IMPORT uintptr_t GetModuleHandleW(const uint16_t *);
IMPORT void *GetProcAddress(uintptr_t, const char *);

// Final WSACleanup cancels outstanding requests without delivering events.
// Do not dereference OVERLAPPED storage after cleanup has returned.
static void discard_accepts(void) {
    for (unsigned i = 0; i < SOCKET_COUNT; ++i) accepts[i].ov = NULL;
}

static unsigned try_accept(const PendingAccept *p, int already_empty) {
    enter_endpoints();
    Endpoint server = endpoints[p->listener & (SOCKET_COUNT - 1)];
    Endpoint peer = endpoints[p->destination & (SOCKET_COUNT - 1)];
    leave_endpoints();
    if (server.handle != p->listener || peer.handle != p->destination)
        return 995;
    if (already_empty) return 10035;
    if (inet_call(25, server.fd, peer.fd, 0, 0, 0) < 0)
        return GetLastError();
    int size = 16;
    if (getsockname(p->destination, p->addresses + 16, &size) ||
        getpeername(p->destination, p->addresses + p->remote_offset + 16, &size))
        return 995;
    return 0;
}

static unsigned accept_worker(void *arg) {
    (void)arg;
    for (;;) {
        // An application may post dozens of accepts to one listener. Once
        // its backlog is empty, only check generations for the rest.
        Socket empty[SOCKET_COUNT];
        for (unsigned i = 0; i < SOCKET_COUNT; ++i) empty[i] = 0;
        unsigned remaining = 0;
        for (unsigned i = 0; i < SOCKET_COUNT; ++i) {
            enter_accept();
            PendingAccept request = accepts[i];
            if (!request.ov) {
                leave_accept();
                continue;
            }
            unsigned index = request.listener & (SOCKET_COUNT - 1);
            unsigned error = try_accept(&request, empty[index] == request.listener);
            if (error == 10035) {
                empty[index] = request.listener;
                remaining++;
                leave_accept();
                continue;
            }
            accepts[i].ov = NULL;
            uintptr_t tag = request.ov[3];
            request.ov[1] = 0;
            __atomic_store_n(request.ov, error ? 0xc0000120u : 0, __ATOMIC_RELEASE);
            leave_accept();
            // The caller can release its buffers as soon as the event fires.
            if (tag & ~(uintptr_t)1) SetEvent(tag & ~(uintptr_t)1);
            if (request.port && !(tag & 1)) {
                if (!error) PostQueuedCompletionStatus(request.port, 0, request.key, (uintptr_t)request.ov);
                else {
                    typedef int (*Cancelled)(Socket, Socket, uintptr_t);
                    uintptr_t module = GetModuleHandleW((const uint16_t *)L"wxegdi.dll");
                    Cancelled cancel = module ? (Cancelled)GetProcAddress(module, "WxeCancelledSocket") : NULL;
                    if (cancel) cancel(request.port, request.key, (uintptr_t)request.ov);
                }
            }
        }
        enter_accept();
        if (!remaining) {
            // New requests might have arrived while completing an older one.
            for (unsigned i = 0; i < SOCKET_COUNT; ++i)
                if (accepts[i].ov) remaining++;
        }
        if (!remaining) accept_running = 0;
        leave_accept();
        if (!remaining) return 0;
        Sleep(16);
    }
}

static unsigned begin_accept(PendingAccept p) {
    int index = -1;
    for (unsigned i = 0; i < SOCKET_COUNT; ++i) {
        if (!accepts[i].ov) {
            if (index < 0) index = (int)i;
        } else if (p.ov == accepts[i].ov || p.destination == accepts[i].destination) {
            return WSAEINVAL;
        }
    }
    unsigned error = try_accept(&p, 0);
    if (error != 10035) return error;
    uintptr_t event = p.ov[3] & ~(uintptr_t)1;
    // Leave unassociated event-only polling to the synchronous provider.
    if (!p.port) return error;
    if (index < 0) return 10055;
    if (event && !ResetEvent(event)) return 6;
    if (!accept_running) {
        uintptr_t handle = CreateThread(NULL, 0, accept_worker, NULL, 0, NULL);
        if (!handle) return 10055;
        CloseHandle(handle);
        accept_running = 1;
    }
    p.ov[1] = 0;
    __atomic_store_n(p.ov, 0x103, __ATOMIC_RELEASE);
    accepts[index] = p;
    return 997;
}
