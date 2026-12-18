// SPDX-License-Identifier: MIT
// Absolute waits must use the same subsecond timestamps as clock_gettime.
// Exercise both i386 timespec layouts without a host multilib dependency.
extern long syscall(long, ...);
extern int *__errno_location(void);
extern int fork(void), kill(int, int), waitpid(int, int *, int);
extern int close(int), ftruncate(int, long), munmap(void *, unsigned long);
extern void *mmap(void *, unsigned long, int, int, int, long);
extern void _exit(int) __attribute__((noreturn));
extern int printf(const char *, ...), puts(const char *), usleep(unsigned);
extern void exit(int) __attribute__((noreturn));
extern int pthread_create(unsigned long *, const void *, void *(*)(void *), void *);
extern int pthread_join(unsigned long, void **);
extern int pipe2(int *, int);
extern long send(int, const void *, unsigned long, int);
extern long read(int, void *, unsigned long), write(int, const void *, unsigned long);
struct pollfd { int fd; short events, revents; };
extern int poll(struct pollfd *, unsigned long, int);

enum { realtime = 0, monotonic = 1, bitset = 9, wall = 256, private = 128,
       timeout = 110, mismatch = 11 };
union timespec {
    long long wide[2];
    int short_time[2];
};
#define ERRNO (*__errno_location())
#define CHECK(e) do { if (!(e)) { printf("FUTEX TIME FAIL line=%d errno=%d\n", __LINE__, ERRNO); return 1; } } while (0)

static long ms(const union timespec *t, int wide) {
    return (long)(wide ? t->wide[1] : t->short_time[1]) / 1000000;
}

static int wait_for(int clock_nr, int futex_nr, int wide, int clock, int delay) {
    union timespec deadline = {0}, start = {0}, end = {0};
    int word = 0;
    CHECK(!syscall(clock_nr, clock, &deadline));
    if (clock == realtime) {
        // Make a whole-second truncation observable independently of boot time.
        long offset = ms(&deadline, wide);
        if (offset < 400 || offset >= 850) {
            CHECK(!usleep((unsigned)((1400 - offset) % 1000) * 1000));
        }
    }
    CHECK(!syscall(clock_nr, monotonic, &start));
    CHECK(!syscall(clock_nr, clock, &deadline));
    long fraction = ms(&deadline, wide);
    if (wide) {
        deadline.wide[1] += delay * 1000000;
        if (deadline.wide[1] >= 1000000000) {
            deadline.wide[1] -= 1000000000;
            ++deadline.wide[0];
        }
    } else {
        deadline.short_time[1] += delay * 1000000;
        if (deadline.short_time[1] >= 1000000000) {
            deadline.short_time[1] -= 1000000000;
            ++deadline.short_time[0];
        }
    }
    int op = bitset | (clock == realtime ? wall : private);
    CHECK(syscall(futex_nr, &word, op, 1, &deadline, 0, 1) == -1 && ERRNO == mismatch);
    CHECK(syscall(futex_nr, &word, op, 0, &deadline, 0, 1) == -1 && ERRNO == timeout);
    CHECK(!syscall(clock_nr, monotonic, &end));
    long diff = wide ? end.wide[0] - start.wide[0] : end.short_time[0] - start.short_time[0];
    long elapsed = diff * 1000 + ms(&end, wide) - ms(&start, wide);
    printf("FUTEX TIME nr=%d clock=%d fraction=%ld ms requested=%d elapsed=%ld ms\n",
           futex_nr, clock, fraction, delay, elapsed);
    CHECK(elapsed + 2 >= delay && elapsed < delay + 200);
    return 0;
}

// A dying waiter must not steal a wake-one from a surviving process.
// Move each child to the second word via a different virtual mapping.
// A successful CMP_REQUEUE proves the child was queued before SIGKILL.
static int teardown(int clock_nr, int futex_nr, int memfd_nr) {
    enum { cmp_requeue = 4, wake_bitset = 10, mask = 4 };
    int fd = syscall(memfd_nr, "futex", 1);
    CHECK(fd >= 0 && !ftruncate(fd, 4096));
    int *p = mmap(0, 4096, 3, 1, fd, 0);
    int *alias = mmap(0, 4096, 3, 1, fd, 0);
    CHECK(p != (void *)-1 && alias != (void *)-1 && p != alias);
    CHECK(!close(fd));
    int child[2], status;
    for (int i = 0; i < 2; ++i) {
        child[i] = fork();
        CHECK(child[i] >= 0);
        if (!child[i]) {
            long long deadline[2] = {0};
            if (syscall(clock_nr, monotonic, deadline)) _exit(2);
            deadline[0] += 3;
            _exit(syscall(futex_nr, p, bitset, 0, deadline, 0, mask) != 0);
        }
        int moved = 0;
        for (int j = 0; j < 500 && !moved; ++j) {
            moved = syscall(futex_nr, alias, cmp_requeue, 0, 1, alias + 1, 0);
            if (!moved) usleep(1000);
        }
        CHECK(moved == 1);
    }
    CHECK(!kill(child[0], 9));
    CHECK(waitpid(child[0], &status, 0) == child[0] && (status & 127) == 9);
    CHECK(!syscall(futex_nr, alias, wake_bitset, 1, 0, 0, mask));
    CHECK(!syscall(futex_nr, alias + 1, wake_bitset, 1, 0, 0, 2));
    CHECK(!syscall(futex_nr, p + 1, wake_bitset | private, 1, 0, 0, mask));
    CHECK(syscall(futex_nr, alias + 1, wake_bitset, 1, 0, 0, mask) == 1);
    CHECK(waitpid(child[1], &status, 0) == child[1] && !status);
    CHECK(!syscall(futex_nr, alias + 1, wake_bitset, 1, 0, 0, mask));
    CHECK(!munmap(p, 4096) && !munmap(alias, 4096));
    return 0;
}

// A worker cannot signal its caller until the thread polling a wakeup
// pipe exits. Keep both waits bounded so a missing pipe wake fails fast.
struct chain {
    int fd[2], futex_nr;
    _Atomic int polling, done;
};

static void *poller(void *arg) {
    struct chain *c = arg;
    struct pollfd p = { c->fd[0], 1, 0 };
    char ch;
    c->polling = 1;
    if (poll(&p, 1, 1000) != 1 || !(p.revents & 1)) return 0;
    return read(p.fd, &ch, 1) == 1 && ch == 'w' ? c : 0;
}

static void *worker(void *arg) {
    struct chain *c = arg;
    unsigned long tid;
    void *result = 0;
    if (!pthread_create(&tid, 0, poller, c)) {
        for (int i = 0; i < 500 && !c->polling; ++i) usleep(1000);
        usleep(20000);
        // MSG_NOSIGNAL, then the write fallback only on ENOTSOCK.
        if (send(c->fd[1], "w", 1, 0x4000) == -1 && ERRNO == 88)
            write(c->fd[1], "w", 1);
        if (pthread_join(tid, &result)) result = 0;
    }
    c->done = 1;
    syscall(c->futex_nr, &c->done, 1 | private, 1, 0, 0, 0);
    return result;
}

static int wake_chain(int clock_nr, int futex_nr) {
    struct chain c = { .futex_nr = futex_nr };
    CHECK(!pipe2(c.fd, 0x800));
    long long deadline[2] = {0};
    CHECK(!syscall(clock_nr, monotonic, deadline));
    deadline[0] += 3;
    unsigned long tid;
    CHECK(!pthread_create(&tid, 0, worker, &c));
    while (!c.done) {
        long n = syscall(futex_nr, &c.done, bitset | private, 0, deadline, 0, ~0u);
        CHECK(!n || (n == -1 && ERRNO == mismatch));
    }
    void *result;
    CHECK(!pthread_join(tid, &result) && result == &c);
    CHECK(!close(c.fd[0]) && !close(c.fd[1]));
    puts("FUTEX POLL JOIN PASS");
    return 0;
}

static int probe(int clock_nr, int futex_nr, int wide) {
    CHECK(!wait_for(clock_nr, futex_nr, wide, realtime, 20));
    CHECK(!wait_for(clock_nr, futex_nr, wide, realtime, 0));
    CHECK(!wait_for(clock_nr, futex_nr, wide, monotonic, 20));
    return 0;
}

#ifdef __i386__
__attribute__((force_align_arg_pointer)) void _start(void) {
    if (probe(265, 240, 0) || probe(403, 422, 1) || teardown(403, 422, 356) || wake_chain(403, 422)) exit(1);
    puts("LXE_FUTEX_TIME_OK");
    exit(0);
}
#else
int main(void) {
    CHECK(!probe(228, 202, 1));
    CHECK(!teardown(228, 202, 319));
    CHECK(!wake_chain(228, 202));
    puts("LXE_FUTEX_TIME_OK");
    return 0;
}
#endif
