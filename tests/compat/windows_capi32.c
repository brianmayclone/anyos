// SPDX-License-Identifier: MIT
#include <stdint.h>
typedef uint32_t U;
#define API __declspec(dllimport) __stdcall
API U GetLastError(void);
API int CryptAcquireContextW(U *, const uint16_t *, const uint16_t *, U, U);
API int CryptReleaseContext(U, U);
API int CryptGenRandom(U, U, void *);
API __declspec(noreturn) void ExitProcess(U);

void mainCRTStartup(void) {
    U h = 0, next;
    uint8_t bytes[257];
    if (CryptAcquireContextW(&h, L"test", 0, 1, 0) || h)
        ExitProcess(1);
    if (!CryptAcquireContextW(&h, 0, 0, 1, 0xf0000000) || !h)
        ExitProcess(2);
    if (CryptGenRandom(h, 1, 0) || GetLastError() != 87)
        ExitProcess(3);
    if (!CryptGenRandom(h, sizeof bytes, bytes))
        ExitProcess(4);
    if (!CryptReleaseContext(h, 0) || CryptReleaseContext(h, 0))
        ExitProcess(5);
    if (!CryptAcquireContextW(&next, 0, 0, 24, 0xf0000040) || next == h)
        ExitProcess(6);
    if (CryptGenRandom(h, sizeof bytes, bytes) || GetLastError() != 6 || !CryptReleaseContext(next, 0))
        ExitProcess(7);
    ExitProcess(0);
}
