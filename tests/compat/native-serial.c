// Exercise the same COM1 producer as kernel diagnostics with concurrent
// writers. The host checks complete records, sequence and payload.
#include <sys/syscall.h>
#include <stdint.h>

static uint64_t call(uint64_t nr, uint64_t a, uint64_t b, uint64_t c) {
    register uint64_t arg2 __asm__("r10") = b;
    __asm__ volatile("syscall"
                     : "+a"(nr)
                     : "b"(a), "r"(arg2), "d"(c)
                     : "memory", "cc", "rcx", "r11");
    return nr;
}

static int writer(int id) {
    uint32_t fd = call(SYS_OPEN, (uintptr_t)"/dev/console", 1, 0);
    if (fd == UINT32_MAX)
        return 1;
    char row[96] = "SERTX:0:00:";
    const char *digits = "0123456789abcdef";
    row[6] += id;
    for (int i = 11; i < 95; i++)
        row[i] = 'a' + id;
    row[95] = '\n';
    for (int n = 0; n < 256; n++) {
        row[8] = digits[n >> 4];
        row[9] = digits[n & 15];
        if (call(SYS_WRITE, fd, (uintptr_t)row, sizeof row) != sizeof row)
            return 2;
    }
    call(SYS_CLOSE, fd, 0, 0);
    return 0;
}

__attribute__((noreturn, section(".text._start"), force_align_arg_pointer))
void _start(void) {
    uint32_t children[4];
    uint32_t start = call(SYS_UPTIME_MS, 0, 0, 0);
    for (int i = 0; i < 4; i++) {
        children[i] = call(SYS_FORK, 0, 0, 0);
        if (!children[i]) {
            call(SYS_EXIT, writer(i), 0, 0);
            __builtin_unreachable();
        }
    }
    int failed = 0;
    for (int i = 0; i < 4; i++)
        if (children[i] == UINT32_MAX || call(SYS_WAITPID, children[i], 0, 0))
            failed = 1;
    uint32_t duration = call(SYS_UPTIME_MS, 0, 0, 0) - start;
    char msg[] = "SERTX_OK elapsed_ms=0000000000\n";
    for (int i = sizeof msg - 3; i >= 20; --i) {
        msg[i] = '0' + duration % 10;
        duration /= 10;
    }
    if (failed)
        call(SYS_WRITE, 1, (uintptr_t)"SERTX_FAILED\n", 13);
    else
        call(SYS_WRITE, 1, (uintptr_t)msg, sizeof msg - 1);
    call(SYS_EXIT, failed, 0, 0);
    __builtin_unreachable();
}
