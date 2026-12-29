// SPDX-License-Identifier: MIT
// tests/libc64/run.sh wait_crash.c LOG
// Compare an explicit exit with a user fault of the same numerical status.
#include <signal.h>
#include <stdio.h>
#include <string.h>
#include <sys/syscall.h>
#include <sys/wait.h>
#include <unistd.h>

extern long _syscall(long, long, long, long, long, long);
#define CHECK(test) do { if (!(test)) return __LINE__; } while (0)
enum { SERIAL_VERBOSE = 283, THREAD_INFO_EX = 313, BLOCKED = 2, TERMINATED = 3, INFO_FAILED = -2 };
enum timing { IMMEDIATE, DELAYED, BLOCKING };
static unsigned *phase;

static unsigned now(void) {
    return _syscall(SYS_UPTIME_MS, 0, 0, 0, 0, 0);
}

static void pause_ms(unsigned ms) {
    _syscall(SYS_SLEEP_US, ms * 1000, 0, 0, 0, 0);
}

// Query thread state without consuming its wait status.
static int state(int pid) {
    unsigned info[2];
    long n = _syscall(THREAD_INFO_EX, pid, (long)info, sizeof info, 0, 0);
    if ((unsigned)n == 0xffffffffu) return INFO_FAILED;
    return n == sizeof info ? (int)info[1] : -1;
}

static int reached(unsigned expected) {
    unsigned start = now();
    while (__atomic_load_n(phase, __ATOMIC_ACQUIRE) != expected) {
        if (now() - start >= 5000) return 0;
        pause_ms(1);
    }
    return 1;
}

static int child(int fd, int parent, int fault, enum timing when) {
    phase = (void *)_syscall(SYS_SHM_MAP, fd, 0, 0, 0, 0);
    CHECK((long)phase > 0);
    __atomic_store_n(phase, 1, __ATOMIC_RELEASE);
    CHECK(reached(2));
    if (when == BLOCKING) {
        unsigned start = now();
        while (state(parent) != BLOCKED) {
            CHECK(now() - start < 5000);
            pause_ms(1);
        }
        __atomic_store_n(phase, 3, __ATOMIC_RELEASE);
    }
    if (fault) __builtin_trap();
    return 128 + SIGILL;
}

static unsigned collect(int target, unsigned *which, int options) {
    return _syscall(SYS_WAITPID, target, (long)which, options, 0, 0);
}

static int observe(int fd, int fault, int targeted, enum timing when) {
    __atomic_store_n(phase, 0, __ATOMIC_RELEASE);
    int parent = _syscall(SYS_GETPID, 0, 0, 0, 0, 0);
    CHECK(parent > 0);
    int pid = fork();
    if (!pid) _exit(child(fd, parent, fault, when));
    CHECK(pid > 0 && reached(1));
    int target = targeted ? pid : -1;
    if (when != BLOCKING) CHECK(collect(target, NULL, WNOHANG) == 0xfffffffeu);
    int after = -1;
    unsigned which = 0, code;
    __atomic_store_n(phase, 2, __ATOMIC_RELEASE);
    if (when == BLOCKING) {
        // No sleep between releasing the child and entering the blocking wait.
        code = collect(target, &which, 0);
        CHECK(__atomic_load_n(phase, __ATOMIC_ACQUIRE) == 3);
    } else {
        if (when == DELAYED) {
            unsigned start = now();
            while (state(pid) != TERMINATED) {
                CHECK(now() - start < 5000);
                pause_ms(1);
            }
            // Cross the five-second threshold for reaping detached threads.
            start = now();
            while (now() - start < 6000) pause_ms(10);
            after = state(pid);
            CHECK(after == TERMINATED || after == INFO_FAILED);
        }
        unsigned start = now();
        do {
            code = collect(target, &which, WNOHANG);
            if (which || code != 0xfffffffeu) break;
            pause_ms(1);
        } while (now() - start < 5000);
    }

    // A successful collection must consume the status for both wait forms.
    unsigned direct = collect(pid, NULL, WNOHANG);
    unsigned again = collect(-1, NULL, WNOHANG);
    char line[160];
    snprintf(line, sizeof line, "wait fault=%d seal=0 pid=%d targeted=%d which=%u code=%x direct=%x again=%x after=%d\n",
             fault, pid, targeted, which, code, direct, again, after);
    write(1, line, strlen(line));
    CHECK(again == 0xffffffffu);
    // Keep collecting comparison rows after a missed or reaped fault.
    if (!which && code == 0xffffffffu &&
        (direct == 128 + SIGILL || (after == INFO_FAILED && direct == 0xffffffffu))) return -1;
    CHECK(code == 128 + SIGILL);
    CHECK(which == (targeted ? 0u : (unsigned)pid));
    CHECK(direct == 0xffffffffu);
    return 0;
}

static int run(void) {
    int fd = _syscall(SYS_SHM_CREATE, 4096, 0, 0, 0, 0);
    CHECK(fd > 0);
    phase = (void *)_syscall(SYS_SHM_MAP, fd, 0, 0, 0, 0);
    CHECK((long)phase > 0);
    int result = 0;
    for (int when = IMMEDIATE; when <= BLOCKING; ++when) {
        if (when == BLOCKING) write(1, "blocking waits\n", 15);
        for (int fault = 0; fault <= 1; ++fault) {
            for (int targeted = 0; targeted <= 1; ++targeted) {
                int status = observe(fd, fault, targeted, when);
                if (status > 0) return status;
                if (status < 0) result = 1;
            }
        }
    }
    CHECK(!_syscall(SYS_SHM_UNMAP, fd, 0, 0, 0, 0));
    CHECK(!_syscall(SYS_SHM_DESTROY, fd, 0, 0, 0, 0));
    return result;
}

int main(void) {
    _syscall(SERIAL_VERBOSE, 1, 0, 0, 0, 0);
    // Keep the first records clear of concurrent boot messages.
    pause_ms(1500);
    int code = run();
    char line[80];
    snprintf(line, sizeof line, "native exit=%d CLIENT %s\n", code, code ? "FAIL" : "PASS");
    write(1, line, strlen(line));
    for (;;) sleep(1);
}
