// SPDX-License-Identifier: MIT
// WSAEventSelect before connect: an unconnected stream has no events, a
// connection reports FD_CONNECT without an error, a refused one with an error.
#include <stdint.h>
typedef uint32_t U;
typedef uintptr_t H;
#define API __declspec(dllimport)
#ifdef _M_IX86
#define CC __stdcall
#else
#define CC
#endif
API void CC ExitProcess(U);
API U CC WaitForSingleObject(H, U);
API int CC WSAStartup(uint16_t, void *);
API int CC WSAGetLastError(void);
API H CC WSACreateEvent(void);
API int CC WSACloseEvent(H);
API int CC WSAEventSelect(H, H, U);
API int CC WSAEnumNetworkEvents(H, H, void *);
API H CC WSASocketW(int, int, int, void *, U, U);
API int CC bind(H, const void *, int);
API int CC listen(H, int);
API int CC getsockname(H, void *, int *);
API int CC connect(H, const void *, int);
API int CC closesocket(H);
typedef struct { uint16_t family, port; uint8_t ip[4], zero[8]; } Address;
typedef struct { int mask, errors[10]; } Events;
static uint8_t data[512];

#ifdef _M_IX86
void __stdcall mainCRTStartup(void) {
#else
void mainCRTStartup(void) {
#endif
    if (WSAStartup(0x202, data)) ExitProcess(1);
    Address here = {.family = 2, .ip = {127, 0, 0, 1}};
    int size = sizeof here;
    H server = WSASocketW(2, 1, 6, 0, 0, 1);
    if (bind(server, &here, size) || listen(server, 16) || getsockname(server, &here, &size)) ExitProcess(2);
    for (int round = 0; round < 12; ++round) {
        H s = WSASocketW(2, 1, 6, 0, 0, 1), event = WSACreateEvent();
        Events seen = {0};
        if (s == (H)-1 || !event || WSAEventSelect(s, event, 16 | 32)) ExitProcess(3);
        if (WaitForSingleObject(event, 40) != 258) ExitProcess(4);
        if (WSAEnumNetworkEvents(s, event, &seen) || seen.mask) ExitProcess(5);
        if (connect(s, &here, sizeof here) && WSAGetLastError() != 10035) ExitProcess(6);
        if (WaitForSingleObject(event, 5000)) ExitProcess(7);
        if (WSAEnumNetworkEvents(s, event, &seen) || !(seen.mask & 16) || seen.errors[4]) ExitProcess(8);
        closesocket(s), WSACloseEvent(event);
    }
    closesocket(server);
    H s = WSASocketW(2, 1, 6, 0, 0, 1), event = WSACreateEvent();
    Events seen = {0};
    WSAEventSelect(s, event, 16);
    if (!connect(s, &here, sizeof here)) ExitProcess(9);
    if (WSAGetLastError() == 10035 && (WaitForSingleObject(event, 5000) || WSAEnumNetworkEvents(s, event, &seen) || !seen.errors[4])) ExitProcess(10);
    ExitProcess(0);
}
