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

void check_inventory(void) {
    uint8_t rows[200 * 256], legacy[80 * 128];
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
    // Extended PCI rows retain the original 80-byte prefix. Check both
    // duplicate functions, the endpoint header and valid subsystem flag.
    n = info(17, 0);
    if (n > 0 && n < 128 && info(17, n * 88 - 1) == UINT32_MAX &&
        info(17, n * 88) == n &&
        call(SYS_SYSINFO, 14, (uintptr_t)legacy, n * 80) == n) {
        unsigned seen = 0, matching = 1;
        for (unsigned i = 0; i < n; i++) {
            uint8_t *r = rows + i * 88;
            for (unsigned j = 0; j < 80; j++)
                if (r[j] != legacy[i * 80 + j])
                    matching = 0;
            if (r[4] == 0x36 && r[5] == 0x1b && r[6] == 5 && r[7] == 0 &&
                r[3] == 2 && r[1] >= 16 && r[1] <= 17 &&
                r[80] == 0 && r[83] == 1 &&
                r[84] == 0xf4 && r[85] == 0x1a && r[86] == 0 && r[87] == 0x11)
                seen |= 1 << (r[1] - 16);
        }
        if (matching && seen == 3)
            emit("PASS PCI EXTENDED\n");
    }
    n = info(13, sizeof(rows));
    for (unsigned i = 0; i < n && i < 64; i++)
        if (rows[i * 32 + 7] == 3 && rows[i * 32 + 11] == 1)
            emit("PASS USB\n");
    // USB version and device-level class are distinct from interface
    // class. The QEMU FTDI serial adapter is unsupported (vendor class).
    uint32_t legacy_count = call(SYS_SYSINFO, 13, (uintptr_t)legacy, sizeof(legacy));
    unsigned usb_matching = info(18, 199) == 0 && info(18, 200) == 1;
    n = info(18, sizeof(rows));
    usb_matching &= n == legacy_count;
    unsigned usb_seen = 0;
    for (unsigned i = 0; i < n && i < 256; i++) {
        uint8_t *r = rows + i * 200;
        if (i < legacy_count && i < 64)
            for (unsigned j = 0; j < 32; j++)
                if (r[j] != legacy[i * 32 + j])
                    usb_matching = 0;
        if (r[7] == 3 && r[11] == 1 && r[33] && r[39] >= 1 &&
            r[39] <= 4 && r[40] && r[44] && r[45] && r[46])
            usb_seen |= 1;
        if (r[0] == 0x03 && r[1] == 0x04 && r[2] == 0x01 &&
            r[3] == 0x60 && r[7] == 0xff && r[11] == 2 &&
            r[33] && (r[34] || r[35]) && r[39] == 2 && r[40] == 1 &&
            r[41] == 1 && r[42] && r[43] == 0 && r[44] == 1 &&
            r[45] == 1 && r[46] == 2 && r[47] == 2 &&
            (r[48] & 0x0f) && (r[49] & 3) == 2 &&
            (r[50] || r[51]) && (r[53] & 0x0f) &&
            (r[54] & 3) == 2 && (r[55] || r[56]) && ((r[48] ^ r[53]) & 0x80))
            usb_seen |= 2;
    }
    if (usb_matching && usb_seen == 3)
        emit("PASS USB EXTENDED\n");
    if (call(SYS_SYSINFO, 16, (uintptr_t)fan, sizeof(fan)) == 4 &&
        fan[0] == 4660 && fan[1] == 0 && fan[2] == UINT32_MAX && fan[3] == UINT32_MAX)
        emit("PASS FAN\n");
    if (call(SYS_SYSINFO, 15, (uintptr_t)&method, 4) == 4 && method == 7)
        emit("PASS TPM\n");
}
