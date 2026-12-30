/* Private guest probe. Programs are ended from outside while they receive.
 * Afterwards the network must still work for everybody else. */
#include "../compat/native-start.h"
#include <stdint.h>
#include <sys/syscall.h>

static uint32_t call(uint64_t nr, uint64_t a, uint64_t b, uint64_t c) {
    register uint64_t arg2 __asm__("r10") = b;
    __asm__ volatile("syscall"
                     : "+a"(nr)
                     : "b"(a), "r"(arg2), "d"(c)
                     : "memory", "cc", "rcx", "r11");
    return nr;
}

#include "probe_fetch.h"

static void report(const char *what, uint32_t round) {
    char row[] = "ENDED 00000 ....\n";
    for (int i = 10; i >= 6; i--) {
        row[i] = '0' + round % 10;
        round /= 10;
    }
    for (int i = 0; i < 4; i++)
        row[12 + i] = what[i];
    call(SYS_WRITE, 1, (uintptr_t)row, sizeof row - 1);
}

__attribute__((noreturn, used)) static void start(void) {
    int failed = fetch('s', 64) != 0;
    if (failed)
        report("dead", 0);
    uint32_t round = 0, retries = 0;
    for (; round < ROUNDS && !failed; round++) {
        uint32_t ids[CHILDREN];
        for (int i = 0; i < CHILDREN; i++) {
            ids[i] = call(SYS_FORK, 0, 0, 0);
            if (ids[i] == UINT32_MAX) {
                failed = 1;
            } else if (!ids[i]) {
                /* Without end, until somebody ends it */
                for (;;)
                    fetch('b', 4 * 1024 * 1024);
            }
        }
        call(SYS_SLEEP, 20 + round * 7 % 41, 0, 0);
        for (int i = 0; i < CHILDREN; i++) {
            if (ids[i] == UINT32_MAX)
                continue;
            call(SYS_KILL, ids[i], 9, 0);
            call(SYS_WAITPID, ids[i], 0, 0);
        }
        /* A second attempt: one frame may be lost with the ended program. */
        if (failed)
            report("fork", round + 1);
        else {
            int error;
            failed = after_exit(&error) != 0;
            if (error) {
                retries++;
                char retry[] = "try0";
                retry[3] += error;
                report(retry, round + 1);
            }
        }
        if (failed || round % 100 == 99 || round + 1 == ROUNDS)
            report(failed ? "dead" : "good", round + 1);
    }
    if (!failed)
        report("redo", retries);
    call(SYS_EXIT, failed, 0, 0);
    __builtin_unreachable();
}
