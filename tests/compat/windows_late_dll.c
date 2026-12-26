// SPDX-License-Identifier: MIT
// A library with more code and data than a program needs at once.
#include "windows_late_library.h"
#define TEXT_(x) #x
#define TEXT(x) TEXT_(x)
__asm__(".section .text,\"xr\"\n"
        ".globl marker\n.p2align 12\nmarker:\n.fill 4096, 1, 0xcc\n"
        ".globl blocks\nblocks:\n"
        ".set n, 0\n"
        ".rept " TEXT(BLOCKS) "\n"
        // Two pages: an address across both, a function and an address inside.
        ".fill 4093, 1, 0xcc\n.quad marker\n"
        ".fill 11, 1, 0xcc\n"
        "movl $n, %eax\nret\n" // 16 bytes after the start of the second page
        ".fill 10, 1, 0xcc\n.quad marker\n"
        ".p2align 12, 0xcc\n"
        ".set n, n + 1\n"
        ".endr\n");
__attribute__((section(".late"), used)) const unsigned numbers[NUMBERS] = {[0] = 7, [NUMBERS - 1] = 9};
static int attached;
int answer(void) { return attached; }
int __stdcall DllMain(void *module, unsigned reason, void *reserved) {
    (void)module, (void)reserved;
    if (reason == 1) attached = 42;
    return 1;
}
