// SPDX-License-Identifier: MIT
// PE32 UCRT UTC normalization and binary64 classification via API set imports.
#include <stdint.h>
#define I __declspec(dllimport)
#define CHECK(test) do { if (!(test)) ExitProcess(__LINE__); } while (0)
I __declspec(noreturn) void __stdcall ExitProcess(unsigned);
I int64_t _mkgmtime64(int *);
I short _ldtest(const long double *);
I int _get_errno(int *);
I int _set_errno(int);
int _fltused = 1;

static void utc(void) {
    // Seconds through DST flag, with month and year relative to January 1900.
    int epoch[] = {60, 59, 23, 31, -1, 70, -1, -1, 1};
    CHECK(_mkgmtime64(epoch) == 0);
    CHECK(!epoch[0] && !epoch[1] && !epoch[2] && epoch[3] == 1 && !epoch[4]);
    CHECK(epoch[5] == 70 && epoch[6] == 4 && !epoch[7] && !epoch[8]);
    int leap[] = {0, 60, 23, 28, 1, 124, 0, 0, -1};
    CHECK(_mkgmtime64(leap) == 1709164800);
    CHECK(leap[3] == 29 && leap[6] == 4 && leap[7] == 59 && !leap[8]);
    int late[] = {59, 59, 23, 31, 11, 1100, 0, 0, 0};
    CHECK(_mkgmtime64(late) == 32535215999LL);
    int error = 0;
    ++late[0];
    CHECK(!_set_errno(0) && _mkgmtime64(late) == -1 && !_get_errno(&error) && error == 22);
    int early[] = {-1, 0, 0, 1, 0, 70, 0, 0, 0};
    CHECK(!_set_errno(0) && _mkgmtime64(early) == -1 && !_get_errno(&error) && error == 22);
    int large[] = {0, 0, 0, INT32_MAX, 0, 124, 0, 0, 0};
    CHECK(_mkgmtime64(large) == -1);
}

static void classify(void) {
    _Static_assert(sizeof(long double) == 8, "Microsoft long double");
    static const struct { uint64_t bits; short kind; } cases[] = {
        {0, 0}, {1, -2}, {0x000fffffffffffffULL, -2}, {0x0010000000000000ULL, -1},
        {0x7fefffffffffffffULL, -1}, {0x7ff0000000000000ULL, 1},
        {0x7ff0000000000001ULL, 2}, {0x7ff8000000000000ULL, 2}
    };
    for (unsigned i = 0; i < sizeof cases / sizeof cases[0]; ++i) {
        for (unsigned sign = 0; sign < 2; ++sign) {
            uint64_t original = cases[i].bits | ((uint64_t)sign << 63);
            union { uint64_t bits; long double value; } number = {.bits = original};
            CHECK(_ldtest(&number.value) == cases[i].kind && number.bits == original);
        }
    }
}

void mainCRTStartup(void) {
    utc();
    classify();
    ExitProcess(0);
}
