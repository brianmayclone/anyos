// SPDX-License-Identifier: MIT
// A PE32-only loopback test. Do not rely on an external host or fixed port.
#include <stdint.h>
typedef uint32_t U;
typedef struct { uint16_t family, port; U address, zero[2]; } Address;
#define API __declspec(dllimport) __stdcall
API __declspec(noreturn) void ExitProcess(U);
API int WSAStartup(uint16_t, void *);
API int WSACleanup(void);
API int WSAGetLastError(void);
API U socket(int, int, int);
API int closesocket(U);
API int ioctlsocket(U, U, U *);
API int WSAIoctl(U, U, void *, U, void *, U, U *, void *, void *);
API int bind(U, const Address *, int);
API int listen(U, int);
API int connect(U, const Address *, int);
API U accept(U, Address *, int *);
API int getsockname(U, Address *, int *);
API int send(U, const void *, int, int);
API int recv(U, void *, int, int);
API int sendto(U, const void *, int, int, const Address *, int);
API int recvfrom(U, void *, int, int, Address *, int *);

static void exchange(int kind) {
    U client = socket(2, kind, 0), server = socket(2, kind, 0);
    Address addr = {2, 0, 0x0100007f, {0}};
    int len = sizeof(addr);
    if (client == UINT32_MAX || server == UINT32_MAX || bind(server, &addr, len))
        ExitProcess(10 + kind);
    if (getsockname(server, &addr, &len) || len != 16 || !addr.port) ExitProcess(20 + kind);
    addr.address = 0x0100007f;
    U data = 0x1234abcd, got = 0;
    Address remote;
    if (kind == 2) {
        U nonblock = 1;
        if (ioctlsocket(server, 0x8004667e, &nonblock) || recv(server, &got, 4, 0) != -1 ||
            WSAGetLastError() != 10035) ExitProcess(30);
        U bytes, pending;
        if (sendto(client, &data, 4, 0, &addr, len) != 4) ExitProcess(34);
        if (WSAIoctl(server, 0x4004667f, 0, 0, &pending, 4, &bytes, 0, 0) || bytes != 4 || pending != 4)
            ExitProcess(35);
        if (recvfrom(server, &got, 4, 0, &remote, &len) != 4 || !remote.port) ExitProcess(31);
    } else {
        if (listen(server, 1) || connect(client, &addr, len)) ExitProcess(32);
        U peer = accept(server, &remote, &len);
        if (peer == UINT32_MAX || send(client, &data, 4, 0) != 4 ||
            recv(peer, &got, 4, 0) != 4 || closesocket(peer)) ExitProcess(33);
    }
    if (got != data || remote.family != 2 || closesocket(client) || closesocket(server) ||
        closesocket(client) != -1 || WSAGetLastError() != 10038) ExitProcess(40 + kind);
}

void mainCRTStartup(void) {
    U data[100];
    if (socket(2, 1, 0) != UINT32_MAX || WSAGetLastError() != 10093 ||
        WSAStartup(0x202, data) || socket(2, 3, 0) != UINT32_MAX || WSAGetLastError() != 10044)
        ExitProcess(1);
    exchange(2);
    exchange(1);
    U h = socket(2, 1, 0);
    if (h == UINT32_MAX || WSACleanup() || WSAStartup(0x202, data) ||
        closesocket(h) != -1 || WSAGetLastError() != 10038 || WSACleanup()) ExitProcess(2);
    ExitProcess(0);
}
