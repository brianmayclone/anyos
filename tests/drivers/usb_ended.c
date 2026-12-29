/* Private guest probe in the place of the print service, the only program that
 * may write to a USB printer. Every block is made of one byte. */
#include "../compat/native-start.h"
#include <stdint.h>
#include <sys/syscall.h>

static uint32_t call(uint64_t nr, uint64_t a, uint64_t b, uint64_t c, uint64_t d) {
    register uint64_t arg2 __asm__("r10") = b;
    __asm__ volatile("syscall"
                     : "+a"(nr)
                     : "b"(a), "r"(arg2), "d"(c), "S"(d)
                     : "memory", "cc", "rcx", "r11");
    return nr;
}

__attribute__((noreturn, used)) static void start(void) {
    static uint8_t block[4096];
    for (uint8_t n = 1;; n++) {
        for (uint32_t i = 0; i < sizeof block; i++)
            block[i] = n;
        uint32_t sent = call(SYS_PRINT_RPC, 8, PRINTER, (uintptr_t)block, sizeof block);
        if (sent == sizeof block)
            call(SYS_WRITE, 1, (uintptr_t) "PRINT sent\n", 11, 0);
        else
            call(SYS_WRITE, 1, (uintptr_t) "PRINT refused\n", 14, 0);
        call(SYS_SLEEP, 20, 0, 0, 0);
    }
}
