/* SPDX-License-Identifier: MIT
 * MADV_DONTFORK keeps memory from a child, MADV_DOFORK gives it back.
 * Emulators use it for the memory of their guest.
 * Build: cc -static -O2 linux_dontfork.c -o linux_dontfork
 */
#define _GNU_SOURCE
#include <errno.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include <sys/wait.h>
#include <unistd.h>

#define PAGE 4096L
#define SIZE (8L << 20)
#define check(x) do { if (!(x)) { printf("linux_dontfork: FAIL line %d: %s\n", __LINE__, #x); return 1; } } while (0)

#define GONE 100
static void gone(int sig) { (void)sig; _exit(GONE); }

/* The byte that a child finds at this address, or GONE for SIGSEGV. */
static int child_reads(volatile char *at) {
    int status;
    pid_t child = fork();
    if (!child) { signal(SIGSEGV, gone); _exit(*at); }
    if (child < 0 || waitpid(child, &status, 0) != child) return -1;
    return WIFEXITED(status) ? WEXITSTATUS(status) : -1;
}

static long free_kib(void) {
    char line[128];
    long kib = -1;
    FILE *f = fopen("/proc/meminfo", "r");
    while (f && fgets(line, sizeof line, f)) if (sscanf(line, "MemFree: %ld", &kib) == 1) break;
    if (f) fclose(f);
    return kib;
}

/* Parent and child both write next to memory that only the parent has. */
static int both_write(char *from, char *to) {
    int go[2], status;
    char c = 0;
    if (pipe(go)) return 0;
    pid_t child = fork();
    if (!child) {
        if (read(go[0], &c, 1) != 1) _exit(1);
        if (from[-1] != 7 || to[0] != 7) _exit(2);
        from[-1] = 1; to[0] = 1; from[-PAGE] = 1; to[PAGE] = 1;
        _exit(from[-1] != 1 || to[0] != 1);
    }
    from[-1] = 2; to[0] = 2; from[0] = 2; to[-1] = 2;
    if (write(go[1], &c, 1) != 1 || waitpid(child, &status, 0) != child || status) return 0;
    int good = from[-1] == 2 && to[0] == 2 && from[0] == 2 && to[-1] == 2 && from[-PAGE] == 7 && to[PAGE] == 7;
    from[-1] = to[0] = from[0] = to[-1] = 7;
    close(go[0]); close(go[1]);
    return good;
}

int main(void) {
    /* Aligned, so that large pages can be in use. */
    char *all = mmap(0, SIZE + (2L << 20), PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
    check(all != MAP_FAILED);
    char *mem = (char *)(((unsigned long)all + (2L << 20) - 1) & -(2L << 20));
    memset(mem, 7, SIZE);
    check(child_reads(mem) == 7);
    /* Not on the boundaries of a large page */
    char *from = mem + 5 * PAGE, *to = mem + SIZE - 3 * PAGE;
    check(!madvise(from, to - from, MADV_DONTFORK));
    check(child_reads(from) == GONE);
    check(child_reads(mem + SIZE / 2) == GONE);
    check(child_reads(to - 1) == GONE);
    check(child_reads(from - 1) == 7 && child_reads(to) == 7);
    for (long i = 0; i < SIZE; i += PAGE) check(mem[i] == 7);

    check(both_write(from, to));

    /* The child can use the addresses for something else. */
    int status;
    pid_t child = fork();
    if (!child) {
        char *p = mmap(from, to - from, PROT_READ | PROT_WRITE,
                       MAP_PRIVATE | MAP_ANONYMOUS | MAP_FIXED_NOREPLACE, -1, 0);
        if (p != from || p[0] || p[SIZE / 2]) _exit(1);
        memset(p, 9, to - from);
        _exit(from[-1] != 7 || to[0] != 7);
    }
    check(child > 0 && waitpid(child, &status, 0) == child && !status);
    check(from[0] == 7 && mem[SIZE / 2] == 7);

    /* Other rights, a hole and a move keep it, and neighbours do not get it. */
    char *mid = mem + (4L << 20) + 9 * PAGE;
    check(!mprotect(mid, 2 * PAGE, PROT_READ));
    check(child_reads(mid) == GONE && child_reads(mid + 2 * PAGE) == GONE);
    check(!mprotect(mid, 2 * PAGE, PROT_READ | PROT_WRITE) && child_reads(mid) == GONE);
    check(!mprotect(from - PAGE, 2 * PAGE, PROT_READ));
    check(child_reads(from - 1) == 7 && child_reads(from) == GONE);
    check(!mprotect(from - PAGE, 2 * PAGE, PROT_READ | PROT_WRITE));
    check(!munmap(mid, PAGE) && child_reads(mid - 1) == GONE && child_reads(mid + PAGE) == GONE);
    char *moved = mremap(mid + PAGE, 2 * PAGE, 4 * PAGE, MREMAP_MAYMOVE);
    check(moved != MAP_FAILED && moved[0] == 7 && moved[2 * PAGE] == 0);
    check(child_reads(moved) == GONE && child_reads(moved + 3 * PAGE) == GONE);
    check(!madvise(moved, 4 * PAGE, MADV_DOFORK) && child_reads(moved) == 7);
    check(mmap(mid, 3 * PAGE, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS | MAP_FIXED, -1, 0) == mid);
    memset(mid, 7, 3 * PAGE);
    check(child_reads(mid) == 7 && child_reads(mid - 1) == GONE);

    /* Nothing stays behind. Other programs may take a little meanwhile. */
    child_reads(from);
    usleep(500000);
    long before = free_kib(), after = 0;
    for (int i = 0; i < 200; i++) check(child_reads(i % 2 ? from : from - 1) == (i % 2 ? GONE : 7));
    for (int i = 0; i < 20 && (after = free_kib()) < before - 16384; i++) usleep(250000);
    if (getenv("LXE_TEST_MEMORY")) printf("linux_dontfork: %ld KiB less free after 200 forks\n", before - after);
    check(after >= before - 65536);

    check(!madvise(from, PAGE, MADV_DOFORK));
    check(child_reads(from) == 7 && child_reads(from + PAGE) == GONE);
    /* A new mapping in the same place is an ordinary one. */
    check(mmap(from + PAGE, PAGE, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS | MAP_FIXED, -1, 0) == from + PAGE);
    from[PAGE] = 5;
    check(child_reads(from + PAGE) == 5);
    check(!madvise(mem, SIZE, MADV_DOFORK) && child_reads(to - 1) == 7);

    /* Shared memory stays shared or goes away, a child never gets a copy. */
    check(madvise(mem + 1, PAGE, MADV_DONTFORK) == -1 && errno == EINVAL);
    check(!munmap(all, SIZE + (2L << 20)));
    check(madvise(mem, PAGE, MADV_DONTFORK) == -1 && errno == ENOMEM);
    puts("linux_dontfork: PASS");
    return 0;
}
