// Native anyOS hot metadata and seek/read probe. See tests/compat/README.md.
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


static void report(char *line, unsigned length, uint32_t elapsed) {
    for (unsigned i = 0; i < 8; ++i) {
        line[length - 2 - i] = '0' + elapsed % 10;
        elapsed /= 10;
    }
    call(SYS_WRITE, 1, (uintptr_t)line, length);
}

static int exercise(void) {
    const char *path = "/System/var/lxe/rootfs/opt/vfsdata";
    uint8_t buf[4096];
    uint32_t info[7];
    uint32_t fd = call(SYS_OPEN, (uintptr_t)path, 0, 0);
    if (fd >= 0x80000000u)
        return 1;
    for (unsigned pass = 0; pass < 3; ++pass) {
        uint32_t start = call(SYS_UPTIME_MS, 0, 0, 0);
        for (unsigned i = 0; i < 500000; i++) {
            if (call(SYS_STAT, (uintptr_t)path, (uintptr_t)info, 0) || info[1] != sizeof buf)
                return 2;
        }
        char stat_line[] = "NATIVE_VFS stat 00000000\n";
        report(stat_line, sizeof stat_line - 1, call(SYS_UPTIME_MS, 0, 0, 0) - start);
        start = call(SYS_UPTIME_MS, 0, 0, 0);
        for (unsigned i = 0; i < 500000; i++) {
            if (call(SYS_LSEEK, fd, 0, 0) != 0 ||
                call(SYS_READ, fd, (uintptr_t)buf, sizeof buf) != sizeof buf ||
                buf[0] != 0x5a || buf[4095] != 0x5a)
                return 3;
        }
        char read_line[] = "NATIVE_VFS read 00000000\n";
        report(read_line, sizeof read_line - 1, call(SYS_UPTIME_MS, 0, 0, 0) - start);
    }
    call(SYS_CLOSE, fd, 0, 0);
    return 0;
}

__attribute__((noreturn, section(".text._start"), force_align_arg_pointer))
void _start(void) {
    call(SYS_EXIT, exercise(), 0, 0);
    __builtin_unreachable();
}
