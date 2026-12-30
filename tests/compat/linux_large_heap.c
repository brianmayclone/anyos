// SPDX-License-Identifier: MIT
// A program at a fixed low address gets a large heap (brk) in one piece, as
// GCL (Maxima) needs it. What it gives back or does not get is free again, and
// a child has its own copy. Build without -pie. Passes on Linux.
#define _GNU_SOURCE
#include <stdio.h>
#include <string.h>
#include <sys/mman.h>
#include <sys/syscall.h>
#include <sys/wait.h>
#include <unistd.h>

#define MIB (1UL << 20)
static int failed;
#define CHECK(x) do { if (!(x)) failed++, printf("failed line %d: %s\n", __LINE__, #x); } while (0)

static unsigned long to(unsigned long end) { return syscall(SYS_brk, end); }

int main(void)
{
    unsigned long start = (to(0) + 4095) & ~4095UL, size = 400 * MIB;
    CHECK(to(start) == start);
    for (int round = 0; round < 3; round++) {
        CHECK(to(start + size) == start + size);
        // New memory is empty, also where a round before had written.
        for (unsigned long at = 0; at < size; at += MIB) {
            unsigned long *word = (void *)(start + at);
            if (*word) { CHECK(!"empty"); break; }
            *word = at + 1;
        }
        CHECK(*(unsigned long *)(start + 90 * MIB) == 90 * MIB + 1);
        CHECK(to(start) == start);
    }
    CHECK(to(start + size) == start + size);
    memset((void *)start, 7, 100 * MIB);
    int status = 1;
    pid_t child = fork();
    if (!child) {
        char *p = (void *)(start + 70 * MIB);
        int ok = *p == 7;
        *p = 8;
        _exit(!ok);
    }
    waitpid(child, &status, 0);
    CHECK(!status && *(char *)(start + 70 * MIB) == 7);
    // Nothing else is overwritten, and too much changes nothing.
    CHECK(to(start) == start);
    char *other = mmap((void *)(start + 200 * MIB), 4096, PROT_READ | PROT_WRITE,
                       MAP_PRIVATE | MAP_ANONYMOUS | MAP_FIXED_NOREPLACE, -1, 0);
    if (other == (char *)(start + 200 * MIB)) {
        CHECK(to(start + size) == start);
        *other = 1;
        munmap(other, 4096);
    } else printf("no mapping at a wished address\n");
    CHECK(to(1UL << 46) == start);
    CHECK(to(start + size) == start + size && !*(char *)(start + 200 * MIB));
    puts(failed ? "LARGE HEAP FAILED" : "LARGE HEAP PASS");
    return failed != 0;
}
