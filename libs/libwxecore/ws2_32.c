// SPDX-License-Identifier: MIT
// Winsock startup and address APIs. All lifetime state lives in
// the PE process. The kernel supplies DNS and the anyOS hosts table.
#include <stdint.h>
#include <stddef.h>

#if defined(_M_IX86)
// PE32 links directly against the WXE32 runtime.
#define IMPORT
#define API __stdcall
#elif defined(WXE_HOST_TEST)
#define IMPORT
#define API
#else
#define IMPORT __declspec(dllimport)
#define API
#endif
IMPORT unsigned API GetLastError(void);
IMPORT void API SetLastError(unsigned);
IMPORT uintptr_t API GetProcessHeap(void);
IMPORT void *API HeapAlloc(uintptr_t, unsigned, size_t);
IMPORT int API HeapFree(uintptr_t, unsigned, void *);
IMPORT int API WxeLookupAddress(const char *, unsigned, uint8_t *);

typedef uint16_t Unit;
enum {
    INET = 2,
    INET6 = 23,
    STREAM = 1,
    DGRAM = 2,
    TCP = 6,
    UDP = 17,
    PASSIVE = 1,
    CANONNAME = 2,
    NUMERICHOST = 4,
    NUMERICSERV = 8,
    INVALID_PARAMETER = 87,
    NO_MEMORY = 8,
    WSAEFAULT = 10014,
    WSAEINVAL = 10022,
    WSAEPROTONOSUPPORT = 10043,
    WSAESOCKTNOSUPPORT = 10044,
    WSAEAFNOSUPPORT = 10047,
    WSAVERNOTSUPPORTED = 10092,
    WSANOTINITIALISED = 10093,
    WSATYPE_NOT_FOUND = 10109,
    WSAHOST_NOT_FOUND = 11001,
    WSAEPROCLIM = 10067
};
struct Startup {
    uint16_t version, high;
#if defined(_M_IX86)
    char description[257], status[129];
    uint16_t max_sockets, max_datagram;
    char *vendor;
#else
    uint16_t max_sockets, max_datagram;
    char *vendor;
    char description[257], status[129];
#endif
};
struct Info {
    int flags, family, type, protocol;
    size_t len;
    Unit *canon;
    uint8_t *addr;
    struct Info *next;
};
#if defined(_M_IX86)
_Static_assert(sizeof(struct Startup) == 400 && offsetof(struct Startup, vendor) == 396,
               "WSADATA32");
_Static_assert(sizeof(struct Info) == 32, "ADDRINFOW32");
#else
_Static_assert(sizeof(struct Startup) == 408 && offsetof(struct Startup, vendor) == 8, "WSADATA64");
_Static_assert(sizeof(struct Info) == 48, "ADDRINFOW64");
#endif
static unsigned references;
#ifndef WXE_HOST_TEST
#include "win32/winsock32.h"
#endif

#ifndef WXE_HOST_TEST
// Winsock events are ordinary unnamed manual-reset events. Keep the handle
// pointer-sized so socket and non-socket waiters can share the dispatcher.
IMPORT uintptr_t API CreateEventW(void *, int, int, const Unit *);
IMPORT int API ResetEvent(uintptr_t);
IMPORT int API CloseHandle(uintptr_t);
IMPORT unsigned API WaitForMultipleObjectsEx(unsigned, const uintptr_t *, int, unsigned, int);
IMPORT uintptr_t API CreateThread(const void *, uintptr_t, unsigned (API *)(void *), void *, unsigned, unsigned *);

uintptr_t API WSACreateEvent(void) {
    if (!__atomic_load_n(&references, __ATOMIC_RELAXED)) {
        SetLastError(WSANOTINITIALISED);
        return 0;
    }
    return CreateEventW(NULL, 1, 0, NULL);
}

int API WSASetEvent(uintptr_t event) { return SetEvent(event); }
int API WSAResetEvent(uintptr_t event) { return ResetEvent(event); }
int API WSACloseEvent(uintptr_t event) {
    enter_endpoints();
    for (unsigned i = 0; i < SOCKET_COUNT; ++i)
        if (endpoints[i].watch.event == event) endpoints[i].watch = (NetworkWatch){0};
    leave_endpoints();
    return CloseHandle(event);
}

static int post_message(uintptr_t window, unsigned message, uintptr_t wide, intptr_t extra);
// Tells the program about new events: one signal for all, or a message for each.
static void report_events(Endpoint *s, unsigned bits) {
    NetworkWatch *w = &s->watch;
    if (w->event != WINDOW_EVENT) {
        w->record.mask |= bits;
        SetEvent(w->event);
        return;
    }
    for (unsigned i = 0; i < 10; ++i)
        if (bits >> i & 1)
            post_message(w->window, w->message, s->handle, (intptr_t)((unsigned)w->record.errors[i] << 16 | 1u << i));
    w->record = (NetworkEvents){0};
}

// Called with the socket generation pinned. The kernel reports hangup
// after buffered bytes drain, so EOF cannot create a spurious FD_READ.
static void sample_network(Endpoint *s) {
    NetworkWatch *w = &s->watch;
    unsigned armed = w->armed;
    if ((armed & FD_ADDRESS_LIST_CHANGE) && s->address && current_address() != s->address) {
        w->armed &= ~FD_ADDRESS_LIST_CHANGE;
        report_events(s, FD_ADDRESS_LIST_CHANGE);
    }
    armed &= ~FD_ADDRESS_LIST_CHANGE;
    // The kernel reports a stream without a connection as hung up. Programs
    // select events before they connect; that is no event for them.
    if (!armed || s->idle) return;
    unsigned interest = (armed & (FD_READ | FD_CLOSE | FD_ACCEPT) ? 1 : 0) |
                        (armed & (FD_WRITE | FD_CONNECT) ? 4 : 0);
    int status = inet_call(18, s->fd, interest, 1, 0, 0);
    unsigned bits = 0;
    if (status < 0 || (status & 8)) {
        if (armed & FD_CONNECT) {
            bits = FD_CONNECT;
            w->record.errors[4] = 10061;
        } else if (armed & FD_CLOSE) {
            bits = FD_CLOSE;
            w->record.errors[5] = 10054;
        }
    } else {
        if (status & 16) bits |= FD_CLOSE;
        else if (status & 1) bits |= s->listening ? FD_ACCEPT : FD_READ;
        if (status & 4) bits |= FD_WRITE | FD_CONNECT;
    }
    bits &= armed;
    if (!bits) return;
    w->armed &= ~bits;
    report_events(s, bits);
}

// The event may be waited for with any wait function. One worker samples the
// selected sockets while there are any.
static int watching_events;
static unsigned API watch_worker(void *arg) {
    (void)arg;
    for (;;) {
        unsigned armed = 0, selected = 0;
        enter_endpoints();
        for (unsigned i = 0; i < SOCKET_COUNT; ++i) {
            Endpoint *s = &endpoints[i];
            if (!s->handle || !s->watch.event || s->fd == UINT32_MAX) continue;
            sample_network(s);
            selected = 1;
            armed |= s->watch.armed;
        }
        if (!selected) watching_events = 0;
        leave_endpoints();
        if (!selected) return 0;
        Sleep(armed & ~FD_ADDRESS_LIST_CHANGE ? 8 : 64);
    }
}
static void watch_events(void) {
    enter_endpoints();
    int start = !watching_events;
    watching_events = 1;
    leave_endpoints();
    if (!start) return;
    uintptr_t thread = CreateThread(NULL, 0, watch_worker, NULL, 0, NULL);
    if (thread) {
        CloseHandle(thread);
        return;
    }
    enter_endpoints();
    watching_events = 0;
    leave_endpoints();
}

static int select_events(Socket h, uintptr_t event, uintptr_t window, unsigned message, unsigned mask) {
    if (!__atomic_load_n(&references, __ATOMIC_RELAXED)) return socket_error(WSANOTINITIALISED);
    if ((mask && !event) || (mask & ~(FD_READ | FD_WRITE | FD_ACCEPT | FD_CONNECT | FD_CLOSE |
                                       FD_ADDRESS_LIST_CHANGE)))
        return socket_error(WSAEINVAL);
    enter_endpoints();
    Endpoint *s = &endpoints[h & (SOCKET_COUNT - 1)];
    if (!h || h != s->handle || s->fd == UINT32_MAX) {
        leave_endpoints();
        return socket_error(10038);
    }
    if (mask && !s->nonblock) {
        if (inet_call(12, s->fd, 1, 0, 0, 0)) {
            leave_endpoints();
            return -1;
        }
        s->nonblock = 1;
    }
    s->watch = (NetworkWatch){.event = mask ? event : 0, .window = window, .message = message,
                              .interest = mask, .armed = mask};
    leave_endpoints();
    if (mask) watch_events();
    return 0;
}
int API WSAEventSelect(Socket h, uintptr_t event, unsigned mask) { return select_events(h, event, 0, 0, mask); }

// A connection reports to the window of the socket that accepted it.
static void inherit_window(Socket listener, Socket made) {
    enter_endpoints();
    Endpoint *s = &endpoints[listener & (SOCKET_COUNT - 1)];
    NetworkWatch watch = s->handle == listener ? s->watch : (NetworkWatch){0};
    leave_endpoints();
    if (watch.event == WINDOW_EVENT)
        select_events(made, WINDOW_EVENT, watch.window, watch.message, watch.interest);
}

int API WSAEnumNetworkEvents(Socket h, uintptr_t event, NetworkEvents *out) {
    if (!__atomic_load_n(&references, __ATOMIC_RELAXED)) return socket_error(WSANOTINITIALISED);
    if (!out) return socket_error(WSAEFAULT);
    enter_endpoints();
    Endpoint *s = &endpoints[h & (SOCKET_COUNT - 1)];
    if (!h || h != s->handle) {
        leave_endpoints();
        return socket_error(10038);
    }
    sample_network(s);
    if (event && !ResetEvent(event)) {
        leave_endpoints();
        return -1;
    }
    *out = s->watch.record;
    s->watch.record = (NetworkEvents){0};
    leave_endpoints();
    return 0;
}

static int sample_selected(unsigned count, const uintptr_t *events) {
    int watching = 0;
    enter_endpoints();
    for (unsigned i = 0; i < SOCKET_COUNT; ++i) {
        Endpoint *s = &endpoints[i];
        if (!s->handle || !s->watch.event) continue;
        for (unsigned j = 0; j < count; ++j) {
            if (events[j] != s->watch.event) continue;
            sample_network(s);
            watching = 1;
            break;
        }
    }
    leave_endpoints();
    return watching;
}


unsigned API WSAWaitForMultipleEvents(unsigned count, const uintptr_t *events, int all,
                                  unsigned timeout, int alertable) {
    if (!__atomic_load_n(&references, __ATOMIC_RELAXED)) {
        SetLastError(WSANOTINITIALISED);
        return UINT32_MAX;
    }
    if (!count || count > 64 || !events) {
        SetLastError(WSAEINVAL);
        return UINT32_MAX;
    }
    unsigned start = GetTickCount();
    for (;;) {
        int watching = sample_selected(count, events);
        unsigned elapsed = GetTickCount() - start;
        unsigned left = timeout == UINT32_MAX ? timeout : elapsed < timeout ? timeout - elapsed : 0;
        unsigned slice = watching && left > 4 ? 4 : left;
        unsigned status = WaitForMultipleObjectsEx(count, events, all, slice, alertable);
        if (status != 258 || !watching || !left) return status;
    }
}
#endif

int API WSAGetLastError(void) { return (int)GetLastError(); }
void API WSASetLastError(int error) { SetLastError(error); }

int API WSAStartup(uint16_t requested, struct Startup *data) {
    unsigned major = requested & 255, minor = requested >> 8;
    if (!data)
        return WSAEFAULT;
    if (!major)
        return WSAVERNOTSUPPORTED;
    unsigned n = __atomic_load_n(&references, __ATOMIC_RELAXED);
    do {
        if (n == UINT32_MAX)
            return WSAEPROCLIM;
    } while (!__atomic_compare_exchange_n(&references, &n, n + 1, 0, __ATOMIC_RELAXED,
                                          __ATOMIC_RELAXED));
    // Volatile stores avoid a dependency on the caller's CRT memset.
    for (size_t i = 0; i < sizeof *data; i++)
        ((volatile uint8_t *)data)[i] = 0;
    data->high = 0x0202;
    if (major == 1)
        data->version = minor ? 0x0101 : 1;
    else
        data->version = major > 2 || minor > 2 ? data->high : requested;
    static const char description[] = "anyOS Winsock";
    static const char status[] = "Running";
    for (unsigned i = 0; i < sizeof description; i++)
        data->description[i] = description[i];
    for (unsigned i = 0; i < sizeof status; i++)
        data->status[i] = status[i];
    return 0;
}

int API WSACleanup(void) {
    unsigned n = __atomic_load_n(&references, __ATOMIC_RELAXED);
    do {
        if (!n) {
            SetLastError(WSANOTINITIALISED);
            return -1;
        }
    } while (!__atomic_compare_exchange_n(&references, &n, n - 1, 0, __ATOMIC_RELAXED,
                                          __ATOMIC_RELAXED));
#ifndef WXE_HOST_TEST
    if (n == 1) close_endpoints();
#endif
    return 0;
}

static Unit *digits(Unit *out, unsigned n, unsigned base) {
    if (n >= base)
        out = digits(out, n / base, base);
    *out++ = "0123456789abcdef"[n % base];
    return out;
}

static Unit *format4(Unit *out, const uint8_t *addr) {
    for (unsigned i = 0; i < 4; i++) {
        if (i)
            *out++ = '.';
        out = digits(out, addr[i], 10);
    }
    return out;
}

static Unit *format6(Unit *out, const uint8_t *addr) {
    // Compress only the longest run of at least two zero groups.
    unsigned start = 8, best = 1, run = 0;
    for (unsigned i = 0; i < 8; i++) {
        run = addr[2 * i] || addr[2 * i + 1] ? 0 : run + 1;
        if (run > best) {
            start = i + 1 - run;
            best = run;
        }
    }
    if (!start && best == 5 && addr[10] == 255 && addr[11] == 255) {
        const char *prefix = "::ffff:";
        while (*prefix)
            *out++ = *prefix++;
        return format4(out, addr + 12);
    }
    for (unsigned i = 0; i < 8;) {
        if (i == start) {
            *out++ = ':';
            *out++ = ':';
            i += best;
        } else {
            if (i && i != start + best)
                *out++ = ':';
            out = digits(out, (addr[2 * i] << 8) | addr[2 * i + 1], 16);
            i++;
        }
    }
    return out;
}

// InetNtopW works even before a process calls WSAStartup.
const Unit *API InetNtopW(int family, const uint8_t *addr, Unit *out, size_t cap) {
    if (family != INET && family != INET6) {
        SetLastError(WSAEAFNOSUPPORT);
        return NULL;
    }
    Unit value[46];
    if (addr && out) {
        Unit *end = family == INET ? format4(value, addr) : format6(value, addr);
        if ((size_t)(end - value) < cap) {
            *end = 0;
            for (Unit *p = value; p <= end; p++)
                out[p - value] = *p;
            return out;
        }
    }
    SetLastError(INVALID_PARAMETER);
    return NULL;
}

static int decimal(const Unit **s, unsigned limit, unsigned *out) {
    const Unit *p = *s;
    unsigned n = 0;
    while (*p >= '0' && *p <= '9') {
        unsigned digit = *p++ - '0';
        if (n > (limit - digit) / 10)
            return 0;
        n = n * 10 + digit;
    }
    if (p == *s)
        return 0;
    *s = p;
    *out = n;
    return 1;
}

static int parse4(const Unit *s, uint8_t *addr) {
    for (unsigned i = 0; i < 4; i++) {
        unsigned n;
        if (!decimal(&s, 255, &n))
            return 0;
        addr[i] = n;
        if (i < 3 && *s++ != '.')
            return 0;
    }
    return !*s;
}

static int parse6(const Unit *s, uint8_t *addr) {
    unsigned used = 0, gap = 16;
    if (*s == ':') {
        if (s[1] != ':')
            return 0;
        s += 2;
        gap = 0;
    }
    while (*s) {
        if (used == 16)
            return 0;
        const Unit *group = s;
        unsigned n = 0;
        for (; *s && *s != ':'; s++) {
            if (*s == '.') {
                if (used > 12 || !parse4(group, addr + used))
                    return 0;
                used += 4;
                goto expand;
            }
            if (s - group >= 4)
                return 0;
            n <<= 4;
            if (*s >= '0' && *s <= '9')
                n |= *s - '0';
            else if ((*s | 32) >= 'a' && (*s | 32) <= 'f')
                n |= (*s | 32) - 'a' + 10;
            else
                return 0;
        }
        if (group == s)
            return 0;
        addr[used++] = n >> 8;
        addr[used++] = n;
        if (!*s)
            break;
        s++;
        if (!*s)
            return 0;
        if (*s == ':') {
            if (gap != 16 || used == 16)
                return 0;
            gap = used;
            s++;
        }
    }
expand:
    if (gap == 16)
        return used == 16;
    if (used == 16)
        return 0;
    unsigned tail = 16;
    while (used > gap)
        addr[--tail] = addr[--used];
    while (tail > gap)
        addr[--tail] = 0;
    return 1;
}

static int is_name(const Unit *s, const char *name) {
    while (*name && *s && (*s | 32) == (unsigned)*name) {
        name++;
        s++;
    }
    return !*name && !*s;
}

static int port_number(const Unit *service, int flags, int protocol, unsigned *port) {
    if (!service)
        return 0;
    if (*service >= '0' && *service <= '9')
        return decimal(&service, 65535, port) && !*service ? 0 : WSATYPE_NOT_FOUND;
    if (flags & NUMERICSERV)
        return WSAHOST_NOT_FOUND;
    if (is_name(service, "domain"))
        *port = 53;
    else if (protocol != UDP && is_name(service, "http"))
        *port = 80;
    else if (protocol != UDP && is_name(service, "https"))
        *port = 443;
    else
        return WSATYPE_NOT_FOUND;
    return 0;
}

void API FreeAddrInfoW(struct Info *info) {
    while (info) {
        struct Info *next = info->next;
        HeapFree(GetProcessHeap(), 0, info);
        info = next;
    }
}

// One allocation holds ADDRINFOW, the aligned sockaddr and any canonical
// name. Both address families store the port in network byte order.
static struct Info *entry(int family, int type, int protocol, unsigned port, const uint8_t *addr,
                          const Unit *canon, size_t length) {
    size_t socklen = family == INET ? 16 : 28;
    size_t size = sizeof(struct Info) + socklen + (canon ? (length + 1) * 2 : 0);
    struct Info *item = HeapAlloc(GetProcessHeap(), 8 /* HEAP_ZERO_MEMORY */, size);
    if (!item)
        return NULL;
    item->type = type;
    item->protocol = protocol;
    item->family = family;
    item->len = socklen;
    item->addr = (uint8_t *)(item + 1);
    item->addr[0] = family;
    item->addr[2] = port >> 8;
    item->addr[3] = port;
    unsigned offset = family == INET ? 4 : 8;
    for (unsigned i = 0; i < (family == INET ? 4u : 16u); i++)
        item->addr[offset + i] = addr[i];
    if (canon) {
        item->canon = (Unit *)(item->addr + socklen);
        for (size_t i = 0; i <= length; i++)
            item->canon[i] = canon[i];
    }
    return item;
}

static int resolve(const Unit *node, const Unit *service, const struct Info *hints,
                   struct Info **result) {
    if (!result)
        return WSAEFAULT;
    *result = NULL;
    if (!__atomic_load_n(&references, __ATOMIC_RELAXED))
        return WSANOTINITIALISED;
    if (!node && !service)
        return WSAHOST_NOT_FOUND;
    int flags = hints ? hints->flags : 0;
    int family = hints ? hints->family : 0;
    int type = hints ? hints->type : 0;
    int protocol = hints ? hints->protocol : 0;
    if (flags & ~(PASSIVE | CANONNAME | NUMERICHOST | NUMERICSERV))
        return WSAEINVAL;
    if (family && family != INET && family != INET6)
        return WSAEAFNOSUPPORT;
    if (type && type != STREAM && type != DGRAM)
        return WSAESOCKTNOSUPPORT;
    if ((protocol && protocol != TCP && protocol != UDP) || (type == DGRAM && protocol == TCP) ||
        (type == STREAM && protocol == UDP))
        return WSAEPROTONOSUPPORT;
    if (type && !protocol)
        protocol = type == STREAM ? TCP : UDP;
    if (protocol && !type)
        type = protocol == TCP ? STREAM : DGRAM;
    unsigned port = 0;
    int error = port_number(service, flags, protocol, &port);
    if (error)
        return error;

    char host[255];
    size_t length = 0;
    uint8_t literal[16] = {0};
    int numeric = 0, local = !node;
    if (node) {
        while (node[length]) {
            if (length == sizeof host - 1 || node[length] > 127)
                return WSAHOST_NOT_FOUND;
            host[length] = (char)node[length];
            length++;
        }
        // Preserve an empty node for the namespace-local address query.
        // A DNS root label must not become that request after trimming.
        if (length == 1 && host[0] == '.')
            return WSAHOST_NOT_FOUND;
        host[length] = 0;
        if (length && host[length - 1] == '.')
            host[length - 1] = 0;
        if (parse4(node, literal))
            numeric = INET;
        else if (parse6(node, literal))
            numeric = INET6;
        else {
            if (flags & NUMERICHOST)
                return WSAHOST_NOT_FOUND;
            for (size_t i = 0; host[i]; i++) {
                char c = host[i];
                if (!((c >= 'a' && c <= 'z') || (c >= 'A' && c <= 'Z') || (c >= '0' && c <= '9') ||
                      c == '-' || c == '_' || c == '.'))
                    return WSAHOST_NOT_FOUND;
            }
            local = is_name(node, "localhost");
        }
    }

    struct Info **tail = result;
    error = WSAHOST_NOT_FOUND;
    const int families[] = {INET, INET6};
    for (int i = 0; i < 2; i++) {
        int f = families[i];
        if ((family && family != f) || (numeric && numeric != f))
            continue;
        uint8_t addr[16] = {0};
        if (local) {
            if (node || !(flags & PASSIVE)) {
                if (f == INET)
                    addr[0] = 127;
                addr[f == INET ? 3 : 15] = 1;
            }
        } else if (!numeric) {
            int rc = WxeLookupAddress(host, f, addr);
            if (rc) {
                error = rc;
                continue;
            }
        }
        const Unit *canon = (flags & CANONNAME) && !*result ? node : NULL;
        *tail = entry(f, type, protocol, port, numeric ? literal : addr, canon, length);
        if (!*tail) {
            FreeAddrInfoW(*result);
            *result = NULL;
            return NO_MEMORY;
        }
        tail = &(*tail)->next;
    }
    return *result ? 0 : error;
}

int API GetAddrInfoW(const Unit *node, const Unit *service, const struct Info *hints,
                     struct Info **result) {
    int status = resolve(node, service, hints, result);
    SetLastError(status);
    return status;
}

// The resolver accepts ASCII DNS labels, numeric addresses and service
// names. ADDRINFOA and ADDRINFOW have identical pointer and size fields.
static int widen_ascii(Unit *out, const char *input, size_t cap) {
    for (size_t i = 0; i < cap; ++i) {
        unsigned char c = input[i];
        if (c > 127) return 0;
        out[i] = c;
        if (!c) return 1;
    }
    return 0;
}

#ifndef _M_IX86
// Numeric conversion has no resolver or process startup dependency.
// Invalid text must leave the caller's address unchanged.
int API inet_pton(int family, const char *text, uint8_t *out) {
    if (family != INET && family != INET6) {
        SetLastError(WSAEAFNOSUPPORT);
        return -1;
    }
    if (!text || !out) {
        SetLastError(WSAEFAULT);
        return -1;
    }
    Unit input[46];
    uint8_t addr[16];
    if (!widen_ascii(input, text, 46) ||
        !(family == INET ? parse4(input, addr) : parse6(input, addr)))
        return 0;
    for (unsigned i = 0; i < (family == INET ? 4u : 16u); ++i)
        out[i] = addr[i];
    return 1;
}

int API InetPtonW(int family, const Unit *text, uint8_t *out) {
    char narrow[46];
    if (!text) return inet_pton(family, NULL, out);
    for (unsigned i = 0; i < 46; ++i) {
        narrow[i] = text[i] > 127 ? '?' : (char)text[i];
        if (!text[i]) return inet_pton(family, narrow, out);
    }
    return inet_pton(family, "?", out); // longer than any address
}

// Socket addresses as text: "1.2.3.4:80", "[fe80::1%2]:80". The port and the
// scope are left out while they are 0.
int API WSAAddressToStringW(const uint8_t *from, unsigned size, const void *protocol, Unit *out, unsigned *cap) {
    (void)protocol;
    if (!from || !out || !cap) return socket_error(WSAEFAULT);
    int family = size < 2 ? 0 : from[0] | from[1] << 8;
    if ((family != INET || size < 16) && (family != INET6 || size < 28)) return socket_error(10022);
    unsigned port = from[2] << 8 | from[3];
    Unit text[72], *end = text;
    if (family == INET) {
        end = format4(end, from + 4);
    } else {
        unsigned scope = from[24] | from[25] << 8 | from[26] << 16 | (unsigned)from[27] << 24;
        if (port) *end++ = '[';
        end = format6(end, from + 8);
        if (scope) *end++ = '%', end = digits(end, scope, 10);
        if (port) *end++ = ']';
    }
    if (port) *end++ = ':', end = digits(end, port, 10);
    *end++ = 0;
    unsigned need = (unsigned)(end - text), room = *cap;
    *cap = need;
    if (room < need) return socket_error(WSAEFAULT);
    for (unsigned i = 0; i < need; ++i) out[i] = text[i];
    return 0;
}

int API WSAStringToAddressW(const Unit *text, int family, const void *protocol, uint8_t *out, int *size) {
    (void)protocol;
    if (!text || !out || !size) return socket_error(WSAEFAULT);
    if (family != INET && family != INET6) return socket_error(10022);
    int need = family == INET ? 16 : 28;
    if (*size < need) {
        *size = need;
        return socket_error(WSAEFAULT);
    }
    Unit host[46];
    uint8_t address[28] = {(uint8_t)family};
    unsigned n = 0, port = 0, scope = 0;
    int bracket = family == INET6 && *text == '[';
    text += bracket;
    while (*text && *text != '%' && *text != ']' && !(family == INET && *text == ':')) {
        if (n == 45) return socket_error(10022);
        host[n++] = *text++;
    }
    host[n] = 0;
    if (family == INET6 && *text == '%' && (++text, !decimal(&text, ~0u, &scope))) return socket_error(10022);
    if (bracket && *text++ != ']') return socket_error(10022);
    if (*text == ':' && (family == INET || bracket) && (++text, !decimal(&text, 65535, &port)))
        return socket_error(10022);
    if (*text || !(family == INET ? parse4(host, address + 4) : parse6(host, address + 8)))
        return socket_error(10022);
    address[2] = (uint8_t)(port >> 8);
    address[3] = (uint8_t)port;
    if (family == INET6)
        for (unsigned i = 0; i < 4; ++i) address[24 + i] = (uint8_t)(scope >> 8 * i);
    for (int i = 0; i < need; ++i) out[i] = address[i];
    *size = need;
    return 0;
}
#endif

const char *API inet_ntop(int family, const uint8_t *addr, char *out, size_t cap) {
    Unit text[46];
    if (!InetNtopW(family, addr, out ? text : NULL, cap))
        return NULL;
    for (unsigned i = 0; i < 46; ++i) {
        out[i] = (char)text[i];
        if (!text[i])
            return out;
    }
    return NULL;
}

int API getaddrinfo(const char *node, const char *service, const struct Info *hints,
                    struct Info **result) {
    Unit host[255], port[32];
    int status;
    if (!result) {
        status = WSAEFAULT;
    } else {
        *result = NULL;
        if (!__atomic_load_n(&references, __ATOMIC_RELAXED))
            status = WSANOTINITIALISED;
        else if (node && !widen_ascii(host, node, sizeof host / sizeof *host))
            status = WSAHOST_NOT_FOUND;
        else if (service && !widen_ascii(port, service, sizeof port / sizeof *port))
            status = WSATYPE_NOT_FOUND;
        else
            status = resolve(node ? host : NULL, service ? port : NULL, hints, result);
        // Each canonical name lives after its sockaddr in the same allocation.
        // Narrow forward in place so the two variants can share cleanup.
        for (struct Info *item = *result; item; item = item->next) {
            if (!item->canon) continue;
            char *name = (char *)item->canon;
            size_t i = 0;
            while (item->canon[i]) {
                name[i] = (char)item->canon[i];
                ++i;
            }
            name[i] = 0;
        }
    }
    SetLastError(status);
    return status;
}

void API freeaddrinfo(struct Info *info) {
    FreeAddrInfoW(info);
}

#ifndef WXE_HOST_TEST
// Winsock owns this per-thread result until the next legacy lookup. Keep
// aliases and addresses in the same allocation as the returned HOSTENT.
IMPORT unsigned API FlsAlloc(void (API *)(void *));
IMPORT int API FlsFree(unsigned);
IMPORT void *API FlsGetValue(unsigned);
IMPORT int API FlsSetValue(unsigned, void *);
IMPORT int API GetComputerNameW(Unit *, unsigned *);
struct HostEntry {
    char *name, **aliases;
    int16_t type, length;
    uint8_t **addresses;
};
_Static_assert(offsetof(struct HostEntry, addresses) == (sizeof(void *) == 8 ? 24 : 12), "HOSTENT");

struct HostBuffer {
    struct HostEntry entry;
    char *aliases[1];
    uint8_t *addresses[2];
    uint8_t ip[4];
    char name[255];
    char dotted[16];
};

static void API free_host(void *buffer) {
    if (buffer)
        HeapFree(GetProcessHeap(), 0, buffer);
}

static struct HostBuffer *host_buffer(void) {
    static unsigned key = UINT32_MAX;
    unsigned slot = __atomic_load_n(&key, __ATOMIC_ACQUIRE);
    if (slot == UINT32_MAX) {
        unsigned fresh = FlsAlloc(free_host);
        if (fresh == UINT32_MAX)
            return NULL;
        if (__atomic_compare_exchange_n(&key, &slot, fresh, 0, __ATOMIC_ACQ_REL, __ATOMIC_ACQUIRE))
            slot = fresh;
        else
            FlsFree(fresh);
    }
    struct HostBuffer *buffer = FlsGetValue(slot);
    if (buffer)
        return buffer;
    buffer = HeapAlloc(GetProcessHeap(), 8, sizeof *buffer);
    if (buffer && !FlsSetValue(slot, buffer)) {
        free_host(buffer);
        return NULL;
    }
    return buffer;
}

// The by-value in_addr already has its octets in network order in memory.
// Keep the result independent of gethostbyname in the calling thread.
char *API inet_ntoa(uint32_t address) {
    struct HostBuffer *buffer = host_buffer();
    if (!buffer) {
        SetLastError(10055); // WSAENOBUFS
        return NULL;
    }
    Unit value[16];
    Unit *end = format4(value, (const uint8_t *)&address);
    *end = 0;
    for (Unit *p = value; p <= end; ++p)
        buffer->dotted[p - value] = (char)*p;
    return buffer->dotted;
}

struct HostEntry *API gethostbyname(const char *node) {
    struct Info hints = {.family = INET};
    Unit host[255];
    struct Info *list = NULL;
    if (!__atomic_load_n(&references, __ATOMIC_RELAXED)) {
        SetLastError(WSANOTINITIALISED);
        return NULL;
    }
    if (!node || !*node) {
        unsigned count = 255;
        if (!GetComputerNameW(host, &count) || count >= 255) {
            SetLastError(WSAHOST_NOT_FOUND);
            return NULL;
        }
        host[count] = 0;
    } else if (!widen_ascii(host, node, 255)) {
        SetLastError(WSAHOST_NOT_FOUND);
        return NULL;
    }
    if (GetAddrInfoW(host, NULL, &hints, &list))
        return NULL;
    struct HostBuffer *buffer = host_buffer();
    if (!buffer) {
        freeaddrinfo(list);
        SetLastError(10055); // WSAENOBUFS
        return NULL;
    }
    unsigned i = 0;
    do {
        buffer->name[i] = (char)host[i];
    } while (buffer->name[i++]);
    for (i = 0; i < 4; ++i)
        buffer->ip[i] = list->addr[4 + i];
    freeaddrinfo(list);
    buffer->addresses[0] = buffer->ip;
    buffer->addresses[1] = NULL;
    buffer->aliases[0] = NULL;
    buffer->entry = (struct HostEntry){buffer->name, buffer->aliases, INET, 4, buffer->addresses};
    SetLastError(0);
    return &buffer->entry;
}

int API gethostname(char *out, int cap) {
    Unit host[255];
    unsigned count = 255;
    int status = 0;
    if (!__atomic_load_n(&references, __ATOMIC_RELAXED)) status = WSANOTINITIALISED;
    else if (!out || cap <= 0 || !GetComputerNameW(host, &count) || (unsigned)cap <= count) status = WSAEFAULT;
    if (status) return SetLastError(status), -1;
    for (unsigned i = 0; i < count; ++i) out[i] = (char)host[i];
    out[count] = 0;
    return 0;
}
// Neither reverse lookups nor a services file exist. Both report the
// documented "no such record" instead of inventing a name.
struct HostEntry *API gethostbyaddr(const char *address, int length, int type) {
    (void)address; (void)length; (void)type;
    return SetLastError(WSAHOST_NOT_FOUND), NULL;
}
int API getnameinfo(const uint8_t *addr, int size, char *host, unsigned hosts, char *service, unsigned services, int flags) {
    int family = size >= 16 && addr ? addr[0] | addr[1] << 8 : 0;
    if (family != 2 && (family != INET6 || size < 28)) return SetLastError(10047), 10047; // WSAEAFNOSUPPORT
    // Without reverse lookups the name is the number, unless a name is a must.
    if (flags & 4) return SetLastError(WSAHOST_NOT_FOUND), WSAHOST_NOT_FOUND;
    if (host && hosts && !inet_ntop(family, addr + (family == 2 ? 4 : 8), host, hosts)) return GetLastError();
    if (service && services) {
        char digits[6];
        unsigned port = addr[2] << 8 | addr[3], n = 0;
        do digits[n++] = (char)('0' + port % 10); while (port /= 10);
        if (n >= services) return SetLastError(122), 122;
        while (n) *service++ = digits[--n];
        *service = 0;
    }
    return 0;
}
void *API getservbyname(const char *name, const char *protocol) {
    (void)name; (void)protocol;
    return SetLastError(11004), NULL; // WSANO_DATA
}
void *API getservbyport(int port, const char *protocol) {
    (void)port; (void)protocol;
    return SetLastError(11004), NULL;
}
int API GetHostNameW(Unit *out, int cap) {
    char host[256];
    if (gethostname(host, sizeof host)) return -1;
    int n = 0;
    while (host[n]) ++n;
    if (!out || cap <= n) return SetLastError(WSAEFAULT), -1;
    for (int i = 0; i <= n; ++i) out[i] = (unsigned char)host[i];
    return 0;
}
// A socket belongs to the program that opened it.
int API WSADuplicateSocketW(Socket h, unsigned pid, void *info) {
    (void)h; (void)pid;
    return SetLastError(info ? 10045 : WSAEFAULT), -1; // WSAEOPNOTSUPP
}
#ifdef _M_IX86
// Overlapped calls are refused here, so there is nothing to wait for.
int API WSAGetOverlappedResult(Socket h, unsigned *ov, unsigned *bytes, int wait, unsigned *flags) {
    (void)h; (void)wait;
    if (!ov || !bytes || !flags) return SetLastError(WSAEFAULT), 0;
    if (ov[0]) return SetLastError(ov[0] == 0x103 ? 996 : 10022), 0;
    *bytes = ov[1], *flags = 0;
    return 1;
}
#endif
#include "win32/winsock_messages.h"
#endif

// Legacy numbers-and-dots syntax. Only the final field may occupy more
// than one octet. Keep getaddrinfo's numeric-host parser independent.
uint32_t API inet_addr(const char *text) {
    if (!text || !*text) return UINT32_MAX;
    if (*text == ' ' && !text[1]) return 0;
    uint32_t address = 0;
    for (unsigned index = 0; index < 4; ++index) {
        unsigned base = 10;
        if (*text == '0') {
            base = 8;
            if (text[1] == 'x' || text[1] == 'X') {
                base = 16;
                text += 2;
            }
        }
        const char *start = text;
        uint32_t value = 0;
        for (;; ++text) {
            unsigned c = (unsigned char)*text, digit;
            if (c >= '0' && c <= '9') digit = c - '0';
            else if ((c | 32) >= 'a' && (c | 32) <= 'f') digit = (c | 32) - 'a' + 10;
            else break;
            if (digit >= base || value > (UINT32_MAX - digit) / base) return UINT32_MAX;
            value = value * base + digit;
        }
        if (start == text) return UINT32_MAX;
        if (*text == '.') {
            if (value > 255) return UINT32_MAX;
            address |= value << (24 - index * 8);
            ++text;
            continue;
        }
        if (*text && *text != ' ' && (*text < '\t' || *text > '\r')) return UINT32_MAX;
        if (value > (UINT32_MAX >> (index * 8))) return UINT32_MAX;
        return __builtin_bswap32(address | value);
    }
    return UINT32_MAX;
}

#if !defined(_M_IX86) && !defined(WXE_HOST_TEST)
#include "win32/winsock_lookup.h"
#endif
