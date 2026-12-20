// SPDX-License-Identifier: MIT
// Native userspace check of the Device Manager ABI on an isolated guest.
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
#define emit(s) call(SYS_WRITE, 1, (uintptr_t)(s), sizeof(s) - 1)

void _start(void) {
    uint8_t rows[80 * 128];
    uint32_t fan[16], method;
#define info(id, len) call(SYS_SYSINFO, id, (uintptr_t)rows, len)
    uint32_t n = info(14, 0);
    if (n < 128 && n && info(14, n * 80 - 1) == UINT32_MAX && info(14, n * 80) == n) {
        unsigned seen = 0;
        for (unsigned i = 0; i < n; i++) {
            uint8_t *r = rows + 80 * i;
            if (r[4] == 0x36 && r[5] == 0x1b && r[6] == 5 && r[7] == 0 && r[3] == 2 && !r[12] &&
                !r[48] && r[1] >= 16 && r[1] <= 17)
                seen |= 1 << (r[1] - 16);
            if (r[8] == 2 && r[3] == 1 && r[12] && r[48])
                seen |= 4;
        }
        if (seen == 7)
            emit("PASS PCI\n");
    }
    n = info(13, sizeof(rows));
    for (unsigned i = 0; i < n && i < 64; i++)
        if (rows[i * 32 + 7] == 3 && rows[i * 32 + 11] == 1)
            emit("PASS USB\n");
    if (call(SYS_SYSINFO, 16, (uintptr_t)fan, sizeof(fan)) == 1 && fan[0] == 4660)
        emit("PASS FAN\n");
    if (call(SYS_SYSINFO, 15, (uintptr_t)&method, 4) == 4 && method == 7)
        emit("PASS TPM\n");
    call(SYS_EXIT, 0, 0, 0);
    __builtin_unreachable();
}
