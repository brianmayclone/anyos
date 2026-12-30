/* Private guest probe. Traffic and silence in turns, for as long as it takes
 * an adapter, a neighbour entry or a switch to fall asleep. Every transfer is
 * checked, and the first one after a pause must work at once. */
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

static void report(uint32_t round, uint32_t seconds, int error) {
    char row[] = "SOAK round=0000 pause=000 err=0\n";
    for (int i = 14; i >= 11; i--, round /= 10)
        row[i] = '0' + round % 10;
    for (int i = 24; i >= 22; i--, seconds /= 10)
        row[i] = '0' + seconds % 10;
    row[30] = '0' + error;
    call(SYS_WRITE, 1, (uintptr_t)row, sizeof row - 1);
}

__attribute__((noreturn, used)) static void start(void) {
    static const uint32_t pauses[] = {5, 65, 20, 130};
    int first_error = 0;
    uint32_t begin = call(SYS_UPTIME_MS, 0, 0, 0);
    for (uint32_t round = 0; call(SYS_UPTIME_MS, 0, 0, 0) - begin < SECONDS * 1000u; round++) {
        uint32_t pause = pauses[round % 4];
        /* The first attempt after the pause counts. */
        int error = fetch('s', 64);
        for (int i = 0; i < 100 && !error; i++)
            error = fetch('s', 64);
        for (int i = 0; i < 8 && !error; i++)
            error = fetch('b', 4 * 1024 * 1024);
        if (!first_error)
            first_error = error;
        report(round, pause, error);
        call(SYS_SLEEP, pause * 1000, 0, 0);
    }
    int last = fetch('s', 64);
    report(9999, 0, last ? last : first_error);
    call(SYS_EXIT, 0, 0, 0);
    __builtin_unreachable();
}
