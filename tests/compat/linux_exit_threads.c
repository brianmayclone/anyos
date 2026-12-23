/* wait4 reports a process after all its threads are gone: what they held in
 * their mount namespace is free again.
 *   lxe run /opt/linux_exit_threads
 */
#define _GNU_SOURCE
#include <errno.h>
#include <pthread.h>
#include <sched.h>
#include <signal.h>
#include <stdio.h>
#include <string.h>
#include <sys/mount.h>
#include <sys/stat.h>
#include <sys/wait.h>
#include <unistd.h>

enum { WORKERS = 24, ROUNDS = 90 };
static int ready[2];

static void *worker(void *arg) {
    write(ready[1], "", 1);
    if ((long)arg % 3 == 0) for (;;) __asm__ volatile("pause");
    if ((long)arg % 3 == 1) for (;;) usleep(500);
    for (;;) pause();
    return 0;
}

static void *leave(void *arg) { (void)arg; usleep(1000); _exit(7); }

static void quit(int how, const char *what) {
    perror(what);
    if (how == 2) kill(getppid(), SIGUSR1);
    _exit(1);
}

static void child(int how) {
    if (unshare(CLONE_NEWNS)) quit(how, "linux_exit_threads: unshare");
    if (mount("/tmp/et-source", "/tmp/et-target", 0, MS_BIND, 0)) quit(how, "linux_exit_threads: mount");
    pthread_t t;
    for (long i = 0; i < WORKERS; i++) if (pthread_create(&t, 0, worker, (void *)i)) quit(how, "linux_exit_threads: thread");
    char c;
    for (int i = 0; i < WORKERS; i++) if (read(ready[0], &c, 1) != 1) _exit(3);
    if (how == 1) pthread_create(&t, 0, leave, 0);  /* a worker ends it */
    if (how == 2) kill(getppid(), SIGUSR1);         /* the parent kills it */
    if (how) for (;;) pause();
    _exit(7);
}

int main(void) {
    int failures = 0;
    sigset_t usr1;
    sigemptyset(&usr1);
    sigaddset(&usr1, SIGUSR1);
    sigprocmask(SIG_BLOCK, &usr1, 0);
    pipe(ready);
    for (int i = 0; i < ROUNDS && failures < 5; i++) {
        mkdir("/tmp/et-source", 0700);
        mkdir("/tmp/et-target", 0700);
        pid_t pid = fork();
        if (pid == 0) child(i % 3);
        if (pid < 0) { perror("linux_exit_threads: FAILED fork"); return 1; }
        int status = 0, sig;
        if (i % 3 == 2) { sigwait(&usr1, &sig); kill(pid, SIGKILL); }
        waitpid(pid, &status, 0);
        int ok = i % 3 == 2 ? WIFSIGNALED(status) : WIFEXITED(status) && WEXITSTATUS(status) == 7;
        if (!ok) { failures++; printf("linux_exit_threads: FAILED round %d status %x\n", i, status); }
        if (rmdir("/tmp/et-source")) { failures++; printf("linux_exit_threads: FAILED round %d source: %s\n", i, strerror(errno)); }
        if (rmdir("/tmp/et-target")) { failures++; printf("linux_exit_threads: FAILED round %d target: %s\n", i, strerror(errno)); }
    }
    if (!failures) puts("linux_exit_threads: PASS");
    return failures != 0;
}
