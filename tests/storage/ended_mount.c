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

/* Kernel memory in KiB once everything has come to rest */
static uint32_t kernel_memory(void) {
    uint32_t words[4] = {0};
    call(SYS_SLEEP, 3000, 0, 0);
    call(SYS_SYSINFO, 0, (uintptr_t)words, sizeof words);
    return words[2] / 1024;
}
static void number(const char *what, uint32_t value) {
    char row[] = "MOUNT .... 0000000 KiB\n";
    for (int i = 0; i < 4; i++)
        row[6 + i] = what[i];
    for (int i = 17; i >= 11; i--, value /= 10)
        row[i] = '0' + value % 10;
    call(SYS_WRITE, 1, (uintptr_t)row, sizeof row - 1);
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

/* Mounts without end, until it is ended. */
__attribute__((noreturn)) static void child(uint32_t round) {
    for (;;) {
        uint32_t failed = -open_image("/Volumes/ended");
        if (failed) {
            /* The image of the one before was ready in the moment of its end.
             * It is a usual one then and can be closed. */
            close_image("/Volumes/ended");
            uint32_t again = -open_image("/Volumes/ended");
            report(again ? "chld" : "left", round, again ? again : failed);
            if (again)
                for (;;)
                    call(SYS_SLEEP, 1000, 0, 0);
        }
        close_image("/Volumes/ended");
    }
}

/* End children in the middle of what they do. */
static uint32_t rounds(int mount) {
    for (uint32_t round = 0; round < ROUNDS; round++) {
        if (round % 50 == 0)
            number(mount ? "with" : "idle", kernel_memory());
        uint32_t pid = call(SYS_FORK, 0, 0, 0);
        if (pid == UINT32_MAX)
            return 1;
        if (!pid) {
            if (mount)
                child(round);
            for (;;)
                call(SYS_SLEEP, 1, 0, 0);
        }
        call(SYS_SLEEP, 5 + round * 7 % 31, 0, 0);
        if (call(SYS_KILL, pid, 9, 0) || call(SYS_WAITPID, pid, 0, 0) == UINT32_MAX)
            return 2;
        if (!mount)
            continue;
        close_image("/Volumes/ended");
        uint32_t error = -open_image("/Volumes/mine");
        close_image("/Volumes/mine");
        if (error) {
            report("dead", round, error);
            return error;
        }
    }
    number(mount ? "with" : "idle", kernel_memory());
    return 0;
}

__attribute__((noreturn, used)) static void start(void) {
    /* The first start still unpacks things, which moves the numbers. */
    call(SYS_SLEEP, WAIT * 1000, 0, 0);
    open_image("/Volumes/mine");
    close_image("/Volumes/mine");
    /* Without images first, to compare */
    uint32_t error = rounds(0);
    if (!error)
        error = rounds(1);
    if (!error)
        report("good", ROUNDS, 0);
    call(SYS_EXIT, error != 0, 0, 0);
    __builtin_unreachable();
}
