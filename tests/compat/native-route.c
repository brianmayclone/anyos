// SPDX-License-Identifier: MIT
// Only run this fixture in the isolated, disposable anyOS compatibility VM.
// Change the actual guest network configuration and restore it before exit.
#include <sys/syscall.h>
#include <stdint.h>

static uint32_t call(uint64_t nr, uint64_t a, uint64_t b, uint64_t c) {
    register uint64_t arg2 __asm__("r10") = b;
    __asm__ volatile("syscall" : "+a"(nr) : "b"(a), "r"(arg2), "d"(c), "S"(0)
                     : "memory", "cc", "rcx", "r11");
    return (uint32_t)nr;
}

static uint32_t config(int op, uint8_t *data) {
    return call(SYS_NET_CONFIG, op, (uintptr_t)data, 0);
}

static int exercise(void) {
    uint8_t orig4[24], orig6[80], v6[49], empty[49] = {0};
    uint8_t ipv4[16] = {192, 0, 2, 1, 255, 255, 255, 0};
    uint8_t ipv6[49] = {0x20, 1, 0x0d, 0xb8, [15] = 1, [16] = 64};
    if (config(0, orig4) || config(10, orig6)) return 1;
    for (int i = 0; i < 49; ++i) v6[i] = orig6[i < 17 ? i + 16 : i + 18];
    const char *path = "/System/var/lxe/rootfs/tmp/lxe-route-ready";
    call(SYS_UNLINK, (uintptr_t)path, 0, 0);
    int failed = config(1, empty) || config(11, empty);
    uint32_t tid = call(SYS_SPAWN, (uintptr_t)"/System/bin/lxe", 0,
                        (uintptr_t)"lxe run --user /opt/route64 watch");
    unsigned stat[7];
    int i = 0;
    while (i++ < 250 && call(SYS_STAT, (uintptr_t)path, (uintptr_t)stat, 0))
        call(SYS_SLEEP, 10, 0, 0);
    failed |= i > 250 || config(1, ipv4) || config(11, ipv6) ||
              config(1, ipv4) || config(11, ipv6) || config(1, empty) || config(11, empty);
    i = 0;
    while (i++ < 250 && !call(SYS_STAT, (uintptr_t)path, (uintptr_t)stat, 0))
        call(SYS_SLEEP, 10, 0, 0);
    for (int j = 0; j < 40; ++j)
        failed |= config(1, ipv4) || config(1, empty);
    if (config(4, 0)) {
        failed |= config(2, 0);
        failed |= config(3, 0);
    }
    failed |= config(11, ipv6);
    uint32_t result = call(SYS_WAITPID, tid, 0, 0);
    failed |= config(1, orig4);
    failed |= config(11, v6);
    return failed ? 2 : result;
}

__attribute__((noreturn, section(".text._start"), force_align_arg_pointer))
void _start(void) {
    int rc = exercise();
    if (!rc) {
        const char line[] = "NATIVE_ROUTE_OK\n";
        call(SYS_WRITE, 1, (uintptr_t)line, sizeof line - 1);
    }
    call(SYS_EXIT, rc, 0, 0);
    __builtin_unreachable();
}
