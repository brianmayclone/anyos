// SPDX-License-Identifier: MIT
// tests/libc64/run.sh wait_crash_ownership.c LOG --expect "ownership PASS" --expect "ownership PASS"
#include <signal.h>
#include <stdio.h>
#include <sys/syscall.h>
#include <sys/wait.h>
#include <unistd.h>

extern long _syscall(long, long, long, long, long, long);
#define CHECK(test) do { if (!(test)) return __LINE__; } while (0)
enum { SERIAL_VERBOSE = 283, THREAD_INFO_EX = 313, DETACH = 314, BLOCKED = 2, TERMINATED = 3 };
enum { EMPTY = 0xffffffffu, LIVE = 0xfffffffeu, FAULT = 128 + SIGILL };
static unsigned *gate;

static unsigned now(void) {
    return _syscall(SYS_UPTIME_MS, 0, 0, 0, 0, 0);
}

static int retry(unsigned start) {
    _syscall(SYS_SLEEP_US, 1000, 0, 0, 0, 0);
    return now() - start < 5000;
}

static unsigned poll(int pid, unsigned *which) {
    return _syscall(SYS_WAITPID, pid, (long)which, WNOHANG, 0, 0);
}

// Observing termination through thread info cannot register a parent wait.
static int ended(int pid, unsigned parent) {
    unsigned info[2], start = now();
    do {
        if (_syscall(THREAD_INFO_EX, pid, (long)info, sizeof info, 0, 0) != sizeof info)
            return 0;
        if (info[1] == TERMINATED) return info[0] == parent;
    } while (retry(start));
    return 0;
}

static int crash_child(int fd, unsigned parent) {
    int pid = fork();
    if (pid) return pid;
    gate = (void *)_syscall(SYS_SHM_MAP, fd, 0, 0, 0, 0);
    if ((long)gate <= 0) _exit(1);
    unsigned start = now();
    while (!__atomic_load_n(gate, __ATOMIC_ACQUIRE)) {
        if (!retry(start)) _exit(2);
    }
    if (_syscall(SYS_GETPPID, 0, 0, 0, 0, 0) != parent) _exit(3);
    __builtin_trap();
}

static int run(void) {
    int fd = _syscall(SYS_SHM_CREATE, 4096, 0, 0, 0, 0);
    CHECK(fd > 0);
    gate = (void *)_syscall(SYS_SHM_MAP, fd, 0, 0, 0, 0);
    CHECK((long)gate > 0);
    unsigned parent = _syscall(SYS_GETPID, 0, 0, 0, 0, 0);
    CHECK(parent > 0);

    // Only the sibling polls the victim. The parent collects the sibling by PID.
    __atomic_store_n(gate, 0, __ATOMIC_RELEASE);
    int a = crash_child(fd, parent);
    CHECK(a > 0);
    int sibling = fork();
    if (!sibling) _exit(poll(a, NULL) == LIVE ? 0 : 1);
    CHECK(sibling > 0 && ended(sibling, parent) && poll(sibling, NULL) == 0);
    __atomic_store_n(gate, 1, __ATOMIC_RELEASE);
    CHECK(ended(a, 0) && poll(-1, NULL) == EMPTY);
    CHECK(poll(a, NULL) == FAULT && poll(a, NULL) == EMPTY);

    // Detaching revokes the parent's earlier registration.
    __atomic_store_n(gate, 0, __ATOMIC_RELEASE);
    a = crash_child(fd, 0);
    CHECK(a > 0 && poll(a, NULL) == LIVE);
    CHECK(!_syscall(DETACH, a, 0, 0, 0, 0));
    __atomic_store_n(gate, 1, __ATOMIC_RELEASE);
    CHECK(ended(a, 0) && poll(-1, NULL) == EMPTY);
    CHECK(poll(a, NULL) == FAULT && poll(a, NULL) == EMPTY);

    // A completed blocking wait must leave no stale waiter on the other
    // child. An independent parent poll on that child must survive it.
    for (int registered = 0; registered <= 1; ++registered) {
        __atomic_store_n(gate, 0, __ATOMIC_RELEASE);
        a = crash_child(fd, parent);
        CHECK(a > 0);
        if (registered) CHECK(poll(a, NULL) == LIVE);
        sibling = fork();
        if (!sibling) {
            unsigned info[2], start = now();
            do {
                if (_syscall(THREAD_INFO_EX, parent, (long)info, sizeof info, 0, 0)
                    == sizeof info && info[1] == BLOCKED) _exit(37);
            } while (retry(start));
            _exit(1);
        }
        CHECK(sibling > 0);
        unsigned which = 0;
        CHECK(_syscall(SYS_WAITPID, -1, (long)&which, 0, 0, 0) == 37);
        CHECK(which == (unsigned)sibling);
        __atomic_store_n(gate, 1, __ATOMIC_RELEASE);
        CHECK(ended(a, registered ? parent : 0));
        CHECK(poll(registered ? -1 : a, NULL) == FAULT);
        CHECK(poll(a, NULL) == EMPTY && poll(-1, NULL) == EMPTY);
    }

    // One poll must register both children. Let both fault before collecting either.
    __atomic_store_n(gate, 0, __ATOMIC_RELEASE);
    a = crash_child(fd, parent);
    CHECK(a > 0);
    int b = crash_child(fd, parent);
    CHECK(b > 0 && b != a && poll(-1, NULL) == LIVE);
    __atomic_store_n(gate, 1, __ATOMIC_RELEASE);
    CHECK(ended(a, parent) && ended(b, parent));
    unsigned first = 0, second = 0;
    CHECK(poll(-1, &first) == FAULT && poll(-1, &second) == FAULT);
    CHECK((first == a && second == b) || (first == b && second == a));
    CHECK(poll(-1, NULL) == EMPTY && poll(a, NULL) == EMPTY && poll(b, NULL) == EMPTY);
    // Detach after termination. Only the second child has an independent
    // poll from a sibling. The parent's registration must not pin the first.
    __atomic_store_n(gate, 0, __ATOMIC_RELEASE);
    a = crash_child(fd, parent);
    CHECK(a > 0);
    b = crash_child(fd, parent);
    CHECK(b > 0 && poll(-1, NULL) == LIVE);
    sibling = fork();
    if (!sibling) _exit(poll(b, NULL) == LIVE ? 0 : 1);
    CHECK(sibling > 0 && ended(sibling, parent) && poll(sibling, NULL) == 0);
    __atomic_store_n(gate, 1, __ATOMIC_RELEASE);
    CHECK(ended(a, parent) && ended(b, parent));
    CHECK(!_syscall(DETACH, a, 0, 0, 0, 0));
    CHECK(!_syscall(DETACH, b, 0, 0, 0, 0));
    CHECK(poll(-1, NULL) == EMPTY);
    unsigned start = now();
    while (now() - start < 6000) _syscall(SYS_SLEEP_US, 10000, 0, 0, 0, 0);
    unsigned info[2];
    CHECK((unsigned)_syscall(THREAD_INFO_EX, a, (long)info, sizeof info, 0, 0) == EMPTY);
    CHECK(poll(a, NULL) == EMPTY);
    CHECK(ended(b, 0) && poll(b, NULL) == FAULT && poll(b, NULL) == EMPTY);
    CHECK(!_syscall(SYS_SHM_UNMAP, fd, 0, 0, 0, 0));
    CHECK(!_syscall(SYS_SHM_DESTROY, fd, 0, 0, 0, 0));
    return 0;
}

int main(void) {
    _syscall(SERIAL_VERBOSE, 1, 0, 0, 0, 0);
    int error = run();
    char line[64];
    int n = error ? snprintf(line, sizeof line, "ownership FAIL line %d\n", error)
                  : snprintf(line, sizeof line, "ownership PASS\n");
    write(1, line, n);
    for (;;) sleep(1);
}
