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
    // Unaligned reads within one sector and across sector boundaries.
    const unsigned offsets[] = {17, 489, 7};
    const unsigned sizes[] = {64, 64, 2048};
    for (unsigned j = 0; j < 3; ++j) {
        uint32_t start = call(SYS_UPTIME_MS, 0, 0, 0);
        for (unsigned i = 0; i < 500000; ++i) {
            if (call(SYS_LSEEK, fd, offsets[j], 0) != offsets[j] ||
                call(SYS_READ, fd, (uintptr_t)buf, sizes[j]) != sizes[j] ||
                buf[0] != 0x5a || buf[sizes[j] - 1] != 0x5a)
                return 14;
        }
        char line[] = "NATIVE_VFS part0 00000000\n";
        line[15] += j;
        report(line, sizeof line - 1, call(SYS_UPTIME_MS, 0, 0, 0) - start);
    }
    call(SYS_CLOSE, fd, 0, 0);

    // A large descriptor table must not penalize unrelated metadata queries.
    uint32_t held[128];
    for (unsigned i = 0; i < 128; ++i) {
        held[i] = call(SYS_OPEN, (uintptr_t)path, 0, 0);
        if (held[i] >= 0x80000000u)
            return 12;
    }
    for (unsigned pass = 0; pass < 3; ++pass) {
        uint32_t start = call(SYS_UPTIME_MS, 0, 0, 0);
        for (unsigned i = 0; i < 500000; ++i) {
            if (call(SYS_STAT, (uintptr_t)path, (uintptr_t)info, 0) || info[1] != sizeof buf)
                return 13;
        }
        char line[] = "NATIVE_VFS stat128 00000000\n";
        report(line, sizeof line - 1, call(SYS_UPTIME_MS, 0, 0, 0) - start);
    }

    // Keep the 128 descriptors open to exercise higher bitmap words.
    // All scratch paths belong to this disposable overlay. A dirty append
    // must be visible to stat and a subsequent seek must flush before read.
    const char *scratch = "/tmp/vfshot-scratch";
    const char *moved = "/tmp/vfshot-moved";
    const char *link = "/tmp/vfshot-link";
    if (!call(SYS_STAT, (uintptr_t)scratch, (uintptr_t)info, 0) ||
        !call(SYS_STAT, (uintptr_t)moved, (uintptr_t)info, 0) ||
        !call(SYS_STAT, (uintptr_t)link, (uintptr_t)info, 0))
        return 4;
    fd = call(SYS_OPEN, (uintptr_t)scratch, 1 | 4, 0);
    if (fd >= 0x80000000u || call(SYS_WRITE, fd, (uintptr_t)"abc", 3) != 3)
        return 5;
    if (call(SYS_STAT, (uintptr_t)scratch, (uintptr_t)info, 0) || info[1] != 3)
        return 6;
    if (call(SYS_WRITE, fd, (uintptr_t)"def", 3) != 3 ||
        call(SYS_LSEEK, fd, 0, 0) != 0 || call(SYS_READ, fd, (uintptr_t)buf, 6) != 6)
        return 7;
    for (unsigned i = 0; i < 6; i++)
        if (buf[i] != 'a' + i)
            return 8;
    call(SYS_CLOSE, fd, 0, 0);
    if (call(SYS_RENAME, (uintptr_t)scratch, (uintptr_t)moved, 0) ||
        call(SYS_SYMLINK, (uintptr_t)"vfshot-moved", (uintptr_t)link, 0))
        return 9;
    if (call(SYS_STAT, (uintptr_t)link, (uintptr_t)info, 0) || info[1] != 6)
        return 10;
    if (call(SYS_UNLINK, (uintptr_t)link, 0, 0) || call(SYS_UNLINK, (uintptr_t)moved, 0, 0))
        return 11;
    for (unsigned i = 0; i < 128; ++i)
        call(SYS_CLOSE, held[i], 0, 0);
    return 0;
}

__attribute__((noreturn, section(".text._start"), force_align_arg_pointer))
void _start(void) {
    call(SYS_EXIT, exercise(), 0, 0);
    __builtin_unreachable();
}
