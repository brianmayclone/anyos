// SPDX-License-Identifier: MIT
// clang -O2 -fno-builtin -Wall -Wextra memory_blocks_host.c -o t && ./t
// For the routines of 64-bit programs as well:
// nasm -f elf64 ../../libs/libwxecore/msvcrt.asm -o crt.o && clang ... -DWXE64 memory_blocks_host.c crt.o
// Every length, alignment and overlap against plain loops, next to pages that
// nobody may touch.
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <sys/mman.h>
#define CRT static
#define memmove wxe_memmove
#define memcpy wxe_memcpy
#define memset wxe_memset
#define memcmp wxe_memcmp
#define memchr wxe_memchr
#define strlen wxe_strlen
#define wcslen wxe_wcslen
#include "../../libs/libwxecore/win32/memory_blocks.c"
#ifdef WXE64
#define LEAF(type) extern type __attribute__((ms_abi))
LEAF(int) test_memcmp(const void *, const void *, size_t);
LEAF(void *) test_memchr(const void *, int, size_t);
LEAF(size_t) test_strlen(const char *);
LEAF(size_t) test_wcslen(const uint16_t *);
#undef memcmp
#undef memchr
#undef strlen
#undef wcslen
#define memcmp test_memcmp
#define memchr test_memchr
#define strlen test_strlen
#define wcslen test_wcslen
#endif
#define CHECK(x) do { if (!(x)) { printf("line %d: n=%zu a=%zu b=%zu\n", __LINE__, n, a, b); exit(1); } } while (0)
enum { PAGE = 4096, AREA = 3 * PAGE };
static Byte *area(void) { // between two pages without access
    Byte *p = mmap(NULL, AREA + 2 * PAGE, PROT_NONE, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
    if (p == MAP_FAILED || mprotect(p + PAGE, AREA, PROT_READ | PROT_WRITE)) exit(2);
    return p + PAGE;
}
static void fill(Byte *p) { for (int i = 0; i < AREA; ++i) p[i] = (Byte)(i * 7 + (i >> 8) + 1); }
static int sign(int v) { return (v > 0) - (v < 0); }
int main(void) {
    Byte *x = area(), *y = area();
    static Byte want[AREA];
    size_t sizes[340], count = 0, n = 0, a = 0, b = 0;
    for (; count < 300; ++count) sizes[count] = count;
    for (size_t s = 2030; s < 2070; ++s) sizes[count++] = s;
    for (size_t k = 0; k < count; ++k) {
        n = sizes[k];
        for (a = 0; a < 18; ++a) {
            // Overlap in both directions, up to the far end of the area
            for (b = 0; b < 150; b += b < 20 ? 1 : 13) {
                for (int back = 0; back < 2; ++back) {
                    size_t from = back ? AREA - n - a : a, to = back ? from - b : from + b;
                    fill(x);
                    for (int i = 0; i < AREA; ++i) want[i] = x[i];
                    for (size_t i = 0; i < n; ++i) want[to + i] = (Byte)((from + i) * 7 + ((from + i) >> 8) + 1);
                    CHECK(memmove(x + to, x + from, n) == x + to);
                    for (int i = 0; i < AREA; ++i) CHECK(x[i] == want[i]);
                }
            }
            for (b = 0; b < 18; ++b) {
                fill(x), fill(y);
                CHECK(memcpy(y + AREA - n - b, x + a, n) == y + AREA - n - b);
                for (size_t i = 0; i < n; ++i) CHECK(y[AREA - n - b + i] == x[a + i]);
                CHECK(!memcmp(y + AREA - n - b, x + a, n));
                for (size_t at = 0; at < n; at += 1 + n / 9) {
                    Byte *p = y + AREA - n - b + at, old = *p;
                    *p = (Byte)(old + 100);
                    CHECK(sign(memcmp(y + AREA - n - b, x + a, n)) == sign(*p - old));
                    *p = old;
                }
            }
            b = 0, fill(x);
            CHECK(memset(x + AREA - n - a, 0x1a5, n) == x + AREA - n - a);
            for (size_t i = 0; i < n; ++i) CHECK(x[AREA - n - a + i] == 0xa5);
            CHECK(AREA == n + a || x[AREA - n - a - 1] == (Byte)((AREA - n - a - 1) * 7 + ((AREA - n - a - 1) >> 8) + 1));
            for (size_t i = 0; i < a; ++i) CHECK(x[AREA - a + i] == (Byte)((AREA - a + i) * 7 + ((AREA - a + i) >> 8) + 1));
            Byte *s = x + AREA - n - a;
            CHECK(!memchr(s, 0x33, n));
            if (n) { s[n - 1] = 0x33; CHECK(memchr(s, 0x133, n) == s + n - 1); }
            if (n > 5) { s[4] = 0x33; CHECK(memchr(s, 0x33, n) == s + 4); }
            if (n) { s[n - 1] = 0; CHECK(strlen((char *)s) == n - 1); }
            if (n > 1) {
                size_t chars = n / 2;
                for (size_t i = 0; i < chars * 2; ++i) s[i] = i & 1 ? 0 : 1; // 0x0001: every second byte is 0
                s[chars * 2 - 2] = 0;
                CHECK(wcslen((const uint16_t *)s) == chars - 1);
            }
        }
    }
    puts("memory blocks OK");
}
