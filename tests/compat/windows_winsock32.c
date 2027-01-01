// SPDX-License-Identifier: MIT
// PE32 and PE32+ loopback tests. Do not rely on an external host or fixed port.
#include <stdint.h>
#include <stddef.h>
typedef uint32_t U;
typedef uintptr_t Handle;
typedef struct { uint16_t family, port; U address, zero[2]; } Address;
#define API __declspec(dllimport) __stdcall
API __declspec(noreturn) void ExitProcess(U);
API int SetHandleInformation(uintptr_t, U, U);
API int GetHandleInformation(uintptr_t, U *);
API int WSAStartup(uint16_t, void *);
API int WSACleanup(void);
API int WSAGetLastError(void);
API Handle socket(int, int, int);
API Handle WSASocketA(int, int, int, const void *, U, U);
API Handle WSASocketW(int, int, int, const void *, U, U);
API int WSAEnumProtocolsA(const int *, void *, U *);
API int WSAEnumProtocolsW(const int *, void *, U *);
API int closesocket(Handle);
API int ioctlsocket(Handle, U, U *);
API int WSAIoctl(Handle, U, void *, U, void *, U, U *, void *, void *);
API int bind(Handle, const Address *, int);
API int listen(Handle, int);
API int connect(Handle, const Address *, int);
API Handle accept(Handle, Address *, int *);
API int getsockname(Handle, Address *, int *);
API int getsockopt(Handle, int, int, void *, int *);
API int setsockopt(Handle, int, int, const void *, int);
API int send(Handle, const void *, int, int);
API int recv(Handle, void *, int, int);
API int sendto(Handle, const void *, int, int, const Address *, int);
API int recvfrom(Handle, void *, int, int, Address *, int *);

typedef struct { U count; Handle items[2]; } SocketSet;
API int __WSAFDIsSet(Handle, const SocketSet *);
API int select(int, SocketSet *, SocketSet *, SocketSet *, const int *);
static void ready(Handle receiver, Handle sender) {
    SocketSet r = {2, {sender, receiver}}, w = {1, {sender}}, e = {1, {sender}};
    int delay[] = {1,0};
    if (select(0, &r, 0, 0, delay) != 1 || r.count != 1 || r.items[0] != receiver)
        ExitProcess(70);
    if (!__WSAFDIsSet(receiver, &r) || __WSAFDIsSet(sender, &r)) ExitProcess(75);
    if (select(0, 0, &w, &e, delay) != 1 || w.count != 1 || w.items[0] != sender || e.count)
        ExitProcess(71);
}

static void exchange_pair(int kind, Handle client, Handle server) {
    Address addr = {2, 0, 0x0100007f, {0}};
    int len = sizeof(addr);
    if (client == UINTPTR_MAX || server == UINTPTR_MAX || bind(server, &addr, len))
        ExitProcess(10 + kind);
    if (getsockname(server, &addr, &len) || len != 16 || !addr.port) ExitProcess(20 + kind);
    addr.address = 0x0100007f;
    U data = 0x1234abcd, got = 0;
    Address remote;
    if (kind == 2) {
        U nonblock = 1;
        if (ioctlsocket(server, 0x8004667e, &nonblock) || recv(server, &got, 4, 0) != -1 ||
            WSAGetLastError() != 10035) ExitProcess(30);
        SocketSet r = {1, {server}};
        int delay[] = {0, 5000};
        if (select(0, &r, 0, 0, delay) || r.count || delay[1] != 5000) ExitProcess(72);
        if (select(0, &r, 0, 0, delay) != -1 || WSAGetLastError() != 10022) ExitProcess(73);
        U bytes, pending;
        if (sendto(client, &data, 4, 0, &addr, len) != 4) ExitProcess(34);
        ready(server, client);
        if (WSAIoctl(server, 0x4004667f, 0, 0, &pending, 4, &bytes, 0, 0) || bytes != 4 || pending != 4)
            ExitProcess(35);
        if (recvfrom(server, &got, 4, 0, &remote, &len) != 4 || !remote.port) ExitProcess(31);
    } else {
        if (listen(server, 1) || connect(client, &addr, len)) ExitProcess(32);
        ready(server, client);
        Handle peer = accept(server, &remote, &len);
        if (peer == UINTPTR_MAX || send(client, &data, 4, 0) != 4) ExitProcess(33);
        ready(peer, client);
        if (recv(peer, &got, 4, 0) != 4 || closesocket(peer)) ExitProcess(33);
    }
    if (got != data || remote.family != 2 || closesocket(client) || closesocket(server) ||
        closesocket(client) != -1 || WSAGetLastError() != 10038) ExitProcess(40 + kind);
    SocketSet stale = {1, {client}};
    if (select(0, &stale, 0, 0, 0) != -1 || WSAGetLastError() != 10038) ExitProcess(74);
}

static void exchange(int kind) {
    Handle client = socket(2, kind, 0), server = socket(2, kind, 0);
    exchange_pair(kind, client, server);
}

#ifdef _M_IX86
static void udp_provider(void) {
    // WSAPROTOCOL_INFOA/W share a 116-byte prefix and differ in name width.
    // Use a foreign provider and catalog ID with otherwise valid UDP arguments.
    static const struct {
        U flags[5], provider[4], catalog, chain_length, chain[7];
        U version, family, max_address, min_address, kind, protocol;
        U offset, order, security, message_size, reserved;
        uint16_t name[256];
    } info = {
        .provider = {0x12345678,0xabcdef01,0x23456789,0x34567890},
        .catalog = 0x7ffffffe, .chain_length = 1, .chain = {0x7ffffffe},
        .version = 2, .family = 2, .max_address = 16, .min_address = 16,
        .kind = 2, .protocol = 17, .message_size = 65507
    };
    if (WSASocketA(2,2,17,&info,0,0) != UINTPTR_MAX || WSAGetLastError() != 10045)
        ExitProcess(120);
    if (WSASocketW(2,2,17,&info,0,0) != UINTPTR_MAX || WSAGetLastError() != 10045)
        ExitProcess(121);
    Handle client = WSASocketA(2,2,17,NULL,0,0x81);
    Handle server = WSASocketW(2,2,17,NULL,0,0);
    if (client == UINTPTR_MAX || server == UINTPTR_MAX) ExitProcess(122);
    exchange_pair(2, client, server);
}
#endif

API Handle CreateEventW(void *, int, int, void *);
API U WaitForSingleObject(Handle, U);
API int CloseHandle(Handle);
static void exclusive_bind(void) {
    Handle server = socket(2, 1, 6), other = socket(2, 1, 6);
    Address addr = {2, 0, 0x0100007f, {0}};
    int len = sizeof(addr), on = 1, off = 0, v = -1, n = 4;
    if (getsockopt(server, 0xffff, 0x1008, &v, &n) || v != 1 || n != 4) ExitProcess(109); // SO_TYPE
    if (getsockopt(server, 0xffff, ~4, &v, &n) || v || n != 4 ||
        setsockopt(server, 0xffff, ~4, &on, 4) ||
        getsockopt(server, 0xffff, ~4, &v, &n) || v != 1 ||
        setsockopt(server, 0xffff, ~4, &off, 1) || getsockopt(server, 0xffff, ~4, &v, &n) || v ||
        setsockopt(server, 0xffff, ~4, &on, 1) || getsockopt(server, 0xffff, ~4, &v, &n) || v != 1 ||
        setsockopt(server, 0xffff, 4, &on, 4) != -1 || WSAGetLastError() != 10022)
        ExitProcess(110);
    if (bind(server, &addr, len) || getsockname(server, &addr, &len) ||
        setsockopt(server, 0xffff, ~4, &off, 4) != -1 || WSAGetLastError() != 10022 ||
        setsockopt(other, 0xffff, 4, &on, 4) ||
        setsockopt(other, 0xffff, ~4, &on, 4) != -1 || WSAGetLastError() != 10022 ||
        bind(other, &addr, len) != -1 || WSAGetLastError() != 10048 ||
        closesocket(server) || bind(other, &addr, len) || closesocket(other))
        ExitProcess(111);
}
static void tcp_buffers(void) {
    Handle server = socket(2, 1, 0), second = socket(2, 1, 0), client = socket(2, 1, 0);
    Address addr = {2, 0, 0x0100007f, {0}};
    int len = sizeof(addr), on = 1, v = 0, n = 4;
    if (setsockopt(server, 0xffff, 4, &on, 4) ||
        getsockopt(server, 0xffff, 4, &v, &n) || v != 1) ExitProcess(94);
    if (bind(server, &addr, len) || getsockname(server, &addr, &len) ||
        bind(second, &addr, len) != -1 || WSAGetLastError() != 10048 ||
        setsockopt(second, 0xffff, 4, &on, 4) || bind(second, &addr, len) ||
        closesocket(second) || listen(server, 1)) ExitProcess(95);
    second = socket(2, 1, 0);
    if (setsockopt(second, 0xffff, 4, &on, 4) ||
        bind(second, &addr, len) != -1 || WSAGetLastError() != 10048 ||
        closesocket(second)) ExitProcess(96);
    int limit = 4096, bad = -1;
    if (setsockopt(client, 0xffff, 0x1001, &limit, 4) ||
        setsockopt(client, 0xffff, 0x1001, &bad, 4) != -1 || WSAGetLastError() != 10022 ||
        connect(client, &addr, len) || getsockopt(client, 0xffff, 0x1001, &v, &n) ||
        v != limit) ExitProcess(97);
    Handle peer = accept(server, 0, 0);
    static char packet[8192];
    U mode = 1;
    if (peer == UINTPTR_MAX || ioctlsocket(client, 0x8004667e, &mode) ||
        send(client, packet, sizeof packet, 0) != limit) ExitProcess(98);
    limit = 8192;
    if (setsockopt(client, 0xffff, 0x1001, &limit, 4) ||
        getsockopt(client, 0xffff, 0x1001, &v, &n) || v != limit ||
        closesocket(client) || closesocket(peer) || closesocket(server)) ExitProcess(99);
}

static void options(Handle client) {
    int len = 4, value = 0;
    for (int i = 0; i < 2; ++i) {
        int level = i ? 6 : 0xffff, opt = i ? 1 : 8;
        for (int enabled = 1; enabled >= 0; --enabled) {
            if (setsockopt(client, level, opt, &enabled, 4) ||
                getsockopt(client, level, opt, &value, &len) || len != 4 || value != enabled)
                ExitProcess(67);
        }
    }
    U keep[3] = {1, 1500, 1000}, bytes = 9;
    if (WSAIoctl(client, 0x98000004, keep, 12, 0, 0, &bytes, 0, 0) || bytes ||
        getsockopt(client, 0xffff, 8, &value, &len) || value != 1)
        ExitProcess(75);
    keep[2] = 0;
    if (WSAIoctl(client, 0x98000004, keep, 8, 0, 0, &bytes, 0, 0) != -1 || WSAGetLastError() != 10014 ||
        WSAIoctl(client, 0x98000004, keep, 12, 0, 0, &bytes, 0, 0) != -1 || WSAGetLastError() != 10022 ||
        getsockopt(client, 0xffff, 8, &value, &len) || value != 1)
        ExitProcess(76);
    keep[0] = 0;
    if (WSAIoctl(client, 0x98000004, keep, 12, 0, 0, &bytes, 0, 0) ||
        getsockopt(client, 0xffff, 8, &value, &len) || value)
        ExitProcess(77);
    if (getsockopt(client, 0xffff, 0x1007, &value, &len) || value ||
        getsockopt(client, 0xffff, 0x1001, &value, &len) || value <= 0 ||
        getsockopt(client, 0xffff, 0x1002, &value, &len) || value <= 0) ExitProcess(68);
    len = 3;
    if (getsockopt(client, 6, 1, &value, &len) != -1 || WSAGetLastError() != 10014 ||
        setsockopt(client, 6, 999, &value, 4) != -1 || WSAGetLastError() != 10042)
        ExitProcess(69);
}
#ifndef _M_IX86
API U GetAdaptersAddresses(U, U, void *, void *, U *);
static void adapters(void) {
    U n = 0;
    Handle buffer[256];
    buffer[0] = 123;
    if (GetAdaptersAddresses(2, 0, 0, 0, &n) != 111 || n < 448 || n > sizeof buffer ||
        GetAdaptersAddresses(2, 0, 0, buffer, 0) != 87 ||
        GetAdaptersAddresses(1, 0, 0, buffer, &n) != 87 ||
        GetAdaptersAddresses(2, 0, buffer, buffer, &n) != 87)
        ExitProcess(85);
    U short_len = n - 1;
    if (GetAdaptersAddresses(0, 0, 0, buffer, &short_len) != 111 ||
        short_len != n || buffer[0] != 123 ||
        GetAdaptersAddresses(0, 0x90, 0, buffer, &n))
        ExitProcess(86);
    uintptr_t base = (uintptr_t)buffer, end = base + n;
    if ((U)buffer[0] != 448 || !(buffer[0] >> 32) || buffer[1] ||
        !buffer[2] || !buffer[8] || !buffer[9] || (U)buffer[11] != 6 ||
        !(buffer[11] >> 32 & 0x80) || buffer[12] >> 32 != 6 || (U)buffer[13] != 1)
        ExitProcess(87);
    // Inspect unicast, DNS, prefix and gateway via their SDK offsets.
    unsigned offsets[] = {3, 6, 22, 26};
    for (unsigned i = 0; i < 4; ++i) {
        Handle address = buffer[offsets[i]];
        if (address < base || address > end - 32) ExitProcess(88);
        Handle *node = (Handle *)address;
        if (node[1] || node[2] < base || node[2] > end - 16 || (U)node[3] != 16)
            ExitProcess(89);
        Address *ip = (Address *)node[2];
        if (ip->family != 2 || ip->port || !ip->address) ExitProcess(90);
    }
    if (GetAdaptersAddresses(2, 0x29, 0, buffer, &n) ||
        buffer[3] || buffer[6] || buffer[9] || buffer[22] || buffer[26])
        ExitProcess(91);
}
API int SetFileCompletionNotificationModes(Handle, uint8_t);
API Handle CreateIoCompletionPort(Handle, Handle, Handle, U);
API int GetQueuedCompletionStatus(Handle, U *, Handle *, Handle **, U);
API int AcceptEx(Handle, Handle, void *, U, U, U, U *, Handle *);
API void GetAcceptExSockaddrs(void *, U, U, U, Address **, int *, Address **, int *);
static void pending_accept(void) {
    Handle listener = socket(2, 1, 0), client = socket(2, 1, 0);
    Address addr = {2, 0, 0x0100007f, {0}};
    int len = sizeof addr;
    Handle event = CreateEventW(0, 0, 0, 0);
    Handle port = CreateIoCompletionPort(listener, 0, 43, 0);
    if (!port || !event || !SetFileCompletionNotificationModes(listener, 3) ||
        bind(listener, &addr, len) || listen(listener, 2) ||
        getsockname(listener, &addr, &len)) ExitProcess(102);
    for (U i = 0; i != 3; i++) {
        Handle peer = socket(2, 1, 0), key, *result, ov[4] = {0, 0, 0, event};
        uint8_t out[64];
        U bytes = 9;
        if (AcceptEx(listener, peer, out, 0, 32, 32, &bytes, ov) ||
            WSAGetLastError() != 997 || ov[0] != 0x103 || WaitForSingleObject(event, 0) != 258)
            ExitProcess(103);
        if (!i) {
            if (connect(client, &addr, len) || WaitForSingleObject(event, 3000) ||
                !GetQueuedCompletionStatus(port, &bytes, &key, &result, 1000) ||
                result != ov || key != 43 || ov[0] || ov[1] || bytes) ExitProcess(104);
            Address *local, *remote;
            int a, b;
            GetAcceptExSockaddrs(out, 0, 32, 32, &local, &a, &remote, &b);
            if (a != 16 || b != 16 || local->port != addr.port || !remote->port ||
                send(client, "X", 1, 0) != 1 || recv(peer, out, 1, 0) != 1 || out[0] != 'X' ||
                closesocket(peer) || closesocket(client)) ExitProcess(105);
        } else {
            if (closesocket(i == 1 ? peer : listener) || WaitForSingleObject(event, 3000) ||
                GetQueuedCompletionStatus(port, &bytes, &key, &result, 1000) ||
                WSAGetLastError() != 995 || result != ov || key != 43 ||
                ov[0] != 0xc0000120u || ov[1] || bytes) ExitProcess(106);
            if (i == 2 && closesocket(peer)) ExitProcess(107);
        }
    }
    if (!CloseHandle(port) || !CloseHandle(event)) ExitProcess(108);
}

static Handle accept_into(Handle server, Handle client, Handle event, Handle *ov, Address *addr) {
    Handle peer = socket(2, 1, 0);
    uint8_t buffer[80];
    U bytes = 0, id[4] = {0xb5367df1, 0x11cfcbac, 0x8000ca95, 0x92a1485f};
    int (*accept_ex)(Handle, Handle, void *, U, U, U, U *, Handle *);
    if (peer == UINTPTR_MAX ||
        WSAIoctl(server, 0xc8000006, id, 16, &accept_ex, sizeof accept_ex, &bytes, 0, 0) ||
        bytes != sizeof accept_ex || !accept_ex ||
        AcceptEx(server, peer, buffer, 0, 31, 32, &bytes, ov) || WSAGetLastError() != 10014 ||
        AcceptEx(server, peer, buffer, 1, 32, 32, &bytes, ov) || WSAGetLastError() != 10045)
        ExitProcess(81);
    ov[0] = ov[1] = UINTPTR_MAX;
    if (!accept_ex(server, peer, buffer, 0, 48, 32, &bytes, ov) ||
        bytes || ov[0] || ov[1] || WaitForSingleObject(event, 1000))
        ExitProcess(82);
    Address local, *here, *remote;
    int a, b, len = sizeof local;
    GetAcceptExSockaddrs(buffer, 0, 48, 32, &here, &a, &remote, &b);
    if (getsockname(client, &local, &len) || a != 16 || b != 16 ||
        !here || !remote || here->family != 2 || remote->family != 2 ||
        here->port != addr->port || remote->port != local.port ||
        here->address != addr->address || remote->address != addr->address)
        ExitProcess(83);
    return peer;
}
#endif
static void extensions(void) {
    Handle client = WSASocketA(2, 1, 0, 0, 0, 0x81), server = WSASocketW(2, 1, 6, 0, 0, 0);
    if (WSASocketA(2, 1, 6, 0, 1, 0) != UINTPTR_MAX || WSAGetLastError() != 10045 ||
        WSASocketW(2, 2, 17, 0, 0, 2) != UINTPTR_MAX || WSAGetLastError() != 10045)
        ExitProcess(49);
    options(client);
    uint8_t open_id[16] = {0xb9,0x07,0xa2,0x25,0xf3,0xdd,0x60,0x46,0x8e,0xe9,0x76,0xe5,0x8c,0x74,0x06,0x3e};
    uint8_t close_id[16] = {0x11,0x2e,0xda,0x7f,0x30,0x86,0x6f,0x43,0xa0,0x31,0xf5,0x36,0xa6,0xee,0xc1,0x57};
    int (__stdcall *open_ex)(Handle, Address *, int, void *, U, U *, Handle *);
    int (__stdcall *close_ex)(Handle, Handle *, U, U);
    U bytes = 0;
    if (WSAIoctl(client, 0xc8000006, open_id, 16, &open_ex, sizeof(Handle), &bytes, 0, 0) || bytes != sizeof(Handle) ||
        WSAIoctl(client, 0xc8000006, close_id, 16, &close_ex, sizeof(Handle), &bytes, 0, 0) || bytes != sizeof(Handle))
        ExitProcess(50);
    open_id[15] ^= 1;
    Handle other;
    if (WSAIoctl(client, 0xc8000006, open_id, 16, &other, sizeof(Handle), &bytes, 0, 0) != -1 || bytes)
        ExitProcess(51);
    Address addr = {2, 0, 0x0100007f, {0}}, any = {2, 0, 0, {0}};
    int len = sizeof(addr);
    if (bind(server, &addr, len) || listen(server, 2) || getsockname(server, &addr, &len))
        ExitProcess(52);
    Handle event = CreateEventW(0, 0, 0, 0), ov[3 + 8 / sizeof(Handle)] = {0};
    ov[2 + 8 / sizeof(Handle)] = event;
    if (!event || open_ex(client, &addr, len, 0, 0, &bytes, ov)) ExitProcess(53);
#ifndef _M_IX86
    Handle expected = UINT64_C(0x1234567887654321), key, *result;
    Handle port = CreateIoCompletionPort(client, 0, expected, 0);
    if (!port || CreateIoCompletionPort(client, port, 2, 0)) ExitProcess(90);
    if (SetFileCompletionNotificationModes(client, 4) ||
        !SetFileCompletionNotificationModes(client, 2)) ExitProcess(100);
    Handle empty = socket(2, 1, 0);
    uint8_t pending[64];
    if (empty == UINTPTR_MAX || AcceptEx(server, empty, pending, 0, 32, 32, &bytes, ov) ||
        WSAGetLastError() != 10035 || WaitForSingleObject(event, 0) != 258 ||
        closesocket(empty))
        ExitProcess(84);
#endif
    for (U i = 1; i <= 3; ++i) {
#ifndef _M_IX86
        ov[3] = event;
        if (i == 3 && (!SetFileCompletionNotificationModes(client, 1) ||
                       !SetFileCompletionNotificationModes(client, 2))) ExitProcess(101);
#endif
        if (bind(client, &any, sizeof(any)) || !open_ex(client, &addr, len, &i, 4, &bytes, ov) ||
            bytes != 4 || ov[0] || ov[1] != 4 || WaitForSingleObject(event, 1000))
            ExitProcess(54);
#ifdef _M_IX86
        Handle peer = accept(server, 0, 0);
#else
        int packet = GetQueuedCompletionStatus(port, &bytes, &key, &result, 0);
        if (i == 3 ? packet : (!packet || bytes != 4 || key != expected || result != ov))
            ExitProcess(91);
        Handle peer = accept_into(server, client, event, ov, &addr);
#endif
        U got = 0;
        if (peer == UINTPTR_MAX || recv(peer, &got, 4, 0) != 4 || got != i) ExitProcess(55);
#ifndef _M_IX86
        if (i == 2) ov[3] |= 1;
#endif
        if (!close_ex(client, ov, i < 3 ? 2 : 0, 0) || WaitForSingleObject(event, 1000) ||
            ov[0] || ov[1] || closesocket(peer)) ExitProcess(56);
#ifndef _M_IX86
        int posted = GetQueuedCompletionStatus(port, &bytes, &key, &result, 0);
        if (i == 1 ? (!posted || bytes || key != expected || result != ov) : posted)
            ExitProcess(92);
#endif
    }
    if (closesocket(server) || closesocket(client) || !CloseHandle(event)) ExitProcess(57);
#ifndef _M_IX86
    Handle next = socket(2, 1, 0);
    if (SetFileCompletionNotificationModes(client, 1) || CreateIoCompletionPort(client, port, 3, 0) ||
        CreateIoCompletionPort(next, port, 4, 0) != port || closesocket(next) ||
        !CloseHandle(port)) ExitProcess(93);
#endif
}

// Network events reach ordinary wait functions, not only the Winsock one.
API Handle __stdcall WSACreateEvent(void);
API int __stdcall WSACloseEvent(Handle);
API int __stdcall WSAEventSelect(Handle, Handle, U);
API int __stdcall WSAEnumNetworkEvents(Handle, Handle, int *);
API U __stdcall WSAWaitForMultipleEvents(U, const Handle *, int, U, int);
static void network_events(void) {
    int record[11];
    U bytes = 7, on = 1;
    Handle event = WSACreateEvent(), change = CreateEventW(0, 0, 0, 0), udp = socket(2, 2, 0);
    // SIO_ADDRESS_LIST_CHANGE on a nonblocking socket is pending.
    if (!event || !change || udp == UINTPTR_MAX || ioctlsocket(udp, 0x8004667e, &on) ||
        WSAIoctl(udp, 0x28000017, 0, 0, 0, 0, &bytes, 0, 0) != -1 || WSAGetLastError() != 10035 ||
        WSAEventSelect(udp, change, 512) || WaitForSingleObject(change, 50) != 258 ||
        WSAEnumNetworkEvents(udp, 0, record) || record[0])
        ExitProcess(110);
    Address addr = {2, 0, 0x0100007f, {0}};
    int len = 16;
    Handle server = socket(2, 1, 0), client = socket(2, 1, 0);
    if (bind(server, &addr, 16) || listen(server, 2) || getsockname(server, &addr, &len) ||
        WSAEventSelect(server, event, 8) || WaitForSingleObject(event, 30) != 258 ||
        connect(client, &addr, 16) || WaitForSingleObject(event, 1000) ||
        WSAEnumNetworkEvents(server, event, record) || record[0] != 8 || record[4])
        ExitProcess(111);
    Handle peer = accept(server, 0, 0);
    if (peer == UINTPTR_MAX || WSAEventSelect(peer, event, 1 | 32) || WaitForSingleObject(event, 30) != 258 ||
        send(client, "A", 1, 0) != 1 || WSAWaitForMultipleEvents(1, &event, 0, 1000, 0) ||
        WSAEnumNetworkEvents(peer, event, record) || record[0] != 1)
        ExitProcess(112);
    on = 0;
    char c = 0;
    if (ioctlsocket(peer, 0x8004667e, &on) != -1 || WSAGetLastError() != 10022 ||
        recv(peer, &c, 1, 0) != 1 || c != 'A' || closesocket(client) || WaitForSingleObject(event, 1000) ||
        WSAEnumNetworkEvents(peer, event, record) || record[0] != 32)
        ExitProcess(113);
    if (WSAEventSelect(peer, 0, 0) || closesocket(peer) || closesocket(server) || closesocket(udp) ||
        !WSACloseEvent(event) || !CloseHandle(change))
        ExitProcess(114);
}

#ifdef _M_IX86
#include "windows_addrinfo.h"
#endif
// Options of a datagram socket, set before it has a port. A broadcast needs
// SO_BROADCAST. SO_KEEPALIVE and TCP options belong to streams only.
static void datagram_options(void) {
    Handle udp = socket(2, 2, 17);
    Address all = {2, 0x0900, 0xffffffff, {0}};
    int names[] = {4, 0x20, 0x1001, 0x1002}, on = 1, off = 0, size = 40000, value, len;
    if (udp == UINTPTR_MAX || sendto(udp, "x", 1, 0, &all, sizeof all) != -1 || WSAGetLastError() != 10013)
        ExitProcess(110);
    for (int i = 0; i < 4; ++i) {
        value = 0, len = 4;
        int *want = i < 2 ? &on : &size;
        if (setsockopt(udp, 0xffff, names[i], want, 4) ||
            getsockopt(udp, 0xffff, names[i], &value, &len) || len != 4 || value != *want)
            ExitProcess(111 + i);
    }
    if (sendto(udp, "x", 1, 0, &all, sizeof all) != 1) ExitProcess(115);
    if (setsockopt(udp, 0xffff, 0x20, &off, 4) || sendto(udp, "x", 1, 0, &all, sizeof all) != -1 ||
        setsockopt(udp, 0xffff, 8, &on, 4) != -1 || WSAGetLastError() != 10042 || closesocket(udp))
        ExitProcess(116);
}
#ifdef _M_IX86
static void refused_connect(void) {
    // Reserve a loopback port but never listen on it. Keep it bound until
    // select has reported the failed nonblocking connection.
    Handle bound = socket(2, 1, 6), client = socket(2, 1, 6);
    Address addr = {2, 0, 0x0100007f, {0}};
    int len = sizeof addr;
    if (bound == UINTPTR_MAX || client == UINTPTR_MAX || bind(bound, &addr, len) ||
        getsockname(bound, &addr, &len) || len != sizeof addr || !addr.port)
        ExitProcess(123);
    addr.address = 0x0100007f;
    U on = 1;
    if (ioctlsocket(client, 0x8004667e, &on) || connect(client, &addr, len) != -1 ||
        WSAGetLastError() != 10035) ExitProcess(124);
    SocketSet writable = {1, {client}}, errors = {1, {client}};
    int timeout[] = {5, 0};
    if (select(0, 0, &writable, &errors, timeout) != 1 || writable.count ||
        errors.count != 1 || errors.items[0] != client ||
        __WSAFDIsSet(client, &writable) || !__WSAFDIsSet(client, &errors))
        ExitProcess(125);
    int error = 0;
    len = sizeof error;
    if (getsockopt(client, 0xffff, 0x1007, &error, &len) ||
        len != sizeof error || error != 10061) ExitProcess(126);
    if (closesocket(client) || closesocket(bound)) ExitProcess(127);
}
#endif

// Entries of 628 or 372 bytes. Words 19, 22 and 23 hold family, type, protocol.
static void protocol_list(void) {
    static const int tcp[] = {6, 0}, none[] = {1, 0}, both[] = {17, 6, 17, 0};
    static U wide[2 * 157 + 1], narrow[2 * 93 + 1];
    U size = 0;
    if (WSAEnumProtocolsW(0, 0, &size) != -1 || WSAGetLastError() != 10055 || size != 2 * 628)
        ExitProcess(130);
    size = 627;
    if (WSAEnumProtocolsW(tcp, wide, &size) != -1 || WSAGetLastError() != 10055 || size != 628 || wide[0])
        ExitProcess(131);
    wide[157] = 0x55aa;
    if (WSAEnumProtocolsW(tcp, wide, &size) != 1 || wide[157] != 0x55aa || wide[19] != 2 || wide[22] != 1 ||
        wide[23] != 6 || !(wide[0] & 2) || wide[0] & 0x20001 || wide[10] != 1 || ((uint16_t *)wide)[58] != 'M')
        ExitProcess(132);
    if (WSAEnumProtocolsW(none, wide, &size) || WSAEnumProtocolsW(0, wide, 0) != -1 || WSAGetLastError() != 10014)
        ExitProcess(133);
    size = sizeof wide;
    if (WSAEnumProtocolsW(both, wide, &size) != 2 || wide[157 + 22] != 2 || wide[157 + 23] != 17 ||
        !(wide[157] & 1)) ExitProcess(134);
    size = sizeof narrow;
    if (WSAEnumProtocolsA(0, narrow, &size) != 2 || narrow[93 + 23] != 17 || ((char *)(narrow + 93))[116] != 'M')
        ExitProcess(135);
    int kind = 0, len = 4;
    Handle h = WSASocketW(-1, -1, -1, wide + 157, 0, 1);
    if (h == UINTPTR_MAX || getsockopt(h, 0xffff, 0x1008, &kind, &len) || kind != 2 || closesocket(h))
        ExitProcess(136);
    // Another number, provider, family, type or protocol is no entry of this list.
    static const U changed[] = {9, 5, 8, 19, 22, 23};
    for (U i = 0; i < sizeof changed / sizeof *changed; ++i) {
        U old = wide[changed[i]];
        wide[changed[i]] ^= 3;
        if (WSASocketW(-1, -1, -1, wide, 0, 1) != UINTPTR_MAX || WSAGetLastError() != 10045) ExitProcess(137);
        wide[changed[i]] = old;
    }
    if ((h = WSASocketW(-1, -1, -1, wide, 0, 1)) == UINTPTR_MAX) ExitProcess(138);
    // libuv turns inheritance off for every socket. It is always off.
    U inherit = 9;
    if (!SetHandleInformation(h, 1, 0) || !GetHandleInformation(h, &inherit) || inherit ||
        SetHandleInformation(h, 1, 1) || closesocket(h) || SetHandleInformation(h, 1, 0)) ExitProcess(139);
}

void mainCRTStartup(void) {
    U data[102];
    if (WSAEnumProtocolsW(0, 0, data) != -1 || WSAGetLastError() != 10093) ExitProcess(3);
    if (socket(2, 1, 0) != UINTPTR_MAX || WSAGetLastError() != 10093 ||
        WSAStartup(0x202, data) || socket(2, 3, 0) != UINTPTR_MAX || WSAGetLastError() != 10044)
        ExitProcess(1);
    protocol_list();
    datagram_options();
#ifdef _M_IX86
    refused_connect();
    test_ansi_lookup();
#else
    adapters();
    pending_accept();
#endif
    network_events();
    exclusive_bind();
    tcp_buffers();
    exchange(2);
#ifdef _M_IX86
    udp_provider();
#endif
    exchange(1);
    extensions();
    Handle h = socket(2, 1, 0);
    if (h == UINTPTR_MAX || WSACleanup() || WSAStartup(0x202, data) ||
        closesocket(h) != -1 || WSAGetLastError() != 10038 || WSACleanup()) ExitProcess(2);
    ExitProcess(0);
}
