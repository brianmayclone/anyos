/* A parent must be able to collect a child that crashed (#2190). The crash
 * writes to a small PROT_READ mapping, which must really be read-only. */
#define _GNU_SOURCE
#include <errno.h>
#include <pthread.h>
#include <signal.h>
#include <stdio.h>
#include <sys/mman.h>
#include <sys/wait.h>
#include <time.h>
#include <unistd.h>

static volatile sig_atomic_t signals, si_code_seen, si_status_seen;
static void *page;

/* Linux reports CLD_DUMPED instead if core dumps are enabled. */
static int killed(int code) { return code == CLD_KILLED || code == CLD_DUMPED; }

static void on_child(int sig, siginfo_t *info, void *context) {
    (void)sig; (void)context;
    signals++; si_code_seen = info->si_code; si_status_seen = info->si_status;
}
static void *crash(void *unused) {
    (void)unused;
    *(volatile int *)page = 1;
    return 0;
}
static int child(int kind) {
    pthread_t t;
    if (kind == 1) {               /* a worker brings down the process */
        pthread_create(&t, 0, crash, 0);
        pause();
    }
    if (kind == 2) usleep(150000); /* the parent is already waiting */
    if (kind == 3) __asm__("ud2");
    crash(0);
    return 0;
}
int main(void) {
    static const int expected[] = {SIGSEGV, SIGSEGV, SIGSEGV, SIGILL};
    struct sigaction sa = {.sa_sigaction = on_child, .sa_flags = SA_SIGINFO | SA_RESTART};
    page = mmap(0, 4096, PROT_READ, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
    if (page == MAP_FAILED || sigaction(SIGCHLD, &sa, 0)) return 1;
    int bad = 0;
    for (int round = 0; round < 3; round++)
        for (int kind = 0; kind < 4; kind++) {
            int status = 0, before = signals, pid = fork();
            if (!pid) { signal(SIGCHLD, SIG_DFL); _exit(child(kind)); }
            siginfo_t info = {0};
            int peek = waitid(P_PID, pid, &info, WEXITED | WNOWAIT);
            int got = waitpid(pid, &status, 0);
            for (int i = 0; signals == before && i < 100; i++) usleep(10000);
            int ok = !peek && killed(info.si_code) && info.si_status == expected[kind]
                && got == pid && WIFSIGNALED(status) && WTERMSIG(status) == expected[kind]
                && signals > before && killed(si_code_seen) && si_status_seen == expected[kind]
                && waitpid(pid, &status, 0) == -1 && errno == ECHILD;
            if (!ok) {
                printf("kind %d: peek=%d code=%d wait=%d/%d status=%#x signals=%d\n",
                       kind, peek, info.si_code, got, pid, status, signals - before);
                bad = 1;
            }
        }
    printf("linux_crash_wait: %s\n", bad ? "FAIL" : "PASS");
    return bad;
}
