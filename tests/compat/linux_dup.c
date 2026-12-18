// SPDX-License-Identifier: MIT
// Observe one shared descriptor while a peer repeatedly replaces it.
// Direct guest libc declarations avoid a dependency on i386 host headers.
extern int close(int), dup(int), dup2(int, int), dup3(int, int, int);
extern int open(const char *, int, ...), fcntl(int, int, ...), pipe(int *);
extern int pthread_create(unsigned long *, const void *, void *(*)(void *), void *);
extern int pthread_join(unsigned long, void **);
extern int *__errno_location(void);
extern int printf(const char *, ...), puts(const char *);
extern void exit(int) __attribute__((noreturn));

enum { slot = 777, getfd = 1, getfl = 3, nonblock = 0x800, cloexec = 0x80000,
       dupfd_cloexec = 1030 };
#define ERRNO (*__errno_location())
#define CHECK(e) do { if (!(e)) { printf("DUP FAIL line=%d errno=%d\n", __LINE__, ERRNO); return 1; } } while (0)

struct run {
    int flags, start, stop, gaps, wrong, samples;
};

static void *observe(void *arg) {
    struct run *r = arg;
    do {
        int flags = fcntl(slot, getfd);
        if (flags == -1) ++r->gaps;
        else if (flags != r->flags) ++r->wrong;
        if (++r->samples == 1) __atomic_store_n(&r->start, 1, __ATOMIC_RELEASE);
    } while (!__atomic_load_n(&r->stop, __ATOMIC_ACQUIRE));
    return arg;
}

static int race(int a, int b, int mode) {
    struct run r = {.flags = mode != 0};
    unsigned long t;
    CHECK(dup3(a, slot, r.flags ? cloexec : 0) == slot);
    CHECK(!pthread_create(&t, 0, observe, &r));
    while (!__atomic_load_n(&r.start, __ATOMIC_ACQUIRE)) {}
    for (int i = 0; i < 10000; ++i) {
        int src = i & 1 ? a : b;
        if (mode == 0) CHECK(dup2(src, slot) == slot);
        if (mode == 1) CHECK(dup3(src, slot, cloexec) == slot);
        if (mode == 2) {
            // Only here is an intervening EBADF legitimate. Every
            // published entry must already have FD_CLOEXEC.
            CHECK(!close(slot) && fcntl(src, dupfd_cloexec, slot) == slot);
        }
    }
    __atomic_store_n(&r.stop, 1, __ATOMIC_RELEASE);
    CHECK(!pthread_join(t, 0));
    printf("DUP mode=%d samples=%d gaps=%d wrong=%d\n", mode, r.samples, r.gaps, r.wrong);
    CHECK(!r.wrong && (mode == 2 || !r.gaps));
    return 0;
}

static int check(void) {
    int a = open("/opt/dup64", cloexec), b = open("/opt/dup32", 0);
    CHECK(a >= 0 && b >= 0);
    int f = dup(a);
    CHECK(f >= 0 && !fcntl(f, getfd) && !close(f));
    CHECK(dup3(a, slot, cloexec) == slot && dup2(slot, slot) == slot && fcntl(slot, getfd) == 1);
    CHECK(dup2(-1, slot) == -1 && ERRNO == 9 && fcntl(slot, getfd) == 1);
    CHECK(dup3(slot, slot, 0) == -1 && ERRNO == 22 && fcntl(slot, getfd) == 1);
    CHECK(dup3(a, slot, 1) == -1 && ERRNO == 22 && fcntl(slot, getfd) == 1);
    for (int mode = 0; mode < 3; ++mode) CHECK(!race(a, b, mode));
    CHECK(fcntl(a, 0, 900) == 900 && !fcntl(900, getfd) && !close(900));
    CHECK(fcntl(a, dupfd_cloexec, 1024) == -1 && ERRNO == 22);
    int p[2];
    CHECK(!pipe(p) && fcntl(p[0], 4, nonblock) == 0 && dup2(p[0], slot) == slot);
    CHECK((fcntl(slot, getfl) & nonblock) && !fcntl(slot, getfd));
    CHECK(!close(slot) && !close(p[0]) && !close(p[1]) && !close(a) && !close(b));
    puts("LXE_DUP_OK");
    return 0;
}

#ifdef __i386__
__attribute__((force_align_arg_pointer)) void _start(void) { exit(check()); }
#else
int main(void) { return check(); }
#endif
