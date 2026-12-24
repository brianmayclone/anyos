// SPDX-License-Identifier: MIT
// cc -O2 -static linux_sigfault.c -o sigfault
#define _GNU_SOURCE
#include <errno.h>
#include <signal.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <sys/mman.h>
#include <sys/wait.h>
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

static void trapped(int sig, siginfo_t *info, void *ctx) {
    greg_t *regs = ((ucontext_t *)ctx)->uc_mcontext.gregs;
    if (sig != SIGTRAP || info->si_signo != SIGTRAP || regs[REG_ERR])
        _exit(20);
    if (++caught == 1) {
        // INT3. The program goes on behind it, for one instruction.
        if (info->si_code != SI_KERNEL || info->si_addr || regs[REG_TRAPNO] != 3 ||
            *(unsigned char *)(regs[REG_RIP] - 1) != 0xcc || (regs[REG_EFL] & 0x100))
            _exit(21);
        regs[REG_EFL] |= 0x100;
        return;
    }
    if (info->si_code != TRAP_TRACE || info->si_addr != (void *)regs[REG_RIP] ||
        regs[REG_TRAPNO] != 1 || !(regs[REG_EFL] & 0x100))
        _exit(22);
    if (caught == 3)
        regs[REG_EFL] &= ~0x100L;
}

// Debuggers inside a program, as .NET has one, stop and step it this way.
static int check_traps(void) {
    struct sigaction action = {.sa_sigaction = trapped, .sa_flags = SA_SIGINFO}, old;
    int steps = 0, status;
    if (sigaction(SIGTRAP, &action, &old))
        return 1;
    caught = 0;
    __asm__ volatile ("int3; inc %0; inc %0; inc %0; inc %0" : "+r"(steps) :: "cc");
    if (caught != 3 || steps != 4)
        return 2;
    for (int blocked = 0; blocked < 2; ++blocked) {
        pid_t child = fork();
        if (!child) {
            sigset_t set;
            sigemptyset(&set);
            sigaddset(&set, SIGTRAP);
            if (blocked) sigprocmask(SIG_BLOCK, &set, NULL);
            else signal(SIGTRAP, SIG_DFL);
            __asm__ volatile ("int3");
            _exit(0);
        }
        if (child < 0 || waitpid(child, &status, 0) != child || !WIFSIGNALED(status) || WTERMSIG(status) != SIGTRAP)
            return 3 + blocked;
    }
    return sigaction(SIGTRAP, &old, NULL) ? 5 : 0;
}

static volatile sig_atomic_t refused;

static void counting(int sig) {
    (void)sig;
    // The stack in use cannot be replaced.
    stack_t other = {.ss_sp = alt, .ss_size = sizeof(alt)};
    refused = sigaltstack(&other, NULL) == -1 && errno == EPERM;
    ++caught;
}

// The signal that ends a child which takes one on this stack, 0 if it lives.
static int end_on(void *base, size_t size) {
    pid_t child = fork();
    if (child == 0) {
        stack_t stack = {.ss_sp = base, .ss_size = size};
        struct sigaction action = {.sa_handler = counting, .sa_flags = SA_ONSTACK};
        if (sigaltstack(&stack, NULL) || sigaction(SIGSEGV, &action, NULL) ||
            sigaction(SIGUSR1, &action, NULL))
            _exit(1);
        caught = 0;
        raise(SIGUSR1);
        _exit(caught == 1 && refused ? 0 : 2);
    }
    int status;
    if (child < 0 || waitpid(child, &status, 0) != child)
        return -1;
    return WIFSIGNALED(status) ? WTERMSIG(status) : -WEXITSTATUS(status);
}

// Stacks are taken as they are. Only a signal finds out that one is unusable.
static int check_stacks(void) {
    size_t size = 1 << 16;
    char *memory = mmap(NULL, size, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
    if (memory == MAP_FAILED || mprotect(memory, 4096, PROT_NONE))
        return 1;
    if (end_on(memory, size) != 0) // a guard page at the lower end, as .NET has it
        return 2;
    if (end_on(memory, 4096) != SIGSEGV) // the frame would be on the guard page
        return 3;
    if (mprotect(memory, size, PROT_NONE) || end_on(memory, size) != SIGSEGV)
        return 4;
    if (munmap(memory, size) || end_on(memory, size) != SIGSEGV)
        return 5;
    if (end_on((void *)-8192L, 1 << 20) != SIGSEGV) // ends beyond the last address
        return 6;
    if (end_on((void *)4096, -4096L) != 0) // the program is on this stack already
        return 10;
    stack_t small = {.ss_sp = alt, .ss_size = 1024};
    if (sigaltstack(&small, NULL) != -1 || errno != ENOMEM)
        return 7;
    stack_t strange = {.ss_sp = alt, .ss_size = sizeof(alt), .ss_flags = 64};
    if (sigaltstack(&strange, NULL) != -1 || errno != EINVAL)
        return 8;
    return 0;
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
    int wrong = check_stacks();
    if (wrong) {
        printf("signal stack %d\n", wrong);
        return 9;
    }
    wrong = check_traps();
    if (wrong) {
        printf("trap %d\n", wrong);
        return 11;
    }
    puts("LXE_SIGFAULT_OK");
    return 0;
}
