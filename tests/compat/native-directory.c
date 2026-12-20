// Run on a disposable anyOS exFAT system disk. Verify with check-directory.py.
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

__attribute__((noreturn, section(".text._start"), force_align_arg_pointer))
void _start(void) {
#ifdef REOPEN
    const int flags = 0;
    const int ready = 1;
#else
    const int flags = 1 | 4;
    const int ready = !call(SYS_MKDIR, (uintptr_t)"/Users/Shared/growth-test", 0755, 0);
#endif
    char item[] = "/Users/Shared/growth-test/000-mixed-length-file.txt";
    unsigned i = 0;
    if (ready) {
        for (; i < 470; ++i) {
            unsigned start = sizeof("/Users/Shared/growth-test/") - 1;
            item[start] = '0' + i / 100;
            item[start + 1] = '0' + (i / 10) % 10;
            item[start + 2] = '0' + i % 10;
            item[start + 3] = i % 2 ? '-' : 0;
            int fd = (int)call(SYS_OPEN, (uintptr_t)item, flags, 0);
            if (fd < 0)
                break;
            call(SYS_CLOSE, fd, 0, 0);
        }
    }
    const char *msg = i == 470 ? "GROWTH_OK\n" : "GROW_FAIL\n";
    call(SYS_WRITE, 1, (uintptr_t)msg, 10);
    call(SYS_EXIT, i != 470, 0, 0);
    __builtin_unreachable();
}
