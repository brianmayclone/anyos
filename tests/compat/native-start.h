// First bytes of a program without a library. The kernel recognizes one by the
// entry of `anyos_std`: `push rax` and a longer instruction. A C function does
// not begin like that, so this calls `start`.
#pragma once
__attribute__((noreturn, used)) static void start(void);
__asm__(".section .text._start,\"ax\"\n.globl _start\n_start:\n"
        "push %rax\nand $-16, %rsp\ncall start\n.text");
// The file is all the memory such a program has. The linker leaves out variables
// without a value at its end, so they go to those with one.
#pragma clang section bss=".data.zero"
__asm__(".section .data.zero.begin,\"aw\",@progbits\n.byte 0\n.text");
