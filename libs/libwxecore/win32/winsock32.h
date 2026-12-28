// SPDX-License-Identifier: MIT
// PE32 and PE32+ Winsock 2. The kernel owns endpoint state and validates descriptors.
// Keep SOCKETs distinct from kernel file numbers and reject stale handles.
#ifdef _M_IX86
extern unsigned wxe_call(unsigned, unsigned, unsigned, unsigned, unsigned);
#else
IMPORT int WxeInetCall(unsigned, unsigned, const uintptr_t *);
#endif
typedef uintptr_t Socket;
enum { SOCKET_COUNT = 128 };
// Winsock network-event records are independent of the manual-reset
// event. Only an enumeration clears a record. A read/accept call rearms its
// bit, while FD_WRITE is rearmed after a would-block result.
enum { FD_READ = 1, FD_WRITE = 2, FD_OOB = 4, FD_ACCEPT = 8, FD_CONNECT = 16, FD_CLOSE = 32, FD_ADDRESS_LIST_CHANGE = 512 };
typedef struct {
    int mask, errors[10];
} NetworkEvents;
// In place of an event for sockets that report to a window
#define WINDOW_EVENT UINTPTR_MAX
typedef struct {
    uintptr_t event, window;
    unsigned message, interest, armed;
    NetworkEvents record;
} NetworkWatch;
typedef struct {
    Socket handle;
    unsigned fd;
    int kind, nonblock;
    Socket port, key;
    unsigned modes, listening, idle; // idle: a stream that nobody connected yet
    NetworkWatch watch;
    unsigned address; // the address when SIO_ADDRESS_LIST_CHANGE was requested
} Endpoint;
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

static unsigned wsa_errno(int error) {
    switch (error) {
    case 9: case 88: return 10038;
    case 11: case 115: return 10035;
    case 12: case 105: return 10055;
    case 13: return 10013;
    case 14: return WSAEFAULT;
    case 24: return 10024;
    case 32: case 104: return 10054;
    case 90: return 10040;
    case 92: return 10042;
    case 93: return WSAEPROTONOSUPPORT;
    case 95: return 10045;
    case 97: return WSAEAFNOSUPPORT;
    case 98: return 10048;
    case 99: return 10049;
    case 101: return 10051;
    case 106: return 10056;
    case 107: return 10057;
    case 110: return 10060;
    case 111: return 10061;
    case 114: return 10037;
    default: return WSAEINVAL;
    }
}

static int inet_call(unsigned op, unsigned fd, uintptr_t a, uintptr_t b, uintptr_t c, uintptr_t d) {
    uintptr_t fields[4] = {a, b, c, d};
#ifdef _M_IX86
    int result = (int)wxe_call(0x306, op, fd, (uintptr_t)fields, 0);
#else
    int result = WxeInetCall(op, fd, fields);
#endif
    if (result >= 0) return result;
    return socket_error(wsa_errno(-result));
}

static Socket publish_socket(int fd, int kind) {
    if (fd < 0) return UINTPTR_MAX;
    enter_endpoints();
    if (__atomic_load_n(&references, __ATOMIC_RELAXED)) {
        for (unsigned i = 0; i < SOCKET_COUNT; ++i) {
            if (endpoints[i].handle) continue;
            Socket h = 0x4e000000 | ((++endpoint_serial & 0x1ffff) << 7) | i;
            endpoints[i] = (Endpoint){.handle = h, .fd = (unsigned)fd, .kind = kind};
            leave_endpoints();
            return h;
        }
    }
    leave_endpoints();
    inet_call(3, fd, 0, 0, 0, 0);
    return socket_error(10024);
}

static int socket_op(Socket h, unsigned op, uintptr_t a, uintptr_t b, uintptr_t c, uintptr_t d) {
    if (!__atomic_load_n(&references, __ATOMIC_RELAXED))
        return socket_error(WSANOTINITIALISED);
    enter_endpoints();
    Endpoint *s = &endpoints[h & (SOCKET_COUNT - 1)];
    if (!h || h != s->handle) {
        leave_endpoints();
        return socket_error(10038);
    }
    if (op == 12 && !a && s->watch.interest) {
        leave_endpoints();
        return socket_error(WSAEINVAL);
    }
    unsigned fd = s->fd;
    int nonblocking = s->nonblock;
    if (op == 3) s->handle = 0;
    leave_endpoints();
    if (fd == UINT32_MAX)
        return op == 3 ? 0 : socket_error(10057);
    int status = inet_call(op, fd, a, b, c, d);
    if (op == 4 || (!status && (op == 12 || op == 13))) {
        enter_endpoints();
        if (s->handle == h) {
            if (op == 13) s->listening = 1;
            if (op == 12) s->nonblock = !!a;
            else s->idle = 0;
        }
        leave_endpoints();
    }
    unsigned rearm = op == 1 ? FD_ACCEPT : op == 17 ? FD_READ :
                     op == 20 && status < 0 && GetLastError() == 10035 ? FD_WRITE : 0;
    // A blocking socket reports the end of its time limit.
    if (status < 0 && (op == 17 || op == 20) && !nonblocking && GetLastError() == 10035) SetLastError(10060);
    if (rearm) {
        enter_endpoints();
        if (s->handle == h) s->watch.armed |= (s->watch.interest & rearm);
        leave_endpoints();
    }
    return status;
}

#ifndef _M_IX86
IMPORT void Sleep(unsigned);
static uint8_t accept_lock;
static void discard_accepts(void);
static int transfer_cancel(Socket, const uintptr_t *, int);
static void enter_accept(void) {
    while (__atomic_test_and_set(&accept_lock, __ATOMIC_ACQUIRE)) Sleep(0);
}
static void leave_accept(void) { __atomic_clear(&accept_lock, __ATOMIC_RELEASE); }
#else
static void discard_accepts(void) {}
static void transfer_cancel(Socket h, const uintptr_t *ov, int silent) { (void)h, (void)ov, (void)silent; }
static void enter_accept(void) {}
static void leave_accept(void) {}
#endif

static void close_endpoints(void) {
    enter_accept();
    discard_accepts();
    transfer_cancel(0, NULL, 1);
    unsigned pending[SOCKET_COUNT], n = 0;
    enter_endpoints();
    for (unsigned i = 0; i < SOCKET_COUNT; ++i) {
        if (!endpoints[i].handle) continue;
        if (endpoints[i].fd != UINT32_MAX) pending[n++] = endpoints[i].fd;
        endpoints[i].handle = 0;
    }
    leave_endpoints();
    leave_accept();
    while (n) inet_call(3, pending[--n], 0, 0, 0, 0);
}

Socket API socket(int family, int kind, int protocol) {
    if (!__atomic_load_n(&references, __ATOMIC_RELAXED)) return socket_error(WSANOTINITIALISED);
    if (family != INET) return socket_error(WSAEAFNOSUPPORT);
    if (kind != STREAM && kind != DGRAM) return socket_error(WSAESOCKTNOSUPPORT);
    if (protocol && protocol != (kind == STREAM ? TCP : UDP)) return socket_error(WSAEPROTONOSUPPORT);
    Socket h = publish_socket(inet_call(23, 0, kind, protocol, 0, 0), kind);
    if (h == UINTPTR_MAX || kind != STREAM) return h;
    enter_endpoints();
    Endpoint *s = &endpoints[h & (SOCKET_COUNT - 1)];
    if (s->handle == h) s->idle = 1;
    leave_endpoints();
    return h;
}

// Default provider only. Tagged process-local handles cannot be inherited.
// Overlapped extension calls complete inline through complete_io below.
Socket API WSASocketA(int family, int kind, int protocol, const void *info, unsigned group,
                      unsigned flags) {
    enum { OVERLAPPED_IO = 1, NO_HANDLE_INHERIT = 0x80 };
    if (!__atomic_load_n(&references, __ATOMIC_RELAXED)) return socket_error(WSANOTINITIALISED);
    if (info || group || (flags & ~(OVERLAPPED_IO | NO_HANDLE_INHERIT))) return socket_error(10045);
    return socket(family, kind, protocol);
}

Socket API WSASocketW(int family, int kind, int protocol, const void *info, unsigned group,
                      unsigned flags) {
    return WSASocketA(family, kind, protocol, info, group, flags);
}

int API closesocket(Socket h) {
    enter_accept();
    int result = socket_op(h, 3, 0, 0, 0, 0);
    if (!result) transfer_cancel(h, NULL, 0);
    leave_accept();
    return result;
}
int API bind(Socket h, const void *addr, int len) {
    return socket_op(h, 2, (uintptr_t)addr, len, 0, 0);
}
int API connect(Socket h, const void *addr, int len) {
    return socket_op(h, 4, (uintptr_t)addr, len, 0, 0);
}
// No protocol here carries user data or a quality of service on connect.
int API WSAConnect(Socket h, const void *addr, int len, const void *caller, void *callee,
                   const void *quality, const void *group) {
    (void)quality; (void)group;
    if (caller || callee) return socket_error(10045);
    return connect(h, addr, len);
}
int API listen(Socket h, int backlog) {
    return socket_op(h, 13, backlog > 0 ? backlog : 1, 0, 0, 0);
}
static void inherit_window(Socket listener, Socket made);
Socket API accept(Socket h, void *addr, int *len) {
    Socket made = publish_socket(socket_op(h, 1, (uintptr_t)addr, (uintptr_t)len, 0, 0), STREAM);
    if (made != UINTPTR_MAX) inherit_window(h, made);
    return made;
}
int API getpeername(Socket h, void *addr, int *len) {
    return socket_op(h, 5, (uintptr_t)addr, (uintptr_t)len, 0, 0);
}
int API getsockname(Socket h, void *addr, int *len) {
    return socket_op(h, 6, (uintptr_t)addr, (uintptr_t)len, 0, 0);
}
// Winsock SOL_SOCKET and option numbers differ from the native adapter.
static unsigned socket_option(int level, int name, int write) {
    if (level == TCP && name == 1) return 1; // TCP_NODELAY
    if (level != 0xffff) return 0;
    if (name == 4) return 2; // SO_REUSEADDR
    if (name == 8) return 9; // SO_KEEPALIVE
    if (name == 0x20) return 6; // SO_BROADCAST, datagrams only
    if (name == 0x1001) return 7; // SO_SNDBUF
    if (name == 0x1002) return 8; // SO_RCVBUF, writable for datagrams only
    if (!write && name == 0x1007) return 4; // SO_ERROR
    return 0;
}

// SO_RCVTIMEO and SO_SNDTIMEO: milliseconds here, a timeval natively.
static int timeout_side(int level, int name) {
    return level == 0xffff && (name == 0x1006 || name == 0x1005) ? name == 0x1005 : -1;
}

// Switches may come as a single byte too, the documented BOOL is not needed.
static int switch_value(const void *value, int len, int *out) {
    if (!value || len < 1) return 0;
    if (len < 4) *out = *(const uint8_t *)value;
    else __builtin_memcpy(out, value, 4);
    return 1;
}

int API getsockopt(Socket h, int level, int name, void *value, int *len);
int API setsockopt(Socket h, int level, int name, const void *value, int len) {
    if (level == 0xffff && name == ~4) { // SO_EXCLUSIVEADDRUSE
        int enabled;
        if (!switch_value(value, len, &enabled)) return socket_error(WSAEFAULT);
        return socket_op(h, 26, 1, !!enabled, 0, 0);
    }
    // SO_UPDATE_ACCEPT_CONTEXT and SO_UPDATE_CONNECT_CONTEXT: a socket from
    // AcceptEx or ConnectEx is complete from the start.
    if (level == 0xffff && (name == 0x700b || name == 0x7010)) {
        int error, size = sizeof error;
        return getsockopt(h, 0xffff, 0x1007, &error, &size);
    }
    // SO_LINGER off: closing returns at once and still sends the rest.
    if (level == 0xffff && name == 0x80) {
        if (!value || len < 4) return socket_error(WSAEFAULT);
        return *(const uint16_t *)value ? socket_error(10042) : 0;
    }
    int side = timeout_side(level, name);
    if (side >= 0) {
        if (!value || len < 4) return socket_error(WSAEFAULT);
        int ms;
        __builtin_memcpy(&ms, value, 4);
        intptr_t time[2] = {(unsigned)ms / 1000, (unsigned)ms % 1000 * 1000};
        return socket_op(h, 21, 1, 20 + side, (uintptr_t)time, sizeof time);
    }
    unsigned option = socket_option(level, name, 1);
    if (!option) return socket_error(10042);
    int number;
    if (!switch_value(value, len, &number) || (len < 4 && (name == 0x1001 || name == 0x1002)))
        return socket_error(WSAEFAULT);
    return socket_op(h, 21, level == TCP ? TCP : 1, option, (uintptr_t)&number, 4);
}

int API getsockopt(Socket h, int level, int name, void *value, int *len) {
    if (level == 0xffff && name == 0x1008) { // SO_TYPE, GLib tells sockets from files with it
        if (!value || !len || *len < 4) return socket_error(WSAEFAULT);
        enter_endpoints();
        const Endpoint *s = &endpoints[h & (SOCKET_COUNT - 1)];
        const int kind = h && h == s->handle ? s->kind : 0;
        leave_endpoints();
        if (!kind) return socket_error(10038);
        __builtin_memcpy(value, &kind, 4);
        *len = 4;
        return 0;
    }
    if (level == 0xffff && name == ~4) {
        if (!value || !len || *len < 4) return socket_error(WSAEFAULT);
        int enabled = socket_op(h, 26, 0, 0, 0, 0);
        if (enabled < 0) return -1;
        __builtin_memcpy(value, &enabled, 4);
        *len = 4;
        return 0;
    }
    int side = timeout_side(level, name);
    if (side >= 0) {
        if (!value || !len || *len < 4) return socket_error(WSAEFAULT);
        intptr_t time[2] = {0, 0};
        int size = sizeof time;
        if (socket_op(h, 7, 1, 20 + side, (uintptr_t)time, (uintptr_t)&size)) return -1;
        int ms = (int)(time[0] * 1000 + time[1] / 1000);
        __builtin_memcpy(value, &ms, 4);
        *len = 4;
        return 0;
    }
    unsigned option = socket_option(level, name, 0);
    if (!option) return socket_error(10042);
    if (!value || !len || *len < 4) return socket_error(WSAEFAULT);
    int status = socket_op(h, 7, level == TCP ? TCP : 1, option, (uintptr_t)value, (uintptr_t)len);
    if (!status && name == 0x1007) {
        int error;
        __builtin_memcpy(&error, value, 4);
        if (error) {
            error = wsa_errno(error);
            __builtin_memcpy(value, &error, 4);
        }
    }
    return status;
}

int API shutdown(Socket h, int how) { return socket_op(h, 22, how, 0, 0, 0); }
int API ioctlsocket(Socket h, unsigned cmd, unsigned *value) {
    if (cmd == 0x4004667f) // FIONREAD
        return socket_op(h, cmd, (uintptr_t)value, 0, 0, 0);
    if (cmd != 0x8004667e) return socket_error(WSAEINVAL); // FIONBIO
    if (!value) return socket_error(WSAEFAULT);
    return socket_op(h, 12, *value, 0, 0, 0);
}
// Extensions can complete inline. A successful call records the actual
// byte count and publishes it before waking the OVERLAPPED event.
int API send(Socket, const void *, int, int);
IMPORT int API SetEvent(uintptr_t);
#ifndef _M_IX86
IMPORT int PostQueuedCompletionStatus(Socket, unsigned, uintptr_t, uintptr_t);
// Called by the process dispatcher while its port lock is held. Never
// call back into the dispatcher under the endpoint lock.
// Single-endpoint readiness for the AFD completion dispatcher. Keep the
// endpoint generation pinned until the nonblocking readiness sample returns.
int WxePollSocket(Socket h, unsigned events, unsigned pump) {
    enter_endpoints();
    Endpoint *s = &endpoints[h & (SOCKET_COUNT - 1)];
    if (!h || h != s->handle || s->fd == UINT32_MAX) { leave_endpoints(); return -1; }
    unsigned interest = (events & 0x89 ? 1 : 0) | (events & 4);
    int status = inet_call(18, s->fd, interest, pump, 0, 0);
    int listening = s->listening;
    leave_endpoints();
    if (status < 0) return -1;
    unsigned ready = (status & 1 ? listening ? 0x80 : 1 : 0) |
                     (status & 4 ? 4 : 0) | (status & 16 ? 8 : 0) |
                     (status & 8 ? 0x110 : 0);
    return ready & events;
}

unsigned WxeSocketCompletionModes(Socket h, unsigned modes) {
    enter_endpoints();
    Endpoint *s = &endpoints[h & (SOCKET_COUNT - 1)];
    unsigned error = !h || h != s->handle ? 6 : 0;
    // The provider uses explicit OVERLAPPED events only. There is no
    // implicit file-object event to signal when the second bit is set.
    if (!error) s->modes |= modes;
    leave_endpoints();
    return error;
}

unsigned WxeBindCompletionPort(Socket h, Socket port, uintptr_t key) {
    enter_endpoints();
    Endpoint *s = &endpoints[h & (SOCKET_COUNT - 1)];
    unsigned error = !h || h != s->handle ? 6 : s->port ? 87 : 0;
    if (!error) {
        s->port = port;
        s->key = key;
    }
    leave_endpoints();
    return error;
}
#endif
static int complete_io(Socket h, uintptr_t *overlap, unsigned bytes) {
    (void)h;
    if (overlap) {
        uintptr_t tag = overlap[2 + 8 / sizeof(uintptr_t)];
#ifndef _M_IX86
        enter_endpoints();
        Endpoint endpoint = endpoints[h & (SOCKET_COUNT - 1)];
        leave_endpoints();
#endif
        overlap[1] = bytes;
        __atomic_store_n(overlap, 0, __ATOMIC_RELEASE);
        uintptr_t event = tag & ~(uintptr_t)1;
        if (event && !SetEvent(event)) return 0;
#ifndef _M_IX86
        if (!(tag & 1) && !(endpoint.modes & 1) && endpoint.handle == h && endpoint.port)
            return PostQueuedCompletionStatus(endpoint.port, bytes, endpoint.key, (uintptr_t)overlap);
#endif
    }
    return 1;
}

static int tcp_endpoint(Socket h) {
    enter_endpoints();
    Endpoint s = endpoints[h & (SOCKET_COUNT - 1)];
    leave_endpoints();
    if (!h || h != s.handle) return !socket_error(10038);
    if (s.kind != STREAM) return !socket_error(10045);
    return s.nonblock ? 2 : 1;
}

#ifndef _M_IX86
static int transfer_connect(Socket, const void *, int, const void *, unsigned, uintptr_t *);
#endif
static int API connect_ex(Socket h, const void *addr, int size, const void *data, unsigned count,
                          unsigned *sent, uintptr_t *overlap) {
    if (!overlap || (count && !data)) return !socket_error(WSAEFAULT);
    int mode = tcp_endpoint(h);
    if (!mode) return 0;
    unsigned local[4];
    int length = sizeof(local);
    if (getsockname(h, local, &length)) return 0;
    if (!(local[0] >> 16)) return !socket_error(WSAEINVAL);
#ifdef _M_IX86
    if (mode == 2) return !socket_error(10045);
#else
    if (mode == 2) return transfer_connect(h, addr, size, data, count, overlap);
#endif
    if (connect(h, addr, size)) return 0;
    unsigned done = 0;
    while (done < count) {
        int n = send(h, (const uint8_t *)data + done, count - done, 0);
        if (n <= 0) return 0;
        done += n;
    }
    if (sent) *sent = done;
    return complete_io(h, overlap, done);
}

static int API disconnect_ex(Socket h, uintptr_t *overlap, unsigned flags, unsigned reserved) {
    if (reserved || (flags & ~2u)) return !socket_error(WSAEINVAL);
    int mode = tcp_endpoint(h);
    if (!mode) return 0;
    unsigned remote[4];
    int length = sizeof(remote);
    if (getpeername(h, remote, &length)) return 0;
    int replacement = -1;
    if ((flags & 2) && (replacement = inet_call(23, 0, STREAM, TCP, 0, 0)) < 0)
        return 0;
    if (mode == 2 && replacement >= 0) inet_call(12, replacement, 1, 0, 0, 0);
    // TF_REUSE_SOCKET retains the SOCKET identity but starts with a new
    // unbound TCP endpoint. Otherwise only closesocket remains valid.
    enter_endpoints();
    Endpoint *s = &endpoints[h & (SOCKET_COUNT - 1)];
    unsigned old = h == s->handle ? s->fd : UINT32_MAX;
    if (old != UINT32_MAX) s->fd = replacement, s->idle = 0;
    leave_endpoints();
    if (old == UINT32_MAX) {
        if (replacement >= 0) inet_call(3, replacement, 0, 0, 0, 0);
        return !socket_error(10038);
    }
    if (inet_call(3, old, 0, 0, 0, 0)) return 0;
    return complete_io(h, overlap, 0);
}

#ifndef _M_IX86
IMPORT uintptr_t CreateThread(const void *, uintptr_t, unsigned (*)(void *), void *, unsigned, unsigned *);
IMPORT int CloseHandle(uintptr_t);
IMPORT int ResetEvent(uintptr_t);
#include "winsock_accept.h"
// IPv4 accepts with no initial read. The first 16 bytes of each
// provider-owned address slot are reserved, followed by a sockaddr_in.
static int accept_buffer(void *out, unsigned local, unsigned remote) {
    return out && local >= 32 && remote >= 32 &&
           (uintptr_t)out <= UINTPTR_MAX - local - remote;
}

int API WxeAcceptEx(Socket listener, Socket accepted, void *out, unsigned read,
                    unsigned local, unsigned remote, unsigned *received, uintptr_t *ov) {
    if (!ov || !received || !accept_buffer(out, local, remote))
        return !socket_error(WSAEFAULT);
    if (read) return !socket_error(10045);
    if (!__atomic_load_n(&references, __ATOMIC_RELAXED))
        return !socket_error(WSANOTINITIALISED);
    enter_endpoints();
    Endpoint server = endpoints[listener & (SOCKET_COUNT - 1)];
    Endpoint client = endpoints[accepted & (SOCKET_COUNT - 1)];
    leave_endpoints();
    if (!listener || listener != server.handle || !accepted || accepted != client.handle)
        return !socket_error(10038);
    if (server.kind != STREAM || client.kind != STREAM || accepted == listener)
        return !socket_error(WSAEINVAL);
    enter_accept();
    unsigned error = begin_accept((PendingAccept){listener, accepted, server.port, server.key, out, local, ov});
    leave_accept();
    if (error) return !socket_error(error);
    *received = 0;
    return complete_io(listener, ov, 0);
}

void API WxeGetAcceptExSockaddrs(void *out, unsigned read, unsigned local, unsigned remote,
                                void **here, int *here_len, void **peer, int *peer_len) {
    if (!here || !here_len || !peer || !peer_len) return;
    if (read || !accept_buffer(out, local, remote)) {
        *here = *peer = NULL;
        *here_len = *peer_len = 0;
        return;
    }
    *here = (uint8_t *)out + 16;
    *peer = (uint8_t *)out + local + 16;
    *here_len = *peer_len = 16;
}
#endif

static int extension(Socket h, const void *input, unsigned in_size, void *output,
                     unsigned out_size, unsigned *bytes) {
    static const unsigned ids[][4] = {
        {0x25a207b9, 0x4660ddf3, 0xe576e98e, 0x3e06748c},
        {0x7fda2e11, 0x436f8630, 0x36f531a0, 0x57c1eea6},
#ifndef _M_IX86
        {0xb5367df1, 0x11cfcbac, 0x8000ca95, 0x92a1485f},
        {0xb5367df2, 0x11cfcbac, 0x8000ca95, 0x92a1485f},
#endif
    };
    if (!input || in_size != 16 || !output || out_size < sizeof(uintptr_t))
        return socket_error(WSAEFAULT);
    enter_endpoints();
    int valid = h && endpoints[h & (SOCKET_COUNT - 1)].handle == h;
    leave_endpoints();
    if (!valid) return socket_error(10038);
    unsigned guid[4];
    __builtin_memcpy(guid, input, sizeof guid);
    static const uintptr_t functions[] = {
        (uintptr_t)connect_ex, (uintptr_t)disconnect_ex,
#ifndef _M_IX86
        (uintptr_t)WxeAcceptEx, (uintptr_t)WxeGetAcceptExSockaddrs,
#endif
    };
    for (unsigned i = 0; i < sizeof ids / sizeof ids[0]; ++i) {
        if (guid[0] != ids[i][0] || guid[1] != ids[i][1] ||
            guid[2] != ids[i][2] || guid[3] != ids[i][3]) continue;
        uintptr_t fn = functions[i];
        __builtin_memcpy(output, &fn, sizeof(fn));
        *bytes = sizeof(fn);
        return 0;
    }
    return socket_error(10045);
}

IMPORT void API Sleep(unsigned);
#ifdef _M_IX86
#define WxeNetworkInfo(cmd, out) wxe_call(0x2ae, cmd, (uintptr_t)(out), 0, 0)
#else
IMPORT unsigned WxeNetworkInfo(unsigned, void *);
#endif
static unsigned current_address(void) {
    uint8_t live[24];
    unsigned address = 0;
    if (!WxeNetworkInfo(0, live)) __builtin_memcpy(&address, live, 4);
    return address;
}
// Completes when the local address changes. A nonblocking socket reports
// WSAEWOULDBLOCK and later records FD_ADDRESS_LIST_CHANGE.
static int address_change(Socket h) {
    unsigned address = current_address();
    enter_endpoints();
    Endpoint *s = &endpoints[h & (SOCKET_COUNT - 1)];
    int valid = h && s->handle == h, nonblock = s->nonblock;
    if (valid && nonblock) {
        s->address = address;
        s->watch.armed |= s->watch.interest & FD_ADDRESS_LIST_CHANGE;
    }
    leave_endpoints();
    if (!valid) return socket_error(10038);
    if (nonblock) return socket_error(10035);
    while (current_address() == address) {
        Sleep(250);
        enter_endpoints();
        valid = s->handle == h;
        leave_endpoints();
        if (!valid) return socket_error(10004); // WSAEINTR
    }
    return 0;
}

int API WSAIoctl(Socket h, unsigned code, void *input, unsigned in_size,
                 void *output, unsigned out_size, unsigned *bytes, void *overlapped, void *callback) {
    if (overlapped || callback) return socket_error(10045);
    if (!bytes) return socket_error(WSAEFAULT);
    *bytes = 0;
#ifndef _M_IX86
    if (code == 0x48000022) { // SIO_BASE_HANDLE, no layered socket providers.
        if (!output || out_size < sizeof h) return socket_error(WSAEFAULT);
        if (WxePollSocket(h, 0, 0) < 0) return socket_error(10038);
        __builtin_memcpy(output, &h, sizeof h);
        *bytes = sizeof h;
        return 0;
    }
#endif
    if (code == 0x28000017) return address_change(h); // SIO_ADDRESS_LIST_CHANGE
    if (code == 0x98000004) { // SIO_KEEPALIVE_VALS
        unsigned values[3];
        if (!input || in_size < sizeof values) return socket_error(WSAEFAULT);
        __builtin_memcpy(values, input, sizeof values);
        return socket_op(h, 24, values[0], values[1], values[2], 0);
    }
    if (code == 0xc8000006) // SIO_GET_EXTENSION_FUNCTION_POINTER
        return extension(h, input, in_size, output, out_size, bytes);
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
    enum { PEEK = 2 };
    if (flags & ~PEEK) return socket_error(10045);
    return socket_op(h, flags ? 27 : 17, (uintptr_t)data, n, (uintptr_t)addr, (uintptr_t)len);
}
int API recv(Socket h, void *data, int n, int flags) {
    return recvfrom(h, data, n, flags, NULL, NULL);
}
unsigned API htonl(unsigned x) { return __builtin_bswap32(x); }
unsigned API ntohl(unsigned x) { return __builtin_bswap32(x); }
uint16_t API htons(uint16_t x) { return __builtin_bswap16(x); }
uint16_t API ntohs(uint16_t x) { return __builtin_bswap16(x); }

// Winsock fd_set is a count followed by SOCKETs. Its first select
// argument is ignored. One readiness sample per distinct handle keeps
// write and exception results consistent across connection transitions.
typedef struct { unsigned count; Socket items[]; } SocketSet;
#ifdef _M_IX86
extern unsigned API GetTickCount(void);
#else
// select() timeouts are in milliseconds. The performance counter uses 100 ns.
IMPORT int QueryPerformanceCounter(uint64_t *);
static unsigned GetTickCount(void) {
    uint64_t ticks = 0;
    QueryPerformanceCounter(&ticks);
    return (unsigned)(ticks / 10000);
}
#endif
IMPORT void API Sleep(unsigned);
int API select(int ignored, SocketSet *readable, SocketSet *writable, SocketSet *errors,
               const int *timeval) {
    (void)ignored;
    if (!__atomic_load_n(&references, __ATOMIC_RELAXED)) return socket_error(WSANOTINITIALISED);
    unsigned timeout = 0;
    if (timeval) {
        if (timeval[0] < 0 || timeval[1] < 0 || timeval[1] >= 1000000)
            return socket_error(WSAEINVAL);
        unsigned ms = ((unsigned)timeval[1] + 999) / 1000;
        timeout = (unsigned)timeval[0] > (INT32_MAX - ms) / 1000
            ? INT32_MAX : (unsigned)timeval[0] * 1000 + ms;
    }
    SocketSet *sets[] = {readable, writable, errors};
    struct { Socket h; unsigned interest, ready; } entries[SOCKET_COUNT];
    unsigned count = 0;
    for (unsigned s = 0; s < 3; ++s) {
        if (!sets[s]) continue;
        if (sets[s]->count > SOCKET_COUNT) return socket_error(WSAEINVAL);
        for (unsigned i = 0; i < sets[s]->count; ++i) {
            Socket h = sets[s]->items[i];
            unsigned j = 0;
            while (j < count && entries[j].h != h) ++j;
            if (j == count) {
                if (count == SOCKET_COUNT) return socket_error(10038);
                entries[count].h = h;
                entries[count++].interest = 0;
            }
            entries[j].interest |= 1u << s;
        }
    }
    if (!count) return socket_error(WSAEINVAL);
    unsigned start = GetTickCount();
    for (;;) {
        unsigned any = 0;
        for (unsigned i = 0; i < count; ++i) {
            unsigned mask = entries[i].interest;
            unsigned events = (mask & 1) | ((mask & 2) << 1);
            int result = socket_op(entries[i].h, 18, events, i == 0, 0, 0);
            if (result < 0) return -1;
            // EOF is readable. A failed connect belongs in exceptfds,
            // even though poll also reports the socket as writable.
            unsigned ready = (result & (1 | 16) ? 1 : 0) |
                             (result & 8 ? 4 : result & 4 ? 2 : 0);
            any |= entries[i].ready = ready & mask;
        }
        unsigned elapsed = GetTickCount() - start;
        if (any || (timeval && elapsed >= timeout)) break;
        Sleep(timeval && timeout - elapsed < 4 ? timeout - elapsed : 4);
    }
    int total = 0;
    for (unsigned s = 0; s < 3; ++s) {
        if (!sets[s]) continue;
        unsigned n = 0;
        for (unsigned i = 0; i < count; ++i)
            if (entries[i].ready & (1u << s)) sets[s]->items[n++] = entries[i].h;
        sets[s]->count = n;
        total += n;
    }
    return total;
}

// FD_ISSET examines the caller's set, including handles that have since
// been closed. It does not sample the endpoint again.
int API __WSAFDIsSet(Socket h, const SocketSet *set) {
    if (!set) return 0;
    for (unsigned i = 0; i < set->count; ++i)
        if (set->items[i] == h) return 1;
    return 0;
}

// Scatter forms on sockets that complete at once.
typedef struct {
    unsigned length;
    char *data;
} WsaBuffer;
static int gather(Socket h, WsaBuffer *b, unsigned n, unsigned *done, unsigned *flags, void *addr, int *len,
                  const void *overlap, int write) {
    unsigned total = 0;
    if (overlap) return socket_error(10045); // WSAEOPNOTSUPP
    if (!b || !n || !done) return socket_error(WSAEFAULT);
    for (unsigned i = 0; i < n; ++i) {
        // Once there is a result, no further buffer may block.
        if (i && !write && socket_op(h, 18, 1, 1, 0, 0) <= 0) break;
        int got = write ? sendto(h, b[i].data, (int)b[i].length, (int)*flags, addr, len ? *len : 0)
                        : recvfrom(h, b[i].data, (int)b[i].length, (int)*flags, addr, len);
        if (got < 0) {
            if (!total) return -1;
            break; // The bytes so far are the result.
        }
        total += (unsigned)got;
        // A datagram fills one buffer only.
        if ((unsigned)got < b[i].length || addr) break;
    }
    *done = total;
    return 0;
}
#ifndef _M_IX86
#include "winsock_transfer.h"
#define OVERLAPPED_FORM(...) if (overlap) return transfer(__VA_ARGS__)
#else
#define OVERLAPPED_FORM(...) (void)routine
#endif
int API WSASend(Socket h, WsaBuffer *b, unsigned n, unsigned *done, unsigned flags, const void *overlap, void *routine) {
    OVERLAPPED_FORM(h, b, n, done, &flags, NULL, NULL, (uintptr_t *)overlap, routine, 1);
    return gather(h, b, n, done, &flags, NULL, NULL, overlap, 1);
}
int API WSASendTo(Socket h, WsaBuffer *b, unsigned n, unsigned *done, unsigned flags, const void *addr, int len,
                  const void *overlap, void *routine) {
    OVERLAPPED_FORM(h, b, n, done, &flags, (void *)addr, &len, (uintptr_t *)overlap, routine, 1);
    if (n > 1) return socket_error(10045);
    return gather(h, b, n, done, &flags, (void *)addr, &len, overlap, 1);
}
int API WSARecv(Socket h, WsaBuffer *b, unsigned n, unsigned *done, unsigned *flags, const void *overlap, void *routine) {
    if (!flags) return socket_error(WSAEFAULT);
    OVERLAPPED_FORM(h, b, n, done, flags, NULL, NULL, (uintptr_t *)overlap, routine, 0);
    return gather(h, b, n, done, flags, NULL, NULL, overlap, 0);
}
int API WSARecvFrom(Socket h, WsaBuffer *b, unsigned n, unsigned *done, unsigned *flags, void *addr, int *len,
                    const void *overlap, void *routine) {
    if (!flags) return socket_error(WSAEFAULT);
    OVERLAPPED_FORM(h, b, n, done, flags, addr, len, (uintptr_t *)overlap, routine, 0);
    if (n > 1) return socket_error(10045);
    return gather(h, b, n, done, flags, addr, len, overlap, 0);
}
