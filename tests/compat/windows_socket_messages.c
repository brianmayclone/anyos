// SPDX-License-Identifier: MIT
// Winsock 1.1 with a message loop: WSAAsyncSelect and WSAAsyncGetHostByName.
// The exit code names the first failed check.
typedef unsigned U;
typedef __UINTPTR_TYPE__ H;
typedef __INTPTR_TYPE__ L;
#ifdef _M_IX86
#define CALL __stdcall
#else
#define CALL
#endif
#define API __declspec(dllimport)
typedef struct { H window; U message; H w; L l; U time; int x, y; } Message;
typedef struct { unsigned short family, port; U address, zero[2]; } Address;
typedef struct { char *name, **aliases; short type, length; unsigned char **addresses; } Host;
API int CALL WSAStartup(U, void *);
API int CALL WSAGetLastError(void);
API H CALL socket(int, int, int);
API int CALL bind(H, const void *, int);
API int CALL listen(H, int);
API int CALL getsockname(H, void *, int *);
API int CALL connect(H, const void *, int);
API H CALL accept(H, void *, int *);
API int CALL send(H, const char *, int, int);
API int CALL recv(H, char *, int, int);
API int CALL closesocket(H);
API int CALL WSAAsyncSelect(H, H, U, L);
API H CALL WSAAsyncGetHostByName(H, U, const char *, char *, int);
API H CALL WSAAsyncGetServByName(H, U, const char *, const char *, char *, int);
API int CALL WSACancelAsyncRequest(H);
API H CALL CreateWindowExA(U, const char *, const char *, U, int, int, int, int, H, H, H, void *);
API int CALL PeekMessageA(Message *, H, U, U, U);
API void CALL Sleep(U);
API __declspec(noreturn) void CALL ExitProcess(U);
#define CHECK(n, x) do { if (!(x)) ExitProcess(n); } while (0)
enum { EVENT = 0x401, FOUND = 0x402, READ = 1, ACCEPT = 8, CONNECT = 16, CLOSE = 32 };
static H window;
static Message m;
static int next(U number, U limit) { // within the limit, in steps of 5 ms
    for (U i = 0; i <= limit / 5; ++i) {
        if (PeekMessageA(&m, window, number, number, 1)) return 1;
        Sleep(5);
    }
    return 0;
}

void mainCRTStartup(void) {
    static char data[512], room[1024];
    static H aligned[64];
    CHECK(1, !WSAStartup(0x101, data));
    window = CreateWindowExA(0, "STATIC", "sockets", 0x80000000u, 0, 0, 10, 10, 0, 0, 0, 0);
    CHECK(2, window);
    Address here = {2, 0, 0x0100007f, {0, 0}};
    int size = sizeof here;
    H door = socket(2, 1, 6), out = socket(2, 1, 6);
    CHECK(3, !bind(door, &here, size) && !listen(door, 4) && !getsockname(door, &here, &size));
    CHECK(4, WSAAsyncSelect(door, 0, EVENT, READ) == -1 && WSAGetLastError() == 10022);
    CHECK(5, !WSAAsyncSelect(door, window, EVENT, ACCEPT | READ | CLOSE));
    CHECK(6, !next(EVENT, 60)); // nothing happened yet
    CHECK(7, !WSAAsyncSelect(out, window, EVENT + 8, CONNECT));
    CHECK(8, connect(out, &here, size) == -1 && WSAGetLastError() == 10035);
    CHECK(9, next(EVENT, 3000) && m.w == door && m.l == ACCEPT);
    CHECK(10, next(EVENT + 8, 3000) && m.w == out && m.l == CONNECT);
    // The new socket reports to the same window without another call.
    H in = accept(door, 0, 0);
    CHECK(11, in != (H)-1 && send(out, "hello", 5, 0) == 5);
    CHECK(12, next(EVENT, 3000) && m.w == in && m.l == READ);
    CHECK(13, !next(EVENT, 60)); // once until the program reads
    CHECK(14, recv(in, data, 2, 0) == 2 && next(EVENT, 3000) && m.l == READ);
    CHECK(15, recv(in, data, 8, 0) == 3 && recv(in, data, 8, 0) == -1 && WSAGetLastError() == 10035);
    CHECK(16, !closesocket(out) && next(EVENT, 3000) && m.w == in && m.l == CLOSE);
    CHECK(17, !WSAAsyncSelect(door, window, 0, 0) && !closesocket(in) && !closesocket(door));

    char *buffer = (char *)aligned;
    H request = WSAAsyncGetHostByName(window, FOUND, "127.0.0.1", buffer, sizeof aligned);
    CHECK(18, request && next(FOUND, 5000) && m.w == request && !((U)m.l >> 16));
    Host *host = (Host *)buffer;
    CHECK(19, host->type == 2 && host->length == 4 && host->addresses[0][0] == 127 && host->addresses[0][3] == 1);
    CHECK(20, host->name > buffer && host->name < buffer + sizeof aligned && !host->addresses[1] && !*host->aliases);
    request = WSAAsyncGetHostByName(window, FOUND, "127.0.0.1", room, 8);
    CHECK(21, request && next(FOUND, 5000) && (U)m.l >> 16 == 10055 && (m.l & 0xffff) > 8);
    request = WSAAsyncGetServByName(window, FOUND, "none", 0, room, sizeof room);
    CHECK(22, request && next(FOUND, 5000) && (U)m.l >> 16 == 11004);
    CHECK(23, WSACancelAsyncRequest(request) == -1 && WSAGetLastError() == 10022);
    ExitProcess(0);
}
