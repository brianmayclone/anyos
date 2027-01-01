// SPDX-License-Identifier: MIT
// Overlapped WSASend and WSARecv: at once and pending, through a completion
// port and through an event, large sends, order, end of data, cancellation.
#include <stdint.h>
typedef uint32_t U;
typedef uintptr_t H;
#define CALL __stdcall
__declspec(dllimport) void CALL ExitProcess(U);
__declspec(dllimport) U CALL GetLastError(void);
__declspec(dllimport) U CALL WaitForSingleObject(H, U);
__declspec(dllimport) H CALL CreateEventW(void *, int, int, const uint16_t *);
__declspec(dllimport) H CALL CreateIoCompletionPort(H, H, H, U);
__declspec(dllimport) int CALL GetQueuedCompletionStatus(H, U *, H *, void **, U);
__declspec(dllimport) int CALL SetFileCompletionNotificationModes(H, uint8_t);
__declspec(dllimport) int CALL CancelIoEx(H, void *);
__declspec(dllimport) int CALL WSAStartup(uint16_t, void *);
__declspec(dllimport) int CALL WSAGetLastError(void);
__declspec(dllimport) H CALL WSASocketW(int, int, int, void *, U, U);
__declspec(dllimport) int CALL bind(H, const void *, int);
__declspec(dllimport) int CALL listen(H, int);
__declspec(dllimport) int CALL getsockname(H, void *, int *);
__declspec(dllimport) int CALL connect(H, const void *, int);
__declspec(dllimport) H CALL accept(H, void *, int *);
__declspec(dllimport) int CALL ioctlsocket(H, U, U *);
__declspec(dllimport) int CALL send(H, const void *, int, int);
__declspec(dllimport) int CALL recv(H, void *, int, int);
__declspec(dllimport) int CALL closesocket(H);
typedef struct { U length; void *data; } Buffer;
typedef struct { H status, bytes; uint64_t offset; H event; } Overlapped;
__declspec(dllimport) int CALL WSASend(H, const Buffer *, U, U *, U, Overlapped *, void *);
__declspec(dllimport) int CALL WSARecv(H, Buffer *, U, U *, U *, Overlapped *, void *);
__declspec(dllimport) int CALL WSAIoctl(H, U, const void *, U, void *, U, U *, void *, void *);
__declspec(dllimport) int CALL setsockopt(H, int, int, const void *, int);
__declspec(dllimport) int CALL WSAGetOverlappedResult(H, Overlapped *, U *, int, U *);
typedef struct { uint16_t family, port; uint8_t ip[4], zero[8]; } Address;
enum { BIG = 3 << 20 };
static uint8_t data[512], big[BIG], back[BIG];
static H port;
static void expect(int good, U code) { if (!good) ExitProcess(code); }
// The next packet must belong to `ov` and carry `error`.
static U packet(const Overlapped *ov, U error, U code) {
    U bytes = 0;
    H key = 0;
    void *got = 0;
    int ok = GetQueuedCompletionStatus(port, &bytes, &key, &got, 5000);
    expect(got == ov && key == 77 && (error ? !ok && GetLastError() == error : ok), code);
    return bytes;
}

void mainCRTStartup(void) {
    if (WSAStartup(0x202, data)) ExitProcess(1);
    Address here = {.family = 2, .ip = {127, 0, 0, 1}};
    int size = sizeof here;
    H server = WSASocketW(2, 1, 6, 0, 0, 1), a = WSASocketW(2, 1, 6, 0, 0, 1);
    expect(!bind(server, &here, size) && !listen(server, 4) && !getsockname(server, &here, &size), 2);
    expect(!connect(a, &here, size), 3);
    H b = accept(server, 0, 0);
    U on = 1, done = 0, flags = 0;
    expect(b != (H)-1 && !ioctlsocket(a, 0x8004667e, &on), 4);
    port = CreateIoCompletionPort(a, 0, 77, 0);
    expect(port != 0, 5);

    // A small send finishes in the call and still leaves a packet.
    Overlapped one = {0}, two = {0};
    Buffer parts[2] = {{3, "abc"}, {4, "defg"}};
    expect(!WSASend(a, parts, 2, &done, 0, &one, 0) && done == 7, 6);
    expect(packet(&one, 0, 7) == 7 && recv(b, data, 16, 0) == 7 && data[6] == 'g', 8);

    // Two receives wait and are served in order.
    uint8_t first[4] = {0}, second[8] = {0};
    Buffer x = {4, first}, y = {8, second};
    one = two = (Overlapped){0};
    expect(WSARecv(a, &x, 1, 0, &flags, &one, 0) == -1 && WSAGetLastError() == 997 && one.status == 0x103, 9);
    expect(WSARecv(a, &y, 1, 0, &flags, &two, 0) == -1 && WSAGetLastError() == 997, 10);
    flags = 0x5a5a5a5a; // Belongs to the caller again once the call is over
    expect(send(b, "123456", 6, 0) == 6, 11);
    expect(packet(&one, 0, 12) == 4 && packet(&two, 0, 13) == 2 && first[0] == '1' && second[1] == '6', 14);
    expect(flags == 0x5a5a5a5a, 47);
    flags = 0;

    // Without packets for requests that finish at once.
    expect(SetFileCompletionNotificationModes(a, 1), 15);
    one = (Overlapped){0};
    expect(!WSASend(a, parts, 1, &done, 0, &one, 0) && done == 3, 16);
    U none;
    H key;
    void *got = 0;
    expect(!GetQueuedCompletionStatus(port, &none, &key, &got, 50) && !got, 17);
    expect(recv(b, data, 16, 0) == 3, 18);

    // More than the connection holds: the rest follows while the peer reads.
    for (U i = 0; i < BIG; ++i) big[i] = (uint8_t)(i * 7 + (i >> 11));
    Buffer whole = {BIG, big};
    one = (Overlapped){0};
    int now = WSASend(a, &whole, 1, 0, 0, &one, 0);
    expect(!now || WSAGetLastError() == 997, 19);
    for (U n = 0; n < BIG;) {
        int part = recv(b, back + n, (int)(BIG - n), 0);
        expect(part > 0, 20);
        n += (U)part;
    }
    for (U i = 0; i < BIG; ++i) expect(back[i] == big[i], 21);
    if (now) expect(packet(&one, 0, 22) == BIG, 23);
    expect(one.bytes == BIG && !one.status, 24);

    // An event with its lowest bit set keeps the port quiet.
    H event = CreateEventW(0, 1, 1, 0);
    one = (Overlapped){.event = event | 1};
    expect(WSARecv(a, &x, 1, 0, &flags, &one, 0) == -1 && WaitForSingleObject(event, 20) == 258, 25);
    expect(!WSAGetOverlappedResult(a, &one, &done, 0, &flags) && WSAGetLastError() == 996, 26);
    send(b, "zz", 2, 0);
    expect(!WaitForSingleObject(event, 5000) && WSAGetOverlappedResult(a, &one, &done, 1, &flags) && done == 2, 27);

    // Cancelling and closing end what waits.
    one = (Overlapped){0};
    expect(WSARecv(a, &x, 1, 0, &flags, &one, 0) == -1 && CancelIoEx(a, &one), 28);
    packet(&one, 995, 29);
    expect(!CancelIoEx(a, &one) && GetLastError() == 1168, 30);
    // The end of the data is a receive of no bytes.
    one = (Overlapped){0};
    expect(WSARecv(a, &x, 1, 0, &flags, &one, 0) == -1, 31);
    closesocket(b);
    expect(packet(&one, 0, 32) == 0, 33);

    H c = WSASocketW(2, 1, 6, 0, 0, 1);
    expect(!connect(c, &here, size) && CreateIoCompletionPort(c, port, 77, 0) == port, 34);
    one = (Overlapped){0};
    ioctlsocket(c, 0x8004667e, &on);
    expect(WSARecv(c, &x, 1, 0, &flags, &one, 0) == -1 && WSAGetLastError() == 997 && !closesocket(c), 35);
    packet(&one, 995, 36);

    // ConnectEx without waiting, with the first bytes, then a look ahead
    static const U connect_id[4] = {0x25a207b9, 0x4660ddf3, 0xe576e98e, 0x3e06748c};
    int (CALL *connect_ex)(H, const void *, int, const void *, U, U *, Overlapped *) = 0;
    H d = WSASocketW(2, 1, 6, 0, 0, 1);
    Address any = {.family = 2};
    expect(!WSAIoctl(d, 0xc8000006, connect_id, 16, &connect_ex, sizeof connect_ex, &done, 0, 0) && connect_ex, 37);
    expect(!ioctlsocket(d, 0x8004667e, &on) && !bind(d, &any, size) && CreateIoCompletionPort(d, port, 77, 0) == port, 38);
    one = (Overlapped){0};
    expect(!connect_ex(d, &here, size, "hello", 5, 0, &one) && WSAGetLastError() == 997, 39);
    expect(packet(&one, 0, 40) == 5 && !setsockopt(d, 0xffff, 0x7010, 0, 0), 41);
    H waiting = accept(server, 0, 0); // the closed socket c comes first
    closesocket(waiting);
    H e = accept(server, 0, 0);
    expect(recv(e, data, 3, 2) == 3 && recv(e, data, 16, 0) == 5 && data[4] == 'o', 42);
    closesocket(e);
    closesocket(d);
    // Nobody listens there any more.
    closesocket(server);
    d = WSASocketW(2, 1, 6, 0, 0, 1);
    expect(!ioctlsocket(d, 0x8004667e, &on) && !bind(d, &any, size) && CreateIoCompletionPort(d, port, 77, 0) == port, 43);
    one = (Overlapped){0};
    expect(!connect_ex(d, &here, size, 0, 0, 0, &one) && WSAGetLastError() == 997, 44);
    packet(&one, 1225, 45);
    expect(!WSAGetOverlappedResult(d, &one, &done, 0, &flags) && WSAGetLastError() == 10061, 46);
    ExitProcess(0);
}
