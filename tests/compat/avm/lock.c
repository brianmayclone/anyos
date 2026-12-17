// Native anyOS probe for the disposable exFAT AVM fixtures.
#include <stdint.h>
#include <sys/syscall.h>

static uint32_t call(uint64_t nr, uint64_t a, uint64_t b, uint64_t c) {
    register uint64_t arg2 __asm__("r10") = b;
    __asm__ volatile("syscall" : "+a"(nr)
                     : "b"(a), "r"(arg2), "d"(c)
                     : "memory", "cc", "rcx", "r11");
    return (uint32_t)nr;
}

static int32_t acquire(const char *path) {
    return (int32_t)call(SYS_OPEN, (uintptr_t)path, 1 | 0x40, 0); // O_WRITE | O_EXLOCK
}

static int run(void) {
    const char *path = "/primary.avmdisk";
    int32_t first = acquire(path);
    if (first < 0)
        return 1;
    int32_t dup = (int32_t)call(SYS_DUP, first, 0, 0);
    if (dup < 0 || call(SYS_CLOSE, first, 0, 0))
        return 2;
    // dup still owns the open description. A second opener, including one
    // spelling the name differently on exFAT, must fail without blocking.
    if (acquire(path) != -11 || acquire("/PRIMARY.AVMDISK") != -11)
        return 3;
    if (call(SYS_CLOSE, dup, 0, 0))
        return 4;
    int32_t second = acquire(path);
    if (second < 0 || call(SYS_CLOSE, second, 0, 0))
        return 5;
    return 0;
}

__attribute__((noreturn, section(".text._start"), force_align_arg_pointer))
void _start(void) {
    int rc = run();
    const char *msg = rc ? "AVM LOCK FAIL\n" : "AVM LOCK PASS\n";
    call(SYS_WRITE, 1, (uintptr_t)msg, sizeof("AVM LOCK PASS\n") - 1);
    call(SYS_EXIT, rc, 0, 0);
    __builtin_unreachable();
}
