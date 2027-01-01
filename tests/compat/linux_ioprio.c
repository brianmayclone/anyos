// SPDX-License-Identifier: MIT
// Query the default I/O priority used by ionice without changing it.
#ifdef __i386__
enum { IOPRIO_GET=290, GETPID=20, WRITE=4, EXIT=1 };
#else
enum { IOPRIO_GET=252, GETPID=39, WRITE=1, EXIT=60 };
#endif
enum { WHO_PROCESS=1, ESRCH=3, EINVAL=22 };

static long call(long n, long a, long b, long c) {
#ifdef __i386__
    __asm__ volatile ("int $0x80" : "+a"(n) : "b"(a), "c"(b), "d"(c) : "memory", "cc");
#else
    __asm__ volatile ("syscall" : "+a"(n) : "D"(a), "S"(b), "d"(c)
                      : "rcx", "r11", "memory", "cc");
#endif
    return n;
}
#define CHECK(test) do { if (!(test)) return __LINE__; } while (0)

static int probe(void) {
    long pid = call(GETPID, 0, 0, 0);
    CHECK(pid > 0);
    CHECK(call(IOPRIO_GET, WHO_PROCESS, 0, 0) == 0);
    CHECK(call(IOPRIO_GET, WHO_PROCESS, pid, 0) == 0);
    CHECK(call(IOPRIO_GET, WHO_PROCESS, 0x7fffffff, 0) == -ESRCH);
    CHECK(call(IOPRIO_GET, WHO_PROCESS, -1, 0) == -ESRCH);
    CHECK(call(IOPRIO_GET, 0, 0, 0) == -EINVAL);
    CHECK(call(IOPRIO_GET, 4, 0, 0) == -EINVAL);
    return 0;
}

void _start(void) {
    int result = probe();
    static const char ok[] = "LXE_IOPRIO_OK\n";
    if (!result) call(WRITE, 1, (long)ok, sizeof(ok) - 1);
    call(EXIT, result, 0, 0);
    __builtin_unreachable();
}
