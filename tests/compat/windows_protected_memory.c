// SPDX-License-Identifier: MIT
// CryptProtectMemory and RtlEncryptMemory for PE32 and PE32+. Exit 0 or the failed check.
#include <stdint.h>
typedef uint32_t U;
#define API __declspec(dllimport) __stdcall
API __declspec(noreturn) void ExitProcess(U);
API U GetLastError(void);
API int CryptProtectMemory(void *, U, U);
API int CryptUnprotectMemory(void *, U, U);
API U SystemFunction040(void *, U, U);
API U SystemFunction041(void *, U, U);
#define CHECK(x, n) do { if (!(x)) ExitProcess(n); } while (0)
static uint8_t data[48];
static void fill(void) { for (U i = 0; i < sizeof data; ++i) data[i] = (uint8_t)(i * 7 + 1); }
static U same(U from, U to) {
    U n = 0;
    for (U i = from; i < to; ++i) n += data[i] == (uint8_t)(i * 7 + 1);
    return n;
}
void start(void) {
    fill();
    CHECK(CryptProtectMemory(data, 32, 0) && same(0, 32) < 8 && same(32, 48) == 16, 1);
    CHECK(CryptUnprotectMemory(data, 32, 0) && same(0, 48) == 48, 2);
    CHECK(!CryptProtectMemory(data, 24, 0) && GetLastError() == 87 && same(0, 48) == 48, 3);
    // Eight bytes are the smallest block here.
    for (U n = 8; n <= 40; n += 8) {
        CHECK(!SystemFunction040(data, n, 0) && same(0, n) < n / 2 && same(n, 48) == 48 - n, 4);
        CHECK(!SystemFunction041(data, n, 0) && same(0, 48) == 48, 5);
    }
    CHECK(SystemFunction040(data, 12, 0) >> 31 && SystemFunction040(data, 16, 9) >> 31 && same(0, 48) == 48, 6);
    CHECK(!SystemFunction041(data, 0, 0), 7);
    ExitProcess(0);
}
