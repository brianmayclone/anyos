// SPDX-License-Identifier: MIT
// cc -O2 -static linux_sigfault.c -o sigfault
#define _GNU_SOURCE
#include <signal.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <sys/mman.h>
#include <ucontext.h>
#include <unistd.h>

static volatile sig_atomic_t caught;
static unsigned char alt[65536];
static volatile int *page;

static void handler(int sig, siginfo_t *info, void *ctx) {
    ucontext_t *uc = ctx;
    greg_t *regs = uc->uc_mcontext.gregs;
    if (sig == SIGILL) {
        if (info->si_signo != SIGILL || info->si_code != ILL_ILLOPN ||
            (uintptr_t)&uc - (uintptr_t)alt >= sizeof(alt) ||
            regs[REG_TRAPNO] != 6 || regs[REG_ERR] != 0 ||
            (void *)regs[REG_RIP] != info->si_addr)
            _exit(14);
        ++caught;
        regs[REG_RIP] += 2; // resume after UD2
        return;
    }
    if (sig != SIGSEGV || info->si_signo != SIGSEGV ||
        (uintptr_t)&uc - (uintptr_t)alt >= sizeof(alt) ||
        regs[REG_TRAPNO] != 14 || (void *)regs[REG_CR2] != info->si_addr)
        _exit(10);
    if (++caught == 3) {
        // The indirect CALL pushed a return address before fetching at zero.
        if (info->si_addr || regs[REG_RIP] || info->si_code != SEGV_MAPERR ||
            *(uintptr_t *)regs[REG_RSP] != (uintptr_t)regs[REG_RDX])
            _exit(13);
        regs[REG_RIP] = regs[REG_RDX];
        regs[REG_RSP] += sizeof(uintptr_t);
        return;
    }
    if (caught == 1) {
        if (info->si_addr != page || info->si_code != SEGV_ACCERR ||
            mprotect((void *)page, 4096, PROT_READ | PROT_WRITE))
            _exit(11);
        return; // resume the store
    }
    if (caught != 2 || info->si_addr || info->si_code != SEGV_MAPERR)
        _exit(12);
    // Return a replacement value and skip the two-byte mov (%rax),%eax.
    // The interrupted SIMD value must survive the handler.
    regs[REG_RAX] = 123;
    regs[REG_RIP] += 2;
    __asm__ volatile ("pxor %%xmm0, %%xmm0" ::: "xmm0");
}

int main(int argc, char **argv) {
    if (argc == 2 && argv[1][0] == 'f') {
        __asm__ volatile ("xor %%eax, %%eax; mov (%%rax), %%eax" ::: "rax", "memory", "cc");
        return 5;
    }
    stack_t stack = {.ss_sp = alt, .ss_size = sizeof(alt)};
    struct sigaction action = {.sa_sigaction = handler, .sa_flags = SA_SIGINFO | SA_ONSTACK};
    if (sigaltstack(&stack, NULL) || sigaction(SIGSEGV, &action, NULL))
        return 1;
    page = mmap(NULL, 4096, PROT_READ, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
    if (page == MAP_FAILED || mprotect((void *)page, 4096, PROT_READ))
        return 2;
    *page = 37;
    if (*page != 37 || caught != 1)
        return 3;
    int result, simd;
    __asm__ volatile ("movd %2, %%xmm0; xor %%eax, %%eax; mov (%%rax), %%eax; movd %%xmm0, %1"
                      : "=a"(result), "=r"(simd) : "r"(99) : "xmm0", "memory", "cc");
    if (caught != 2 || result != 123 || simd != 99)
        return 4;
    __asm__ volatile ("leaq 1f(%%rip), %%rdx; xor %%eax, %%eax; call *%%rax; 1:"
                      ::: "rax", "rdx", "memory", "cc");
    if (caught != 3)
        return 6;
    if (sigaction(SIGILL, &action, NULL))
        return 7;
    __asm__ volatile ("ud2; ud2" ::: "memory");
    if (caught != 5)
        return 8;
    puts("LXE_SIGFAULT_OK");
    return 0;
}
