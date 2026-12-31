// SPDX-License-Identifier: MIT
// `aos COMMAND ARGUMENTS...` runs a program of anyOS for the user who is signed
// in, `aos` alone its shell. The kernel does all of it: it knows who that user
// is, asks once for each program, and gives the command the input, output and
// errors of this process. This one only passes signals on and waits.
#include <stddef.h>

enum {
    SYS_write = 1, SYS_rt_sigaction = 13, SYS_rt_sigreturn = 15, SYS_wait4 = 61,
    SYS_exit = 60, SYS_nanosleep = 35, SYS_aos = 0x4159434d,
    START = 0, SIGNAL = 1, GO_ON = 2,
    EINTR = 4, EAGAIN = 11, EACCES = 13, EINVAL = 22, ENOENT = 2, ENOSYS = 38, EPERM = 1, EBUSY = 16,
    SA_RESTORER = 0x4000000,
};

static long call(long number, long a, long b, long c, long d) {
    register long r10 __asm__("r10") = d;
    __asm__ volatile ("syscall" : "+a"(number)
                      : "D"(a), "S"(b), "d"(c), "r"(r10)
                      : "rcx", "r11", "memory", "cc");
    return number;
}

static volatile long command;

static void forward(int number) {
    if (command > 0)
        call(SYS_aos, SIGNAL, command, number, 0);
}

__asm__("restore: mov $15,%eax; syscall");
void restore(void);

struct action {
    void (*handler)(int);
    unsigned long flags;
    void (*restorer)(void);
    unsigned long mask;
};

__attribute__((noreturn)) static void leave(int code) {
    for (;;) call(SYS_exit, code, 0, 0, 0);
}

static int is_help(const char *word) {
    static const char help[] = "--help";
    unsigned i = 0;
    while (i < sizeof help - 1 && word[i] == help[i]) ++i;
    return word[i] == help[i];
}

__attribute__((noreturn)) static void fail(const char *text, int code) {
    long len = 0;
    while (text[len]) ++len;
    call(SYS_write, 2, (long)text, len, 0);
    leave(code);
}

__asm__(".global _start\n_start: mov %rsp,%rdi; and $-16,%rsp; call aos_main; ud2");

__attribute__((noreturn)) void aos_main(long *stack) {
    long argc = stack[0];
    char **argv = (char **)(stack + 1);
    if (argc == 2 && is_help(argv[1])) {
        static const char help[] =
#include "../../../libs/aos/help.inc"
            ;
        call(SYS_write, 1, (long)help, sizeof help - 1, 0);
        leave(0);
    }
    // Linux puts the arguments one after the other, each with its zero.
    long len = 0;
    if (argc > 1) {
        char *end = argv[argc - 1];
        while (*end) ++end;
        len = end + 1 - argv[1];
    }

    // Before the start, so that no key is lost: the question can take a while,
    // and then these signals end this process as usual.
    int told = 0;
    for (;;) {
        command = call(SYS_aos, told ? GO_ON : START, len ? (long)argv[1] : 0, len, 0);
        if (command != -EAGAIN)
            break;
        if (!told) {
            static const char wait[] = "aos: waiting for your answer on the desktop\n";
            call(SYS_write, 2, (long)wait, sizeof wait - 1, 0);
            told = 1;
        }
        long pause[2] = {0, 100 * 1000 * 1000};
        call(SYS_nanosleep, (long)pause, 0, 0, 0);
    }
    switch (command) {
    case -EACCES: fail("aos: not allowed. The answer on the desktop was no, or this program may not use anyOS commands.\n", 126);
    case -EPERM: fail("aos: sudo runs only programs of the system that nobody else can change\n", 126);
    case -EBUSY: fail("aos: too many wrong passwords, try again later\n", 126);
    case -ENOENT: fail("aos: command not found\n", 127);
    case -EINVAL: fail("aos: the arguments are too long or not UTF-8\n", 126);
    case -ENOSYS: fail("aos: this version of anyOS does not have it\n", 126);
    }
    if (command <= 0)
        fail("aos: the command could not be started\n", 126);

    static const char passed[] = {1, 2, 3, 10, 12, 15};
    struct action act = {forward, SA_RESTORER, restore, 0};
    for (unsigned i = 0; i < sizeof passed; ++i)
        call(SYS_rt_sigaction, passed[i], (long)&act, 0, 8);

    int status = 0;
    long result;
    do {
        result = call(SYS_wait4, command, (long)&status, 0, 0);
    } while (result == -EINTR);
    if (result != command)
        fail("aos: the command is gone\n", 126);
    leave(status & 0x7f ? 128 + (status & 0x7f) : status >> 8 & 0xff);
}
