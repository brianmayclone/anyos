// SPDX-License-Identifier: MIT
// CreateSortedAddressPairs and FreeMibTable on PE32 and PE32+. The guest has
// one adapter with a global IPv4 address, or gets one within ten seconds.
#include <stddef.h>
#include <stdint.h>
typedef uint32_t U;
#define API(type) __declspec(dllimport) type __stdcall
API(void) ExitProcess(U);
API(void) Sleep(U);
typedef struct { uint16_t family, port; U flow; uint8_t address[16]; U scope; } Address6;
typedef struct { Address6 *source, *destination; } Pair;
API(U) CreateSortedAddressPairs(const Address6 *, U, const Address6 *, U, U, Pair **, U *);
API(void) FreeMibTable(void *);
#define CHECK(n, x) do { if (!(x)) ExitProcess(n); } while (0)
#define V4(p, a, b, c, d) {23, p, 0, {0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0xff, 0xff, a, b, c, d}, 0}
static Address6 many[501];

static int is(const Address6 *x, int a, int b, int c, int d) {
    return x->family == 23 && x->address[9] == 0 && x->address[10] == 0xff && x->address[11] == 0xff &&
           x->address[12] == a && x->address[13] == b && x->address[14] == c && x->address[15] == d;
}
void start(void) {
    static const Address6 to[] = {V4(1, 203, 0, 113, 9), V4(2, 198, 51, 100, 7), V4(3, 127, 0, 0, 5),
        {23, 4, 0, {0x20, 1, 0x0d, 0xb8, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1}, 0}, V4(5, 169, 254, 1, 1)};
    Pair *p = NULL;
    U n = 99;
    CHECK(1, CreateSortedAddressPairs(to, 1, to, 5, 0, &p, &n) == 87);
    CHECK(2, CreateSortedAddressPairs(NULL, 1, to, 5, 0, &p, &n) == 87);
    CHECK(3, CreateSortedAddressPairs(NULL, 0, NULL, 5, 0, &p, &n) == 87);
    CHECK(4, CreateSortedAddressPairs(NULL, 0, to, 5, 0, NULL, &n) == 87);
    CHECK(5, CreateSortedAddressPairs(NULL, 0, to, 5, 0, &p, NULL) == 87);
    CHECK(6, CreateSortedAddressPairs(NULL, 0, many, 501, 0, &p, &n) == 87 && !p && n == 99);
    for (int i = 0;; ++i) {
        CHECK(7, !CreateSortedAddressPairs(NULL, 0, to, 5, 0, &p, &n) && p);
        if (n == 4 || i == 100) break;
        FreeMibTable(p);
        Sleep(100);
    }
    CHECK(8, n == 4);
    // Loopback first, then the global ones in the order given.
    CHECK(9, is(p[0].destination, 127, 0, 0, 5) && is(p[0].source, 127, 0, 0, 1) && p[0].destination->port == 3);
    CHECK(10, is(p[1].destination, 203, 0, 113, 9) && is(p[2].destination, 198, 51, 100, 7));
    CHECK(11, is(p[3].destination, 169, 254, 1, 1) && p[3].destination->port == 5);
    const uint8_t *from = p[1].source->address;
    CHECK(12, from[12] && from[12] != 127 && is(p[2].source, from[12], from[13], from[14], from[15]) && !p[1].source->port);
    FreeMibTable(p);
    for (int i = 0; i < 500; ++i) many[i] = to[2];
    CHECK(13, !CreateSortedAddressPairs(NULL, 0, many, 500, 0, &p, &n) && n == 500 && is(p[499].destination, 127, 0, 0, 5));
    FreeMibTable(p);
    CHECK(14, !CreateSortedAddressPairs(NULL, 0, to + 3, 1, 0, &p, &n) && !n);
    FreeMibTable(p);
    FreeMibTable(NULL);
    ExitProcess(0);
}
