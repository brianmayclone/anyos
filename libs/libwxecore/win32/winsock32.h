// SPDX-License-Identifier: MIT
// PE32 Winsock 2. The kernel owns endpoint state and validates descriptors.
// Keep SOCKETs distinct from kernel file numbers and reject stale handles.
extern unsigned wxe_call(unsigned, unsigned, unsigned, unsigned, unsigned);
typedef unsigned Socket;
enum { SOCKET_COUNT = 128 };
typedef struct { Socket handle; unsigned fd; } Endpoint;
static Endpoint endpoints[SOCKET_COUNT];
static unsigned endpoint_serial;
static uint8_t endpoint_lock;

static void enter_endpoints(void) {
    while (__atomic_test_and_set(&endpoint_lock, __ATOMIC_ACQUIRE))
        __asm__ volatile("pause");
}
static void leave_endpoints(void) { __atomic_clear(&endpoint_lock, __ATOMIC_RELEASE); }

static int socket_error(unsigned status) {
    SetLastError(status);
    return -1;
}

static int inet_call(unsigned op, unsigned fd, unsigned a, unsigned b, unsigned c, unsigned d) {
    unsigned fields[4] = {a, b, c, d};
    int result = (int)wxe_call(0x306, op, fd, (uintptr_t)fields, 0);
    if (result >= 0) return result;
    switch (-result) {
    case 9: case 88: return socket_error(10038);
    case 11: case 115: return socket_error(10035);
    case 12: case 105: return socket_error(10055);
    case 13: return socket_error(10013);
    case 14: return socket_error(WSAEFAULT);
    case 24: return socket_error(10024);
    case 32: case 104: return socket_error(10054);
    case 90: return socket_error(10040);
    case 93: return socket_error(WSAEPROTONOSUPPORT);
    case 95: return socket_error(10045);
    case 97: return socket_error(WSAEAFNOSUPPORT);
    case 98: return socket_error(10048);
    case 99: return socket_error(10049);
    case 101: return socket_error(10051);
    case 106: return socket_error(10056);
    case 107: return socket_error(10057);
    case 110: return socket_error(10060);
    case 111: return socket_error(10061);
    case 114: return socket_error(10037);
    default: return socket_error(WSAEINVAL);
    }
}

static Socket publish_socket(int fd) {
    if (fd < 0) return UINT32_MAX;
    enter_endpoints();
    if (__atomic_load_n(&references, __ATOMIC_RELAXED)) {
        for (unsigned i = 0; i < SOCKET_COUNT; ++i) {
            if (endpoints[i].handle) continue;
            Socket h = 0x4e000000 | ((++endpoint_serial & 0x1ffff) << 7) | i;
            endpoints[i] = (Endpoint){h, (unsigned)fd};
            leave_endpoints();
            return h;
        }
    }
    leave_endpoints();
    inet_call(3, fd, 0, 0, 0, 0);
    return socket_error(10024);
}

static int socket_op(Socket h, unsigned op, unsigned a, unsigned b, unsigned c, unsigned d) {
    if (!__atomic_load_n(&references, __ATOMIC_RELAXED))
        return socket_error(WSANOTINITIALISED);
    enter_endpoints();
    Endpoint *s = &endpoints[h & (SOCKET_COUNT - 1)];
    if (!h || h != s->handle) {
        leave_endpoints();
        return socket_error(10038);
    }
    unsigned fd = s->fd;
    if (op == 3) s->handle = 0;
    leave_endpoints();
    return inet_call(op, fd, a, b, c, d);
}

static void close_endpoints(void) {
    unsigned pending[SOCKET_COUNT], n = 0;
    enter_endpoints();
    for (unsigned i = 0; i < SOCKET_COUNT; ++i) {
        if (!endpoints[i].handle) continue;
        pending[n++] = endpoints[i].fd;
        endpoints[i].handle = 0;
    }
    leave_endpoints();
    while (n) inet_call(3, pending[--n], 0, 0, 0, 0);
}

Socket API socket(int family, int kind, int protocol) {
    if (!__atomic_load_n(&references, __ATOMIC_RELAXED)) return socket_error(WSANOTINITIALISED);
    if (family != INET) return socket_error(WSAEAFNOSUPPORT);
    if (kind != STREAM && kind != DGRAM) return socket_error(WSAESOCKTNOSUPPORT);
    if (protocol && protocol != (kind == STREAM ? TCP : UDP)) return socket_error(WSAEPROTONOSUPPORT);
    return publish_socket(inet_call(23, 0, kind, protocol, 0, 0));
}

int API closesocket(Socket h) { return socket_op(h, 3, 0, 0, 0, 0); }
int API bind(Socket h, const void *addr, int len) {
    return socket_op(h, 2, (uintptr_t)addr, len, 0, 0);
}
int API connect(Socket h, const void *addr, int len) {
    return socket_op(h, 4, (uintptr_t)addr, len, 0, 0);
}
int API listen(Socket h, int backlog) {
    return socket_op(h, 13, backlog > 0 ? backlog : 1, 0, 0, 0);
}
Socket API accept(Socket h, void *addr, int *len) {
    return publish_socket(socket_op(h, 1, (uintptr_t)addr, (uintptr_t)len, 0, 0));
}
int API getpeername(Socket h, void *addr, int *len) {
    return socket_op(h, 5, (uintptr_t)addr, (uintptr_t)len, 0, 0);
}
int API getsockname(Socket h, void *addr, int *len) {
    return socket_op(h, 6, (uintptr_t)addr, (uintptr_t)len, 0, 0);
}
int API shutdown(Socket h, int how) { return socket_op(h, 22, how, 0, 0, 0); }
int API ioctlsocket(Socket h, unsigned cmd, unsigned *value) {
    if (cmd == 0x4004667f) // FIONREAD
        return socket_op(h, cmd, (uintptr_t)value, 0, 0, 0);
    if (cmd != 0x8004667e) return socket_error(WSAEINVAL); // FIONBIO
    if (!value) return socket_error(WSAEFAULT);
    return socket_op(h, 12, *value, 0, 0, 0);
}
int API WSAIoctl(Socket h, unsigned code, void *input, unsigned in_size,
                 void *output, unsigned out_size, unsigned *bytes, void *overlapped, void *callback) {
    if (overlapped || callback) return socket_error(10045);
    if (!bytes) return socket_error(WSAEFAULT);
    *bytes = 0;
    if (code == 0x8004667e)
        return in_size >= 4 ? ioctlsocket(h, code, input) : socket_error(WSAEFAULT);
    if (code == 0x4004667f) {
        if (!output || out_size < 4) return socket_error(WSAEFAULT);
        if (ioctlsocket(h, code, output)) return -1;
        *bytes = 4;
        return 0;
    }
    return socket_error(10045);
}
int API sendto(Socket h, const void *data, int n, int flags, const void *addr, int len) {
    if (flags) return socket_error(10045);
    return socket_op(h, 20, (uintptr_t)data, n, (uintptr_t)addr, len);
}
int API send(Socket h, const void *data, int n, int flags) {
    return sendto(h, data, n, flags, NULL, 0);
}
int API recvfrom(Socket h, void *data, int n, int flags, void *addr, int *len) {
    if (flags) return socket_error(10045);
    return socket_op(h, 17, (uintptr_t)data, n, (uintptr_t)addr, (uintptr_t)len);
}
int API recv(Socket h, void *data, int n, int flags) {
    return recvfrom(h, data, n, flags, NULL, NULL);
}
unsigned API htonl(unsigned x) { return __builtin_bswap32(x); }
unsigned API ntohl(unsigned x) { return __builtin_bswap32(x); }
uint16_t API htons(uint16_t x) { return __builtin_bswap16(x); }
uint16_t API ntohs(uint16_t x) { return __builtin_bswap16(x); }
