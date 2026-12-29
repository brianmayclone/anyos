/* Private guest probe. End programs while they open a disc image, then open
 * one. An image that nobody opens any more must not count as "busy". */
#include "../compat/native-start.h"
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
static uint32_t open_image(const char *target) {
    return call(SYS_MOUNT, (uintptr_t)target, (uintptr_t)"/ended.iso", 1);
}
static void close_image(const char *target) {
    call(SYS_UMOUNT, (uintptr_t)target, 0, 0);
}

static void report(const char *what, uint32_t round, uint32_t error) {
    char row[] = "MOUNT 00000 .... error 000\n";
    for (int i = 10; i >= 6; i--, round /= 10)
        row[i] = '0' + round % 10;
    for (int i = 0; i < 4; i++)
        row[12 + i] = what[i];
    for (int i = 25; i >= 23; i--, error /= 10)
        row[i] = '0' + error % 10;
    call(SYS_WRITE, 1, (uintptr_t)row, sizeof row - 1);
}

__attribute__((noreturn, used)) static void start(void) {
    uint32_t error = -open_image("/Volumes/mine"), round = 0;
    close_image("/Volumes/mine");
    for (; round < ROUNDS && !error; round++) {
        uint32_t child = call(SYS_FORK, 0, 0, 0);
        if (child == UINT32_MAX) {
            error = 1;
            break;
        }
        if (!child) {
            for (;;) {
                uint32_t failed = -open_image("/Volumes/ended");
                if (failed) {
                    report("chld", round, failed);
                    for (;;)
                        call(SYS_SLEEP, 1000, 0, 0);
                }
                close_image("/Volumes/ended");
            }
        }
        call(SYS_SLEEP, 5 + round * 7 % 31, 0, 0);
        if (call(SYS_KILL, child, 9, 0) || call(SYS_WAITPID, child, 0, 0) == UINT32_MAX) {
            error = 2;
            break;
        }
        close_image("/Volumes/ended");
        error = -open_image("/Volumes/mine");
        close_image("/Volumes/mine");
    }
    report(error ? "dead" : "good", round, error);
    call(SYS_EXIT, error != 0, 0, 0);
    __builtin_unreachable();
}
