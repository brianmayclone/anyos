// SPDX-License-Identifier: MIT
// Turns the detailed log on the serial port on or off (-DDETAILED=1 or 0).
#include <sys/syscall.h>
#include <stdint.h>

static uint32_t call(uint64_t nr, uint64_t a) {
    register uint64_t arg2 __asm__("r10") = 0;
    __asm__ volatile("syscall" : "+a"(nr) : "b"(a), "r"(arg2), "d"(0), "S"(0), "D"(0)
                     : "memory", "cc", "rcx", "r11");
    return (uint32_t)nr;
}

__attribute__((noreturn, section(".text._start"), force_align_arg_pointer))
void _start(void) {
    call(SYS_EXIT, call(283 /* SYS_SET_SERIAL_VERBOSE */, DETAILED) != 0);
    __builtin_unreachable();
}
