// SPDX-License-Identifier: MIT
// Raw Linux pselect6 accepts a pair of words pointing to a kernel sigset.
// Use the exact same test on the Linux host and on both LXE ABIs.
#include <stddef.h>

#ifdef __i386__
extern long syscall(long, ...);
extern int *__errno_location(void);
extern int pipe(int *);
extern int close(int);
extern int dup2(int, int);
extern int write(int, const void *, unsigned);
extern int puts(const char *);
extern void exit(int) __attribute__((noreturn));
#define errno (*__errno_location())
#define NR_PSELECT 308
#define NR_SIGMASK 175
#define EINVAL 22
#define EBADF 9
#define EFAULT 14
#else
#include <errno.h>
#include <stdio.h>
#include <sys/syscall.h>
#include <unistd.h>
#define NR_PSELECT SYS_pselect6
#define NR_SIGMASK SYS_rt_sigprocmask
#endif

typedef unsigned long word;
typedef unsigned long long mask_t;
struct mask_pair { const mask_t *mask; word bytes; };
union timeout {
    struct { long sec, ns; word guard; } native;
    struct { long long sec, ns; word guard; } wide;
};
enum { HIGH = 67, BITS = 8 * sizeof(word), INDEX = HIGH / BITS };
#define CANARY 0x2468ace0u
#define CHECK(condition) do { if (!(condition)) return __LINE__; } while (0)

static int probe(long nr, int wide) {
    int fd[2];
    CHECK(pipe(fd) == 0);
    CHECK(fd[0] != HIGH && fd[1] >= 0 && fd[1] < BITS);
    CHECK(dup2(fd[0], HIGH) == HIGH);
    mask_t empty = 0, blocked = 1u << 9, old = 0, current = 0;
    struct mask_pair mask = {&empty, sizeof(empty)};
    CHECK(syscall(NR_SIGMASK, 2, &blocked, &old, sizeof(old)) == 0);
    union timeout t = {0};
    if (wide) {
        t.wide.ns = 3000000;
        t.wide.guard = CANARY;
    } else {
        t.native.ns = 3000000;
        t.native.guard = CANARY;
    }
    word readers[INDEX + 2] = {0};
    word bit = 1ul << (HIGH % BITS);
    readers[INDEX] = bit;
    readers[INDEX + 1] = CANARY;
    CHECK(syscall(nr, HIGH + 1, readers, 0, 0, &t, &mask) == 0);
    CHECK(readers[INDEX] == 0 && readers[INDEX + 1] == CANARY);
    CHECK(wide ? (t.wide.ns == 0 && t.wide.guard == CANARY)
               : (t.native.ns == 0 && t.native.guard == CANARY));
    CHECK(syscall(NR_SIGMASK, 2, 0, &current, sizeof(current)) == 0 && current == blocked);

    CHECK(write(fd[1], "x", 1) == 1);
    readers[INDEX] = bit;
    if (wide)
        t.wide.sec = 1LL << 33; // time64 with nonzero upper word
    CHECK(syscall(nr, HIGH + 1, readers, 0, 0, &t, &mask) == 1);
    CHECK(readers[INDEX] == bit && readers[INDEX + 1] == CANARY);
    CHECK(!wide || (t.wide.sec > (1LL << 32) && t.wide.guard == CANARY));
    word outputs[2] = {1ul << fd[1], CANARY};
    CHECK(syscall(nr, fd[1] + 1, 0, outputs, 0, 0, &mask) == 1);
    CHECK(outputs[0] == 1ul << fd[1] && outputs[1] == CANARY);

    if (wide) {
        t.wide.sec = 0;
        t.wide.ns = 1000000000;
    } else {
        t.native.ns = 1000000000;
    }
    CHECK(syscall(nr, 0, 0, 0, 0, &t, 0) == -1 && errno == EINVAL);
    t = (union timeout){0};
    mask.bytes = 4;
    CHECK(syscall(nr, 0, 0, 0, 0, &t, &mask) == -1 && errno == EINVAL);
    CHECK(syscall(nr, 0, 0, 0, 0, &t, (void *)-4) == -1 && errno == EFAULT);
    CHECK(syscall(nr, 0, 0, 0, 0, (void *)-4, 0) == -1 && errno == EFAULT);
    CHECK(close(HIGH) == 0);
    mask.bytes = 8;
    CHECK(syscall(nr, HIGH + 1, readers, 0, 0, &t, &mask) == -1 && errno == EBADF);
    CHECK(readers[INDEX] == bit && readers[INDEX + 1] == CANARY);
    CHECK(syscall(NR_SIGMASK, 2, &old, &current, sizeof(old)) == 0 && current == blocked);
    CHECK(close(fd[0]) == 0 && close(fd[1]) == 0);
    return 0;
}

#ifdef __i386__
__attribute__((force_align_arg_pointer)) void _start(void) {
    int err = probe(NR_PSELECT, 0);
    if (!err)
        err = probe(413, 1);
    if (!err)
        puts("LXE_PSELECT_I386_OK");
    exit(err);
}
#else
int main(void) {
    int err = probe(NR_PSELECT, 1);
    if (!err)
        puts("LXE_PSELECT_AMD64_OK");
    return err;
}
#endif
