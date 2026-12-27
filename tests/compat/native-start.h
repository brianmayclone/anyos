// First bytes of a program without a library. The kernel recognizes one by the
// entry of `anyos_std`: `push rax` and a longer instruction. A C function does
// not begin like that, so this calls `start`.
#pragma once
__attribute__((noreturn, used)) static void start(void);
__asm__(".section .text._start,\"ax\"\n.globl _start\n_start:\n"
        "push %rax\nand $-16, %rsp\ncall start\n.text");
