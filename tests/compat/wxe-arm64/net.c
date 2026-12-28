// SPDX-License-Identifier: MIT
// Native ARM64 Winsock. No configured interface, resolver or peer required.
#include <stdint.h>
#include <stddef.h>

typedef uintptr_t Socket;
typedef struct { uint16_t family, port; uint32_t ip; uint8_t padding[8]; } Address;
typedef struct { unsigned count; Socket item; } SocketSet;
_Static_assert(sizeof(Address) == 16 && offsetof(SocketSet, item) == 8, "Winsock ABI");

#define API __declspec(dllimport)
API int WSAStartup(uint16_t, void *);
API int WSACleanup(void);
API int WSAGetLastError(void);
API Socket socket(int, int, int);
API int closesocket(Socket);
API int bind(Socket, const Address *, int);
API int getsockname(Socket, Address *, int *);
API int listen(Socket, int);
API int connect(Socket, const Address *, int);
API Socket accept(Socket, Address *, int *);
API int send(Socket, const void *, int, int);
API int recv(Socket, void *, int, int);
API int sendto(Socket, const void *, int, int, const Address *, int);
API int recvfrom(Socket, void *, int, int, Address *, int *);
API int select(int, SocketSet *, SocketSet *, SocketSet *, const int *);
API uint32_t inet_addr(const char *);
API __declspec(noreturn) void ExitProcess(unsigned);

typedef struct { unsigned length; char *data; } Buffer;
typedef struct { uintptr_t status, transferred, offset, event; } Overlapped;
_Static_assert(sizeof(Buffer) == 16 && sizeof(Overlapped) == 32, "WSABUF and OVERLAPPED");
API int WSASend(Socket, Buffer *, unsigned, unsigned *, unsigned, Overlapped *, void *);
API int WSARecv(Socket, Buffer *, unsigned, unsigned *, unsigned *, Overlapped *, void *);
API uintptr_t CreateIoCompletionPort(uintptr_t, uintptr_t, uintptr_t, unsigned);
API int GetQueuedCompletionStatus(uintptr_t, unsigned *, uintptr_t *, Overlapped **, unsigned);
API int CloseHandle(uintptr_t);
API int GetHandleInformation(Socket, unsigned *);
API int SetHandleInformation(Socket, unsigned, unsigned);
API int SetFileCompletionNotificationModes(Socket, uint8_t);
API unsigned GetLastError(void);

static int readable(Socket s) {
    SocketSet set = {1, s};
    const int limit[2] = {3, 0};
    return select(0, &set, NULL, NULL, limit) == 1 && set.count == 1 && set.item == s;
}

// Distinct 64-bit keys identify the endpoints even on one shared port.
// Both immediate success and WSA_IO_PENDING must produce a packet.
static uintptr_t completion(Socket sender, Socket receiver) {
    const uintptr_t tx = UINT64_C(0x1020304050607080);
    const uintptr_t rx = UINT64_C(0x8070605040302010);
    uintptr_t port = CreateIoCompletionPort(UINTPTR_MAX, 0, 0, 1);
    if (!port || CreateIoCompletionPort(sender, port, tx, 0) != port) ExitProcess(51);
    if (CreateIoCompletionPort(receiver, port, rx, 0) != port) ExitProcess(52);
    Overlapped write_op = {0}, read_op = {0}, *op;
    char sent = 'W', received = 0;
    Buffer src = {1, &sent}, dst = {1, &received};
    unsigned bytes = 0, flags = 0;
    uintptr_t key;
    if (WSASend(sender, &src, 1, &bytes, 0, &write_op, NULL) &&
        WSAGetLastError() != 997) ExitProcess(53);
    if (!GetQueuedCompletionStatus(port, &bytes, &key, &op, 3000) ||
        key != tx || op != &write_op || bytes != 1 ||
        write_op.status || write_op.transferred != 1) ExitProcess(54);
    if (!readable(receiver)) ExitProcess(55);
    if (WSARecv(receiver, &dst, 1, &bytes, &flags, &read_op, NULL) &&
        WSAGetLastError() != 997) ExitProcess(56);
    if (!GetQueuedCompletionStatus(port, &bytes, &key, &op, 3000) ||
        key != rx || op != &read_op || bytes != 1 ||
        read_op.status || read_op.transferred != 1 || received != sent) ExitProcess(57);
    return port;
}

static void loopback(int type) {
    const unsigned base = type == 1 ? 10 : 30;
    uintptr_t port = 0;
    Socket server = socket(2, type, 0);
    Socket client = socket(2, type, 0);
    if (server == UINTPTR_MAX || client == UINTPTR_MAX) ExitProcess(base);
    unsigned flags = 1;
    if (!SetHandleInformation(server, 1, 0) || !GetHandleInformation(server, &flags) || flags)
        ExitProcess(60);
    if (SetHandleInformation(server, 1, 1) || GetLastError() != 50) ExitProcess(61);
    if (SetFileCompletionNotificationModes(server, 4) || GetLastError() != 87 ||
        !SetFileCompletionNotificationModes(server, 2)) ExitProcess(62);
    Address here = {2, 0, inet_addr("127.0.0.1"), {0}};
    int len = sizeof here;
    if (here.ip != 0x0100007f || bind(server, &here, len)) ExitProcess(base + 1);
    if (getsockname(server, &here, &len) || len != 16 || !here.port) ExitProcess(base + 2);
    // The local UDP address can be unspecified. Always send to loopback.
    here.ip = 0x0100007f;
    if (type == 1) {
        if (listen(server, 1)) ExitProcess(13);
        if (connect(client, &here, len)) ExitProcess(14);
        if (!readable(server)) ExitProcess(15);
        Socket accepted = accept(server, NULL, NULL);
        if (accepted == UINTPTR_MAX) ExitProcess(16);
        char byte = 0;
        if (send(client, "T", 1, 0) != 1 || !readable(accepted)) ExitProcess(17);
        if (recv(accepted, &byte, 1, 0) != 1 || byte != 'T') ExitProcess(18);
        if (send(accepted, "C", 1, 0) != 1 || !readable(client)) ExitProcess(19);
        if (recv(client, &byte, 1, 0) != 1 || byte != 'C') ExitProcess(20);
        port = completion(client, accepted);
        if (closesocket(accepted)) ExitProcess(58);
    } else {
        Address peer;
        uint32_t data = 0x7432a601, received = 0;
        if (sendto(client, &data, 4, 0, &here, len) != 4) ExitProcess(33);
        if (!readable(server)) ExitProcess(34);
        if (recvfrom(server, &received, 4, 0, &peer, &len) != 4 || data != received) ExitProcess(35);
        if (len != 16 || peer.family != 2 || !peer.port || peer.ip != here.ip) ExitProcess(36);
    }
    if (closesocket(client) || closesocket(server)) ExitProcess(base + 11);
    if (SetHandleInformation(server, 1, 0) || GetLastError() != 6) ExitProcess(63);
    if (port && !CloseHandle(port)) ExitProcess(59);
}

void mainCRTStartup(void) {
    uint64_t data[52];
    data[51] = UINT64_MAX;
    if (socket(2, 1, 0) != UINTPTR_MAX || WSAGetLastError() != 10093) ExitProcess(1);
    if (WSAStartup(0x202, data) || (uint32_t)data[0] != 0x02020202 || data[51] != UINT64_MAX)
        ExitProcess(2);
    loopback(1);
    loopback(2);
    if (WSACleanup() || WSACleanup() != -1 || WSAGetLastError() != 10093) ExitProcess(3);
    ExitProcess(42);
}
