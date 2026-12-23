// SPDX-License-Identifier: MIT
// Locked pages are loaded at once and MADV_PAGEOUT leaves them in memory.
#define _GNU_SOURCE
#include <errno.h>
#include <stdio.h>
#include <string.h>
#include <sys/mman.h>
#include <sys/wait.h>
#include <unistd.h>

#define CHECK(x) do { if (!(x)) { printf("linux_mlock: FAIL line %d: %s (%s)\n", __LINE__, #x, strerror(errno)); return 1; } } while (0)
#define PAGE 4096
#ifndef MADV_PAGEOUT
#define MADV_PAGEOUT 21
#endif

static int resident(char *p, int pages) {
    unsigned char v[64];
    int n = 0;
    if (mincore(p, pages * PAGE, v)) return -1;
    for (int i = 0; i < pages; i++) n += v[i] & 1;
    return n;
}

int main(void) {
    char *p = mmap(NULL, 64 * PAGE, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
    CHECK(p != MAP_FAILED);
    CHECK(mlock(p + 100, 16 * PAGE - 200) == 0 && resident(p, 16) == 16);
    memset(p, 7, 64 * PAGE);
    // Linux refuses the advice for locked pages, either answer is fine.
    madvise(p, 16 * PAGE, MADV_PAGEOUT);
    CHECK(resident(p, 16) == 16 && p[5 * PAGE] == 7);
    CHECK(munlock(p, 8 * PAGE) == 0 && munlock(p, 8 * PAGE) == 0);
    pid_t child = fork();
    if (!child) _exit(munlock(p, 16 * PAGE) == 0 && p[9 * PAGE] == 7 ? 0 : 1);
    int status;
    CHECK(waitpid(child, &status, 0) == child && status == 0);
    CHECK(mlock(p, 0) == 0);
    CHECK(munmap(p + 20 * PAGE, PAGE) == 0);
    CHECK(mlock(p + 18 * PAGE, 4 * PAGE) == -1 && errno == ENOMEM);
    CHECK(munmap(p, 64 * PAGE) == 0);
    puts("linux_mlock: PASS");
    return 0;
}
