// SPDX-License-Identifier: MIT
// Overlapped WSASend, WSARecv, WSASendTo, WSARecvFrom and ConnectEx for PE32+. A request
// that can finish at once does so in the call. The others wait in one list that
// a worker serves in the order they were made; it exists while there are any.
typedef struct Transfer {
    struct Transfer *next;
    Socket h, port, key;
    uintptr_t *ov;
    void *address;
    int *address_size, target_size;
    unsigned connecting, write, flags, done, count;
    uint8_t target[28];
    WsaBuffer buffers[];
} Transfer;
static Transfer *transfers;
static int transfer_running;
static unsigned transfer_news;

// A socket error, the status of the request and the error of its packet.
static const struct { unsigned socket, status, file; } transfer_errors[] = {
    {995, 0xc0000120, 995}, {10054, 0xc000020d, 64}, {10053, 0xc0000241, 1236}, {10060, 0xc00000b5, 121},
    {10061, 0xc0000236, 1225}, {10051, 0xc000023c, 1231}, {10065, 0xc000023d, 1232},
};
enum { TRANSFER_ERRORS = sizeof transfer_errors / sizeof *transfer_errors };
static unsigned transfer_status(unsigned error, unsigned *file) {
    *file = error;
    if (!error) return 0;
    for (unsigned i = 0; i < TRANSFER_ERRORS; ++i)
        if (transfer_errors[i].socket == error) return *file = transfer_errors[i].file, transfer_errors[i].status;
    return 0xc0000001;
}
// Called with the accept lock held. The program may free its storage as soon as
// the event or the packet arrives, so the status goes first.
static void transfer_finish(Transfer *t, unsigned error) {
    uintptr_t *ov = t->ov, tag = ov[3];
    unsigned file_error, status = transfer_status(error, &file_error);
    ov[1] = t->done;
    __atomic_store_n(ov, status, __ATOMIC_RELEASE);
    if (t->port && !(tag & 1)) {
        typedef int (*Post)(Socket, unsigned, Socket, uintptr_t, unsigned);
        static Post post;
        if (!post) {
            uintptr_t module = GetModuleHandleW((const uint16_t *)L"wxegdi.dll");
            post = module ? (Post)GetProcAddress(module, "WxeSocketPacket") : NULL;
        }
        // Completion ports report the errors of files.
        if (post) post(t->port, t->done, t->key, (uintptr_t)ov, file_error);
    }
    if (tag & ~(uintptr_t)1) SetEvent(tag & ~(uintptr_t)1);
    HeapFree(GetProcessHeap(), 0, t);
}
static int transfer_ready(Socket h, unsigned interest) {
    return socket_op(h, 18, interest, 1, 0, 0);
}
// Moves what the socket takes or has. Returns 10035 while something is left.
static unsigned transfer_try(Transfer *t) {
    int ready = transfer_ready(t->h, t->write ? 4 : 1);
    if (ready < 0) return GetLastError();
    if (!ready) return 10035;
    if (t->connecting) {
        int error = 0, size = sizeof error;
        if (getsockopt(t->h, 0xffff, 0x1007, &error, &size)) return GetLastError();
        if (error) return (unsigned)error;
        t->connecting = 0;
    }
    if (!t->write) {
        unsigned flags = t->flags;
        if (gather(t->h, t->buffers, t->count, &t->done, &flags, t->address, t->address_size, NULL, 0)) return GetLastError();
        return 0;
    }
    unsigned sent = 0, skip = t->done;
    for (unsigned i = 0; i < t->count; ++i) {
        WsaBuffer b = t->buffers[i];
        if (skip >= b.length && b.length) {
            skip -= b.length;
            continue;
        }
        b.data += skip, b.length -= skip, skip = 0;
        if (gather(t->h, &b, 1, &sent, &t->flags, t->target_size ? t->target : NULL, &t->target_size, NULL, 1)) return GetLastError();
        t->done += sent;
        if (sent < b.length) return 10035;
    }
    return 0;
}
static int transfer_waits(const Transfer *end, Socket h, unsigned write) {
    for (const Transfer *t = transfers; t && t != end; t = t->next)
        if (t->h == h && t->write == write) return 1;
    return 0;
}
static unsigned transfer_worker(void *unused) {
    (void)unused;
    for (unsigned quiet = 0;; ++quiet) {
        enter_accept();
        if (transfer_news) transfer_news = quiet = 0;
        for (Transfer **at = &transfers; *at;) {
            Transfer *t = *at;
            unsigned error = transfer_waits(t, t->h, t->write) ? 10035 : transfer_try(t);
            if (error == 10035) {
                at = &t->next;
                continue;
            }
            *at = t->next;
            quiet = 0;
            transfer_finish(t, error);
        }
        int left = transfers != NULL;
        if (!left) transfer_running = 0;
        leave_accept();
        if (!left) return 0;
        Sleep(quiet < 200 ? 1 : 8);
    }
}
// Called with the accept lock held; h 0 stands for every socket.
static int transfer_cancel(Socket h, const uintptr_t *ov, int silent) {
    int found = 0;
    for (Transfer **at = &transfers; *at;) {
        Transfer *t = *at;
        if ((h && t->h != h) || (ov && t->ov != ov)) {
            at = &t->next;
            continue;
        }
        *at = t->next;
        found = 1;
        if (silent) HeapFree(GetProcessHeap(), 0, t);
        else transfer_finish(t, 995);
    }
    return found;
}
int WxeCancelSocket(Socket h, const uintptr_t *ov) {
    enter_accept();
    int found = transfer_cancel(h, ov, 0);
    leave_accept();
    return found;
}
// Lets a request wait. Called with the accept lock held, which it releases.
static int transfer_wait(Transfer *t) {
    uintptr_t *ov = t->ov;
    if (!transfer_running) {
        uintptr_t thread = CreateThread(NULL, 0, transfer_worker, NULL, 0, NULL);
        if (!thread) {
            leave_accept();
            HeapFree(GetProcessHeap(), 0, t);
            return 0;
        }
        CloseHandle(thread);
        transfer_running = 1;
    }
    ov[1] = 0;
    __atomic_store_n(ov, 0x103, __ATOMIC_RELEASE);
    Transfer **end = &transfers;
    while (*end) end = &(*end)->next;
    *end = t;
    transfer_news = 1;
    leave_accept();
    return 1;
}
static int transfer(Socket h, const WsaBuffer *b, unsigned n, unsigned *done, unsigned *flags, void *address, int *size,
                    uintptr_t *ov, void *routine, int write) {
    if (routine) return socket_error(10045);
    if (!b || !n || n > 1024) return socket_error(WSAEFAULT);
    if (!__atomic_load_n(&references, __ATOMIC_RELAXED)) return socket_error(WSANOTINITIALISED);
    enter_endpoints();
    Endpoint s = endpoints[h & (SOCKET_COUNT - 1)];
    leave_endpoints();
    if (!h || h != s.handle) return socket_error(10038);
    uintptr_t event = ov[3] & ~(uintptr_t)1;
    if (event && !ResetEvent(event)) return socket_error(6);
    if (write && !s.nonblock) { // a blocking socket takes everything in the call
        unsigned total = 0;
        if (gather(h, (WsaBuffer *)b, n, &total, flags, address, size, NULL, 1)) return -1;
        if (done) *done = total;
        return complete_io(h, ov, total) ? 0 : -1;
    }
    Transfer *t = HeapAlloc(GetProcessHeap(), 8, sizeof *t + (size_t)n * sizeof *b);
    if (!t) return socket_error(10055);
    t->h = h, t->port = s.port, t->key = s.key, t->ov = ov;
    t->write = (unsigned)write, t->flags = *flags, t->count = n;
    for (unsigned i = 0; i < n; ++i) t->buffers[i] = b[i];
    if (!write) {
        t->address = address, t->address_size = size;
    } else if (address) {
        if (*size < 0 || *size > (int)sizeof t->target) {
            HeapFree(GetProcessHeap(), 0, t);
            return socket_error(WSAEFAULT);
        }
        t->target_size = *size;
        for (int i = 0; i < *size; ++i) t->target[i] = ((const uint8_t *)address)[i];
    }
    enter_accept();
    unsigned error = transfer_waits(NULL, h, t->write) ? 10035 : transfer_try(t);
    if (error != 10035) {
        unsigned total = t->done;
        leave_accept();
        HeapFree(GetProcessHeap(), 0, t);
        if (error) return socket_error(error);
        // Only here: once the call has returned, its variables are gone. The
        // address and its length stay valid until the request ends.
        if (!write) *flags = 0;
        if (done) *done = total;
        // Only a receive that ends in the call reports its flags here. A caller
        // of one that waits may have left the function that holds them.
        if (!write) *flags = 0;
        return complete_io(h, ov, total) ? 0 : -1;
    }
    if (!transfer_wait(t)) return socket_error(10055);
    return socket_error(997); // WSA_IO_PENDING
}

// ConnectEx on a socket that does not block
static int transfer_connect(Socket h, const void *addr, int size, const void *data, unsigned count, uintptr_t *ov) {
    uintptr_t event = ov[3] & ~(uintptr_t)1;
    if (event && !ResetEvent(event)) return !socket_error(6);
    Transfer *t = HeapAlloc(GetProcessHeap(), 8, sizeof *t + sizeof(WsaBuffer));
    if (!t) return !socket_error(10055);
    enter_endpoints();
    Endpoint s = endpoints[h & (SOCKET_COUNT - 1)];
    leave_endpoints();
    t->h = h, t->port = s.port, t->key = s.key, t->ov = ov;
    t->write = t->connecting = 1;
    if (count) t->count = 1, t->buffers[0] = (WsaBuffer){count, (char *)data};
    if (connect(h, addr, size) && GetLastError() != 10035) {
        unsigned error = GetLastError();
        HeapFree(GetProcessHeap(), 0, t);
        return !socket_error(error);
    }
    enter_accept();
    if (!transfer_wait(t)) return !socket_error(10055);
    return !socket_error(997); // WSA_IO_PENDING
}

int WSAGetOverlappedResult(Socket h, uintptr_t *ov, unsigned *bytes, int wait, unsigned *flags) {
    if (!ov || !bytes || !flags) return !socket_error(WSAEFAULT);
    enter_endpoints();
    int known = h && endpoints[h & (SOCKET_COUNT - 1)].handle == h;
    leave_endpoints();
    if (!known) return !socket_error(10038);
    unsigned status;
    while ((status = (unsigned)__atomic_load_n(ov, __ATOMIC_ACQUIRE)) == 0x103) {
        if (!wait) return !socket_error(996); // WSA_IO_INCOMPLETE
        Sleep(1);
    }
    *bytes = (unsigned)ov[1];
    *flags = 0;
    if (!status) return 1;
    for (unsigned i = 0; i < TRANSFER_ERRORS; ++i)
        if (transfer_errors[i].status == status) return !socket_error(transfer_errors[i].socket);
    return !socket_error(10022);
}
