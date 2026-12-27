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

__attribute__((noreturn, used)) static void start(void) {
    call(SYS_EXIT, call(283 /* SYS_SET_SERIAL_VERBOSE */, DETAILED) != 0);
    __builtin_unreachable();
}

// The kernel recognizes a program by the entry of `anyos_std`: `push rax` and a
// longer instruction. A C function does not begin like that.
__asm__(".section .text._start,\"ax\"\n.globl _start\n_start:\n"
        "push %rax\nand $-16, %rsp\ncall start\n.text");
