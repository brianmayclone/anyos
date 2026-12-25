/* SPDX-License-Identifier: MIT
 * Programs that start and end in quick succession while all processors are
 * busy. What the ended ones leave behind must not keep new ones from starting.
 * Build: cc -static -O2 -pthread linux_fork_storm.c -o linux_fork_storm
 */
#include <errno.h>
#include <signal.h>
#include <pthread.h>
#include <stdatomic.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/wait.h>
#include <unistd.h>

static atomic_int stop;
static void *busy(void *unused) {
    while (!atomic_load(&stop)) {}
    return unused;
}

int main(int argc, char **argv) {
    int forks = argc > 1 ? atoi(argv[1]) : 1500;
    long cpus = sysconf(_SC_NPROCESSORS_ONLN);
    for (long i = 0; i < 2 * cpus; i++) {
        /* In processes of their own, so that a fork does not wait for them. */
        if (!fork()) { alarm(60); busy(0); }
    }
    for (int i = 0; i < forks; i++) {
        int status;
        pid_t child = fork();
        if (!child) _exit(0);
        if (child < 0) {
            printf("linux_fork_storm: FAIL fork %d: %s\n", i, strerror(errno));
            fflush(stdout);
            kill(0, SIGKILL);
        }
        if (waitpid(child, &status, 0) != child || status) { puts("linux_fork_storm: FAIL wait"); fflush(stdout); kill(0, SIGKILL); }
    }
    printf("linux_fork_storm: PASS %d forks\n", forks);
    fflush(stdout);
    signal(SIGTERM, SIG_IGN);
    kill(0, SIGTERM);
    return 0;
}
