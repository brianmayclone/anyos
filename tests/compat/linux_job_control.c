// SPDX-License-Identifier: MIT
// Stopped and continued children: wait4, waitid, SIGCHLD and all threads.
#define _GNU_SOURCE
#include <errno.h>
#include <pthread.h>
#include <signal.h>
#include <stdatomic.h>
#include <stdio.h>
#include <string.h>
#include <sys/mman.h>
#include <sys/time.h>
#include <sys/wait.h>
#include <unistd.h>

static int failures;
static atomic_long *count;
static volatile sig_atomic_t chld, chld_code, woke;

static void check(int ok, const char *what) {
    if (!ok) { failures++; printf("linux_job_control: FAILED %s (errno %d)\n", what, errno); }
}
static void on_chld(int s, siginfo_t *i, void *c) { (void)s; (void)c; chld++; chld_code = i->si_code; }
static void on_cont(int s) { (void)s; woke = 1; }
static void *spin(void *arg) { for (;;) atomic_fetch_add((atomic_long *)arg, 1); return 0; }
static void ms(int n) { struct timespec t = {n / 1000, n % 1000 * 1000000L}; while (nanosleep(&t, &t)) {} }

static pid_t spinner(void) {
    pid_t p = fork();
    if (!p) {
        pthread_t t;
        alarm(20);
        pthread_create(&t, 0, spin, count + 1);
        spin(count);
    }
    while (!count[0] || !count[1]) ms(5);
    return p;
}

static void moves(int expected, const char *what) {
    ms(50);
    long a = count[0], b = count[1];
    ms(200);
    check((count[0] != a) == expected && (count[1] != b) == expected, what);
}

/* Signals reach a program that never calls the kernel, and leave its
 * registers alone: integers, SSE and flags. */
static volatile sig_atomic_t ticks;
static void on_tick(int s) {
    (void)s;
    ticks++;
    __asm__ volatile("pxor %%xmm0,%%xmm0; pxor %%xmm7,%%xmm7; pxor %%xmm15,%%xmm15" ::: "xmm0", "xmm7", "xmm15");
}

static void computing(void) {
    struct itimerval every = {{0, 20000}, {0, 20000}}, off = {0};
    signal(SIGALRM, on_tick);
    setitimer(ITIMER_REAL, &every, 0);
    unsigned long bad = 0;
    for (int round = 0; round < 40; round++) {
        unsigned long a = 0x1122334455667788, n = 20000000, sum = 0;
        double x = 1.5, y = 0;
        __asm__ volatile(
            "movq %[x], %%xmm7; pxor %%xmm15, %%xmm15; mov %[a], %%rcx; mov %[a], %%r11; mov %[a], %%rax\n"
            "mov %[a], -8(%%rsp)\n" // red zone
            "1: addsd %%xmm7, %%xmm15; add $1, %[sum]; sub $1, %[n]; jnz 1b\n"
            "xor %[a], %%rcx; xor %[a], %%r11; xor %[a], %%rax; or %%r11, %%rcx; or %%rax, %%rcx\n"
            "mov -8(%%rsp), %%rax; xor %[a], %%rax; or %%rax, %%rcx; or %%rcx, %[bad]\n"
            "movq %%xmm15, %[y]\n"
            : [n] "+r"(n), [sum] "+r"(sum), [bad] "+r"(bad), [y] "=r"(y)
            : [a] "r"(a), [x] "r"(x) : "rax", "rcx", "r11", "xmm7", "xmm15", "cc", "memory");
        if (sum != 20000000 || y != 30000000.0) bad |= 1;
    }
    setitimer(ITIMER_REAL, &off, 0);
    signal(SIGALRM, SIG_DFL);
    printf("linux_job_control: %d signals while computing\n", (int)ticks);
    check(!bad && ticks >= 5, "signals while computing");
}

int main(void) {
    int st = 0;
    siginfo_t si;
    setvbuf(stdout, 0, _IONBF, 0);
    count = mmap(0, 4096, PROT_READ | PROT_WRITE, MAP_SHARED | MAP_ANONYMOUS, -1, 0);
    struct sigaction sa = {.sa_sigaction = on_chld, .sa_flags = SA_SIGINFO | SA_RESTART};
    sigaction(SIGCHLD, &sa, 0);
    computing();

    pid_t p = spinner();
    check(waitpid(p, &st, WNOHANG | WUNTRACED | WCONTINUED) == 0, "running");
    kill(p, SIGSTOP);
    check(waitpid(p, &st, WUNTRACED) == p && WIFSTOPPED(st) && WSTOPSIG(st) == SIGSTOP, "WUNTRACED");
    check(chld == 1 && chld_code == CLD_STOPPED, "SIGCHLD for a stop");
    check(waitpid(p, &st, WNOHANG | WUNTRACED) == 0, "a stop is reported once");
    moves(0, "all threads stand still");
    kill(p, SIGCONT);
    check(waitpid(p, &st, WCONTINUED) == p && WIFCONTINUED(st), "WCONTINUED");
    for (int i = 0; i < 100 && chld < 2; i++) ms(10); // Linux sends it once the child runs
    check(chld == 2 && chld_code == CLD_CONTINUED, "SIGCHLD for continuing");
    moves(1, "all threads go on");
    kill(p, SIGTSTP);
    memset(&si, 0, sizeof si);
    check(!waitid(P_PID, p, &si, WSTOPPED | WNOWAIT) && si.si_pid == p && si.si_code == CLD_STOPPED
          && si.si_status == SIGTSTP, "waitid WNOWAIT");
    check(!waitid(P_PID, p, &si, WSTOPPED) && si.si_code == CLD_STOPPED, "waitid");
    kill(p, SIGTERM);
    check(waitpid(p, &st, WNOHANG) == 0, "SIGTERM waits for SIGCONT");
    kill(p, SIGCONT);
    check(waitpid(p, &st, 0) == p && WIFSIGNALED(st) && WTERMSIG(st) == SIGTERM, "SIGTERM after SIGCONT");

    count[0] = count[1] = 0;
    p = spinner();
    kill(p, SIGSTOP);
    waitpid(p, &st, WUNTRACED);
    kill(p, SIGKILL);
    check(waitpid(p, &st, 0) == p && WIFSIGNALED(st) && WTERMSIG(st) == SIGKILL, "SIGKILL ends a stopped process");

    // A waiting call survives, and a process that stops itself does not run on.
    int up[2], down[2];
    check(!pipe(up) && !pipe(down), "pipes");
    if (!(p = fork())) {
        char c = 0;
        alarm(20);
        signal(SIGCONT, on_cont);
        raise(SIGTSTP);
        c = woke ? 'w' : 'n';
        write(up[1], &c, 1);
        signal(SIGCONT, SIG_DFL);
        if (read(down[0], &c, 1) != 1) _exit(1);
        signal(SIGTSTP, SIG_IGN);
        raise(SIGTSTP);
        _exit(c == 'x' ? 5 : 2);
    }
    char c = 0;
    check(waitpid(p, &st, WUNTRACED) == p && WIFSTOPPED(st) && WSTOPSIG(st) == SIGTSTP, "raise(SIGTSTP)");
    kill(p, SIGCONT);
    check(read(up[0], &c, 1) == 1 && c == 'w', "SIGCONT handler");
    ms(50);
    kill(p, SIGSTOP);
    check(waitpid(p, &st, WUNTRACED) == p && WIFSTOPPED(st), "stop during read");
    write(down[1], "x", 1);
    ms(50);
    check(waitpid(p, &st, WNOHANG) == 0, "input does not wake a stopped process");
    kill(p, SIGCONT);
    check(waitpid(p, &st, 0) == p && WIFEXITED(st) && WEXITSTATUS(st) == 5, "read goes on");

    sa.sa_flags |= SA_NOCLDSTOP;
    sigaction(SIGCHLD, &sa, 0);
    chld = 0;
    if (!(p = fork())) { alarm(20); for (;;) pause(); }
    kill(p, SIGSTOP);
    check(waitpid(p, &st, WUNTRACED) == p && !chld, "SA_NOCLDSTOP");
    kill(p, SIGKILL);
    waitpid(p, &st, 0);
    puts(failures ? "linux_job_control: FAIL" : "linux_job_control: PASS");
    return failures != 0;
}
