// SPDX-License-Identifier: MIT
// Freestanding Win64 keyed-event and AFD/IOCP loopback integration.
#include <stddef.h>
#include <stdint.h>
typedef uint32_t U;
typedef uintptr_t H;
typedef struct {
    uint16_t family, port;
    U address, zero[2];
} Address;
typedef struct {
    uint16_t length, capacity;
    const uint16_t *text;
} Name;
typedef struct {
    U length;
    H root;
    const Name *name;
    U flags;
    void *security, *qos;
} Attributes;
typedef struct {
    int64_t timeout;
    U count, exclusive;
    H socket;
    U mask, status;
} Poll;
typedef struct {
    H key, context, internal;
    U bytes;
} Entry;
#define API __declspec(dllimport)
API void ExitProcess(U);
API U GetTickCount(void);
API U GetLastError(void);
API int CloseHandle(H);
API H CreateThread(void *, H, U (*)(void *), void *, U, U *);
API U WaitForSingleObject(H, U);
API H CreateIoCompletionPort(H, H, H, U);
API int SetFileCompletionNotificationModes(H, uint8_t);
API int GetQueuedCompletionStatusEx(H, Entry *, U, U *, U, int);
API U NtCreateFile(H *, U, const Attributes *, H *, void *, U, U, U, U, void *, U);
API U NtClose(H);
API U NtCreateKeyedEvent(H *, U, void *, U);
API U NtReleaseKeyedEvent(H, H, int, const int64_t *);
API U NtWaitForKeyedEvent(H, H, int, const int64_t *);
API U NtDeviceIoControlFile(H, H, void *, H, H *, U, Poll *, U, Poll *, U);
API U NtCancelIoFileEx(H, H *, H *);
API U RtlNtStatusToDosError(U);
API int WSAStartup(uint16_t, void *);
API int WSACleanup(void);
typedef struct {
    int mask, errors[10];
} NetworkEvents;
API H WSACreateEvent(void);
API int WSACloseEvent(H);
API int WSAEventSelect(H, H, U);
API int WSAEnumNetworkEvents(H, H, NetworkEvents *);
API U WSAWaitForMultipleEvents(U, const H *, int, U, int);
API void Sleep(U);
API H socket(int, int, int);
API int bind(H, const Address *, int);
API int getsockname(H, Address *, int *);
API int connect(H, const Address *, int);
API int listen(H, int);
API H accept(H, Address *, int *);
API int closesocket(H);
API int send(H, const void *, int, int);
API int recv(H, void *, int, int);
API int WSAIoctl(H, U, void *, U, void *, U, U *, void *, void *);
#define CHECK(condition, code)                                                                               \
    do {                                                                                                     \
        if (!(condition))                                                                                    \
            ExitProcess(code);                                                                               \
    } while (0)
static H event, afd, port, io[2];
static Poll poll;
static int64_t timeout = -30000000;
static U delayed_send(void *arg) {
    Sleep(35);
    CHECK(send((H)arg, "XY", 2, 0) == 2, 24);
    return 0;
}

static U release(void *arg) {
    (void)arg;
    CHECK(!NtReleaseKeyedEvent(event, 0x24, 0, &timeout), 4);
    return 0;
}
static U request(H h, U mask) {
    poll = (Poll){INT64_MAX, 1, 0, h, mask, 0};
    return NtDeviceIoControlFile(afd, 0, NULL, (H)io, io, 0x12024, &poll, sizeof poll, &poll, sizeof poll);
}
static U complete(U expected) {
    Entry entry;
    U n;
    CHECK(GetQueuedCompletionStatusEx(port, &entry, 1, &n, 2000, 0) && n == 1, 24);
    CHECK(entry.context == (H)io && entry.key == 123 && entry.internal == expected && io[0] == expected, 25);
    CHECK(entry.bytes == io[1] && entry.bytes == (expected ? 0 : sizeof poll), 26);
    return poll.mask;
}
static char workspace[1024];
void mainCRTStartup(void) {
    int64_t zero = 0;
    CHECK(!NtCreateKeyedEvent(&event, 0xf0003, NULL, 0), 1);
    CHECK(NtWaitForKeyedEvent(event, 0x24, 0, &zero) == 0x102, 2);
    CHECK(NtReleaseKeyedEvent(event, 0x22, 0, &zero) == 0x102, 3);
    H worker = CreateThread(NULL, 0, release, NULL, 0, NULL);
    CHECK(worker && !NtWaitForKeyedEvent(event, 0x24, 0, &timeout), 5);
    CHECK(!WaitForSingleObject(worker, 3000) && CloseHandle(worker), 6);
    CHECK(!NtClose(event) && NtWaitForKeyedEvent(event, 0x24, 0, &zero) == 0xc0000008, 7);
    CHECK(!WSAStartup(0x202, workspace), 8);
    H server = socket(2, 1, 6), client = socket(2, 1, 6);
    Address addr = {2, 0, 0x0100007f, {0}};
    int len = sizeof addr;
    CHECK(!bind(server, &addr, len) && !listen(server, 1) && !getsockname(server, &addr, &len), 9);
    H base = 0;
    U bytes;
    CHECK(!WSAIoctl(server, 0x48000022, NULL, 0, &base, sizeof base, &bytes, NULL, NULL) && base == server &&
              bytes == sizeof base,
          10);
    static const uint16_t path[] = L"\\Device\\Afd\\Wepoll";
    Name name = {sizeof path - 2, sizeof path, path};
    Attributes oa = {sizeof oa, 0, &name, 0, NULL, NULL};
    CHECK(!NtCreateFile(&afd, 0x100000, &oa, io, NULL, 0, 3, 1, 0, NULL, 0), 11);
    port = CreateIoCompletionPort(UINTPTR_MAX, 0, 0, 0);
    CHECK(port && CreateIoCompletionPort(afd, port, 123, 0) == port &&
              SetFileCompletionNotificationModes(afd, 2),
          12);
    CHECK(request(server, 0x80) == 0x103 && io[0] == 0x103, 13);
    Entry entry;
    U n;
    U start = GetTickCount();
    CHECK(!GetQueuedCompletionStatusEx(port, &entry, 1, &n, 35, 0) && GetLastError() == 258 && !n &&
              GetTickCount() - start >= 30,
          14);
    CHECK(!connect(client, &addr, len) && complete(0) == 0x80, 15);
    H accepted = accept(server, NULL, NULL);
    CHECK(accepted != UINTPTR_MAX && request(accepted, 1) == 0x103, 16);
    char c = 0;
    CHECK(send(client, "Q", 1, 0) == 1 && complete(0) == 1 && recv(accepted, &c, 1, 0) == 1 && c == 'Q', 17);
    H watch = WSACreateEvent();
    CHECK(watch && !WSAEventSelect(accepted, watch, 1 | 32), 23);
    CHECK(recv(accepted, &c, 1, 0) == -1 && GetLastError() == 10035, 25);
    CHECK(WSAWaitForMultipleEvents(1, &watch, 0, 15, 0) == 258, 26);
    start = GetTickCount();
    worker = CreateThread(NULL, 0, delayed_send, (void *)client, 0, NULL);
    CHECK(worker && WSAWaitForMultipleEvents(1, &watch, 0, 1000, 0) == 0 &&
              GetTickCount() - start < 500, 27);
    CHECK(!WaitForSingleObject(worker, 1000) && CloseHandle(worker), 28);
    NetworkEvents result;
    CHECK(!WSAEnumNetworkEvents(accepted, watch, &result) && result.mask == 1 && !result.errors[0], 29);
    CHECK(WSAWaitForMultipleEvents(1, &watch, 0, 0, 0) == 258, 30);
    CHECK(recv(accepted, &c, 1, 0) == 1 && c == 'X', 31);
    CHECK(!WSAWaitForMultipleEvents(1, &watch, 0, 1000, 0) &&
              !WSAEnumNetworkEvents(accepted, watch, &result) && result.mask == 1, 32);
    CHECK(recv(accepted, &c, 1, 0) == 1 && c == 'Y', 33);
    CHECK(!WSAEventSelect(accepted, watch, 2) && !WSAWaitForMultipleEvents(1, &watch, 0, 1000, 0) &&
              !WSAEnumNetworkEvents(accepted, watch, &result) && result.mask == 2, 34);
    CHECK(!WSAEventSelect(accepted, 0, 0) && WSACloseEvent(watch), 35);
    H cancel[2];
    CHECK(request(accepted, 1) == 0x103 && !NtCancelIoFileEx(afd, io, cancel) && !cancel[0], 18);
    complete(0xc0000120);
    CHECK(RtlNtStatusToDosError(NtCancelIoFileEx(afd, io, cancel)) == 1168, 19);
    CHECK(request(accepted, 0x21) == 0x103 && !closesocket(accepted) && complete(0) == 0x20, 20);
    CHECK(!closesocket(client), 21);
    watch = WSACreateEvent();
    client = socket(2, 1, 6);
    CHECK(watch && !WSAEventSelect(server, watch, 8) && !connect(client, &addr, len), 36);
    CHECK(!WSAWaitForMultipleEvents(1, &watch, 0, 1000, 0) &&
              !WSAEnumNetworkEvents(server, watch, &result) && result.mask == 8, 37);
    accepted = accept(server, NULL, NULL);
    CHECK(accepted != UINTPTR_MAX && !WSAEventSelect(server, 0, 0) &&
              !WSAEventSelect(accepted, watch, 32) && !closesocket(client), 38);
    CHECK(!WSAWaitForMultipleEvents(1, &watch, 0, 1000, 0) &&
              !WSAEnumNetworkEvents(accepted, watch, &result) && result.mask == 32, 39);
    CHECK(!closesocket(accepted) && WSAEnumNetworkEvents(accepted, watch, &result) == -1 &&
              GetLastError() == 10038, 40);
    CHECK(WSACloseEvent(watch) && !closesocket(server) && !WSACleanup(), 41);
    CHECK(CloseHandle(afd) && CloseHandle(port), 22);
    ExitProcess(0);
}
