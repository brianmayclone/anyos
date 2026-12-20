// SPDX-License-Identifier: MIT
// Only operate on a uniquely marked disposable 16 MiB USB test disk.
#include <stdint.h>
#include <sys/syscall.h>

static uint32_t call(uint64_t nr, uint64_t a, uint64_t b, uint64_t c, uint64_t d, uint64_t e) {
    register uint64_t arg2 __asm__("r10") = b;
    __asm__ volatile("syscall" : "+a"(nr) : "b"(a), "r"(arg2), "d"(c), "S"(d), "D"(e)
                     : "memory", "cc", "rcx", "r11");
    return nr;
}
#define emit(s) call(SYS_WRITE,1,(uintptr_t)(s),sizeof(s)-1,0,0)
#define SECTORS 131

static int run(void) {
    uint8_t data[SECTORS * 512];
    uint8_t rows[64 * 64];
    unsigned n = call(SYS_SYSINFO, 13, (uintptr_t)rows, 32 * 64, 0, 0);
    int protocol = -1;
    if (n > 64) return 1;
    for (unsigned i = 0; i < n; ++i) {
        uint8_t *r = rows + i * 32;
        if (r[7] == 8 && r[8] == 6 && r[11] == 1) protocol = r[9];
    }
    n = call(SYS_DISK_LIST, (uintptr_t)rows, sizeof(rows), 0, 0, 0);
    if (n > 64) return 2;
    int id = -1;
    for (unsigned i = 0; i < n; ++i) {
        uint8_t *r = rows + i * 64;
        if (r[2] == 255 && r[3] == 1 && r[4] == 3) {
            uint64_t size = 0;
            for (int j = 7; j >= 0; --j) size = (size << 8) | r[16 + j];
            if (id >= 0 || size != 32768) return 3;
            id = r[0];
        }
    }
    if (id < 0 && protocol < 0) { emit("PASS no USB disk\n"); return 0; }
    if (id < 0 || (protocol != 0x62 && protocol != 0x50)) return 4;
    if (call(SYS_DISK_READ, id, 100, 1, (uintptr_t)data, 512) != 1) return 5;
    const char marker[] = "anyOS disposable UAS test image v1";
    for (unsigned i = 0; i < sizeof(marker); ++i) if (data[i] != marker[i]) return 6;
    for (unsigned i = 0; i < sizeof(data); ++i) data[i] = (uint8_t)(i * 13 + i / 512);
    if (call(SYS_DISK_WRITE, id, 101, SECTORS, (uintptr_t)data, sizeof(data)) != SECTORS) return 7;
    for (unsigned i = 0; i < sizeof(data); ++i) data[i] ^= 0xff;
    if (call(SYS_DISK_READ, id, 101, SECTORS, (uintptr_t)data, sizeof(data)) != SECTORS) return 8;
    for (unsigned i = 0; i < sizeof(data); ++i)
        if (data[i] != (uint8_t)(i * 13 + i / 512)) return 9;
    // Cross the transfer ring wrap on each input, command and status pipe.
    for (unsigned i = 0; i < 260; ++i) {
        const unsigned sector = i % SECTORS;
        if (call(SYS_DISK_READ, id, 101 + sector, 1, (uintptr_t)data, 512) != 1) return 11;
        for (unsigned j = 0; j < 512; ++j)
            if (data[j] != (uint8_t)(j * 13 + sector)) return 12;
    }
    if (call(SYS_DISK_READ, id, 32767, 2, (uintptr_t)data, 1024) != UINT32_MAX) return 10;
    if (protocol == 0x62) emit("PASS UAS IO\n");
    else emit("PASS BOT IO\n");
    return 0;
}

void _start(void) {
    call(SYS_EXIT, run(), 0, 0, 0, 0);
    __builtin_unreachable();
}
