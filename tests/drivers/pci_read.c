// Userspace probe for the two QEMU pci-testdev instances. No raw device access.
#include <sys/syscall.h>
#include <stdint.h>

static uint32_t call(uint64_t nr, uint64_t a, uint64_t b, uint64_t c) {
    register uint64_t arg2 __asm__("r10") = b;
    __asm__ volatile("syscall" : "+a"(nr) : "b"(a), "r"(arg2), "d"(c)
                     : "memory", "cc", "rcx", "r11");
    return nr;
}
#define emit(s) call(SYS_WRITE,1,(uintptr_t)(s),sizeof(s)-1)

static int read_identity(const char *path, uint8_t slot) {
    uint32_t fd = call(SYS_OPEN, (uintptr_t)path, 0, 0);
    if (fd == UINT32_MAX) { emit("OPEN FAIL\n"); return 0; }
    uint8_t data[9] = {0};
    data[8] = 0xa5;
    uint32_t n = call(SYS_READ, fd, (uintptr_t)data, sizeof(data));
    call(SYS_CLOSE, fd, 0, 0);
    if (n != 8) { emit("READ FAIL\n"); return 0; }
    return data[0] == 0x36 && data[1] == 0x1b && data[2] == 5 && data[3] == 0 &&
           data[4] == 0 && data[5] == slot && data[6] == 0 && data[7] == 0 &&
           data[8] == 0xa5;
}

void _start(void) {
    int ok = read_identity("/dev/sensor0", 0x10) &&
             read_identity("/dev/sensor1", 0x11) &&
             read_identity("/dev/sensor0", 0x10);
    if (ok) emit("KDRV PASS PCI 1b36:0005 slots 10 11 10\n");
    else emit("KDRV DEVICE READ FAILED\n");
    call(SYS_EXIT, !ok, 0, 0);
    __builtin_unreachable();
}
