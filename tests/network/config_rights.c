/* Private guest probe. Only root changes the network configuration. */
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
static void report(const char *who, uint32_t what, uint32_t ok) {
    char row[] = "RIGHTS .... 000 denied\n";
    for (int i = 0; i < 4; i++)
        row[7 + i] = who[i];
    for (int i = 14; i >= 12; i--, what /= 10)
        row[i] = '0' + what % 10;
    for (int i = 0; ok && i < 6; i++)
        row[16 + i] = "passed"[i];
    call(SYS_WRITE, 1, (uintptr_t)row, sizeof row - 1);
}
static uint64_t config[4], request[4];

/* 1, 36 and 40 of SYS_NET_CONFIG, then the older call */
static void ask(const char *who) {
    static const uint8_t operations[] = {1, 36, 40};
    for (int i = 0; i < 3; i++) {
        call(SYS_NET_CONFIG, 34, (uintptr_t)config, 0);
        request[0] = operations[i] == 1 ? config[0] : config[3];
        request[1] = config[1];
        report(who, operations[i], call(SYS_NET_CONFIG, operations[i], (uintptr_t)request, 0) != UINT32_MAX);
    }
    report(who, 142, call(SYS_NET_DHCP, (uintptr_t)request, 0, 0) != UINT32_MAX);
}

__attribute__((noreturn, used)) static void start(void) {
    ask("root");
    uint32_t child = call(SYS_FORK, 0, 0, 0);
    if (!child) {
        if (!call(SYS_SET_IDENTITY, 1000, 0, 0) && call(SYS_GETUID, 0, 0, 0) == 1000)
            ask("user");
        call(SYS_EXIT, 0, 0, 0);
    }
    call(SYS_WAITPID, child, 0, 0);
    call(SYS_EXIT, 0, 0, 0);
    __builtin_unreachable();
}
