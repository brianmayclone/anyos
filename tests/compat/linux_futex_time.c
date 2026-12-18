// SPDX-License-Identifier: MIT
// Absolute waits must use the same subsecond timestamps as clock_gettime.
// Exercise both i386 timespec layouts without a host multilib dependency.
extern long syscall(long, ...);
extern int *__errno_location(void);
extern int printf(const char *, ...), puts(const char *), usleep(unsigned);
extern void exit(int) __attribute__((noreturn));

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

static int probe(int clock_nr, int futex_nr, int wide) {
    CHECK(!wait_for(clock_nr, futex_nr, wide, realtime, 20));
    CHECK(!wait_for(clock_nr, futex_nr, wide, realtime, 0));
    CHECK(!wait_for(clock_nr, futex_nr, wide, monotonic, 20));
    return 0;
}

#ifdef __i386__
__attribute__((force_align_arg_pointer)) void _start(void) {
    if (probe(265, 240, 0) || probe(403, 422, 1)) exit(1);
    puts("LXE_FUTEX_TIME_OK");
    exit(0);
}
#else
int main(void) {
    CHECK(!probe(228, 202, 1));
    puts("LXE_FUTEX_TIME_OK");
    return 0;
}
#endif
