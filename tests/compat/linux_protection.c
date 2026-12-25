// SPDX-License-Identifier: MIT
// cc -O2 -static linux_protection.c -o protection
// A protection fault (#GP) is SIGSEGV with SI_KERNEL and without an address.
// Java and V8 tell from this that a pointer was not canonical.
#define _GNU_SOURCE
#include <signal.h>
#include <stdint.h>
#include <stdio.h>
#include <sys/resource.h>
#include <sys/wait.h>
#include <ucontext.h>
#include <unistd.h>

#define NOT_CANONICAL 0x8000000000000000UL

static volatile sig_atomic_t caught, wrong;

static void handler(int sig, siginfo_t *info, void *ctx) {
    greg_t *regs = ((ucontext_t *)ctx)->uc_mcontext.gregs;
    if (sig != SIGSEGV || info->si_signo != SIGSEGV)
        wrong = 1;
    else if (info->si_code != SI_KERNEL)
        wrong = 2;
    else if (info->si_addr)
        wrong = 3;
    else if (regs[REG_TRAPNO] != 13)
        wrong = 4;
    else if (regs[REG_ERR])
        wrong = 5;
    ++caught;
    regs[REG_RAX] = 123;
    regs[REG_RIP] = regs[REG_RDX]; // behind the instruction
    __asm__ volatile ("pxor %%xmm0, %%xmm0" ::: "xmm0");
}

static int load(uint64_t address) {
    int result, simd;
    __asm__ volatile ("movd %3, %%xmm0; leaq 1f(%%rip), %%rdx; mov (%%rax), %%eax; 1: movd %%xmm0, %1"
                      : "=a"(result), "=&r"(simd) : "a"(address), "r"(99)
                      : "rdx", "xmm0", "memory", "cc");
    return simd == 99 ? result : -1;
}

enum { DEFAULT, IGNORED, BLOCKED, WAYS };

// The signal that ends a child with such a fault, 0 if it lives.
static int end_with(int way) {
    pid_t child = fork();
    if (!child) {
        struct rlimit none = {0, 0};
        struct sigaction action = {.sa_sigaction = handler, .sa_flags = SA_SIGINFO};
        setrlimit(RLIMIT_CORE, &none);
        if (way == BLOCKED) {
            sigset_t set;
            sigemptyset(&set);
            sigaddset(&set, SIGSEGV);
            sigaction(SIGSEGV, &action, NULL);
            sigprocmask(SIG_BLOCK, &set, NULL);
        } else {
            signal(SIGSEGV, way == IGNORED ? SIG_IGN : SIG_DFL);
        }
        load(NOT_CANONICAL);
        _exit(0);
    }
    int status;
    if (child < 0 || waitpid(child, &status, 0) != child)
        return -1;
    return WIFSIGNALED(status) ? WTERMSIG(status) : 0;
}

int main(void) {
    struct sigaction action = {.sa_sigaction = handler, .sa_flags = SA_SIGINFO};
    if (sigaction(SIGSEGV, &action, NULL))
        return 1;
    // Many times: the signal is free again after each return.
    for (int i = 1; i <= 1000; ++i) {
        int value = load(NOT_CANONICAL + i);
        if (value != 123 || wrong || caught != i) {
            printf("load %d: value %d, wrong %d, caught %d\n", i, value, wrong, caught);
            return 2;
        }
    }
    __asm__ volatile ("leaq 1f(%%rip), %%rdx; hlt; 1:" ::: "rax", "rdx", "memory", "cc");
    if (wrong || caught != 1001) {
        printf("hlt: wrong %d, caught %d\n", wrong, caught);
        return 3;
    }
    for (int way = 0; way < WAYS; ++way) {
        int sig = end_with(way);
        if (sig != SIGSEGV) {
            printf("way %d ends with %d\n", way, sig);
            return 4;
        }
    }
    puts("LXE_PROTECTION_OK");
    return 0;
}
