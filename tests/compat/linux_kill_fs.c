/* Processes killed while they use the filesystem must release its locks.
 *   linux_kill_fs         kill -9, with sleeping, computing, threaded and wait4 children
 *   linux_kill_fs orphan  end while children still write. Run a command
 *                         afterwards: it hangs if a lock was left behind.
 * Use a directory on the system disk, not tmpfs.
 */
#include <errno.h>
#include <fcntl.h>
#include <pthread.h>
#include <signal.h>
#include <stdio.h>
#include <string.h>
#include <sys/prctl.h>
#include <sys/stat.h>
#include <sys/wait.h>
#include <unistd.h>

#define DIR "/opt/linux_kill_fs.d"

static void *files(void *arg) {
    char a[64], b[80];
    snprintf(a, sizeof a, DIR "/%d.%ld", getpid(), (long)arg);
    snprintf(b, sizeof b, "%s.new", a);
    for (;;) {
        int fd = open(a, O_CREAT | O_RDWR | O_TRUNC, 0600);
        if (fd >= 0) {
            (void)!write(fd, a, sizeof a);
            close(fd);
        }
        rename(a, b);
        struct stat st;
        stat(b, &st);
        unlink(b);
    }
    return 0;
}

static void child(int kind) {
    pthread_t t;
    if (kind == 1) for (;;) __asm__ volatile("");
    if (kind == 2) for (;;) pause();
    if (kind == 3) for (long i = 1; i < 4; i++) pthread_create(&t, 0, files, (void *)i);
    if (kind >= 4) {
        // Wait for a live child, once with every signal blocked.
        sigset_t all;
        sigfillset(&all);
        if (kind == 5) sigprocmask(SIG_BLOCK, &all, 0);
        if (fork() == 0) {
            prctl(PR_SET_PDEATHSIG, SIGKILL);
            for (;;) pause();
        }
        waitpid(-1, 0, 0);
        _exit(1);
    }
    files(0);
}

int main(int argc, char **argv) {
    setvbuf(stdout, 0, _IONBF, 0);
    mkdir(DIR, 0700);
    if (argc > 1 && !strcmp(argv[1], "orphan")) {
        for (int i = 0; i < 6; i++) if (fork() == 0) child(i % 2 ? 3 : 0);
        usleep(150000);
        puts("linux_kill_fs: parent ends");
        return 0;
    }
    int failures = 0;
    for (int round = 0; round < 120; round++) {
        pid_t pid = fork();
        if (pid == 0) child(round % 6);
        usleep(2000 + round * 137 % 9000);
        int status = 0;
        if (kill(pid, SIGKILL) || waitpid(pid, &status, 0) != pid ||
            !WIFSIGNALED(status) || WTERMSIG(status) != SIGKILL) {
            printf("linux_kill_fs: FAILED round %d status %#x errno %d\n", round, status, errno);
            failures++;
        }
        struct stat st;
        if (stat(DIR, &st)) failures++;
    }
    if (!failures) puts("linux_kill_fs: PASS");
    return failures != 0;
}
