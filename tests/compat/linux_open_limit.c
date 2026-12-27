// SPDX-License-Identifier: MIT
// A program can raise how many files it may have open. It inherits the limit,
// and programs with very many files leave some to the others.
#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <poll.h>
#include <pthread.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/resource.h>
#include <sys/syscall.h>
#include <sys/wait.h>
#include <unistd.h>

#define CHECK(x) do { if (!(x)) { printf("linux_open_limit: FAIL line %d: %s (%s)\n", __LINE__, #x, strerror(errno)); return 1; } } while (0)
#define HIGH 5000

static int set(rlim_t cur, rlim_t max) {
    struct rlimit l = {cur, max};
    return setrlimit(RLIMIT_NOFILE, &l);
}
static struct rlimit now(void) {
    struct rlimit l = {0, 0};
    getrlimit(RLIMIT_NOFILE, &l);
    return l;
}
/// Opens files until that fails and returns the highest number.
static int fill(const char *path) {
    int last = -1, fd;
    while ((fd = open(path, O_RDONLY | O_CLOEXEC)) >= 0) last = fd;
    return last;
}
static void *ask(void *unused) {
    struct rlimit l = {0, 0};
    return (void *)(long)(prlimit((pid_t)syscall(SYS_gettid), RLIMIT_NOFILE, NULL, &l) || l.rlim_cur != 400);
}
static int limits(const char *self) {
    struct rlimit l = now();
    int end[2], fd;
    char c = 0;
    CHECK(l.rlim_cur >= 256 && l.rlim_cur <= l.rlim_max && l.rlim_max >= 4096);
    CHECK(!set(1024, l.rlim_max) && fill(self) == 1023 && errno == EMFILE);
    CHECK(pipe2(end, 0) == -1 && errno == EMFILE);
    CHECK(!syscall(SYS_close_range, 3, ~0u, 0));

    CHECK(!set(6000, l.rlim_max) && now().rlim_cur == 6000);
    CHECK(!pipe(end) && dup2(end[0], HIGH) == HIGH && write(end[1], "ab", 2) == 2);
    CHECK(fill(self) == 5999 && errno == EMFILE);
    CHECK(dup2(end[0], 6000) == -1 && errno == EBADF);
    CHECK(fcntl(end[0], F_DUPFD, 6000) == -1 && errno == EINVAL);
    // With all these files open: the limit and the files go on to a child and a new program.
    int status;
    char most[24];
    snprintf(most, sizeof most, "%lu", (unsigned long)l.rlim_max);
    pid_t child = fork();
    if (!child) {
        execl(self, self, "6000", most, "high", NULL);
        _exit(9);
    }
    CHECK(waitpid(child, &status, 0) == child && status == 0);
    // Waiting for many files at once
    static struct pollfd many[5900];
    for (int i = 0; i < 5900; i++) many[i] = (struct pollfd){i == 5899 ? HIGH : -1, POLLIN, 0};
    CHECK(poll(many, 5900, 1000) == 1 && many[5899].revents == POLLIN);
    static unsigned long bits[8192 / (8 * sizeof(long))];
    const int word = 8 * sizeof(long);
    bits[HIGH / word] = 1ul << HIGH % word;
    struct timeval soon = {1, 0};
    CHECK(syscall(
#ifdef SYS__newselect
        SYS__newselect
#else
        SYS_select
#endif
        , HIGH + 1, bits, NULL, NULL, &soon) == 1 && bits[HIGH / word] == 1ul << HIGH % word);

    // Files above a lower limit stay open and can be closed.
    CHECK(!set(100, l.rlim_max));
    CHECK(read(HIGH, &c, 1) == 1 && c == 'a');
    CHECK(open(self, O_RDONLY) == -1 && errno == EMFILE);
    CHECK(dup2(HIGH, 200) == -1 && errno == EBADF && dup2(HIGH, 50) == 50);
    CHECK(!syscall(SYS_close_range, 3, ~0u, 0));
    CHECK(read(HIGH, &c, 1) == -1 && errno == EBADF);
    CHECK((fd = open(self, O_RDONLY)) == 3 && !close(fd));
    // A program may pass its limit to select.
    memset(bits, 0, sizeof bits);
    soon = (struct timeval){0, 1000};
    CHECK(!set(l.rlim_max, l.rlim_max) && !select((int)l.rlim_max, (fd_set *)bits, NULL, NULL, &soon));

    CHECK(set(200, 100) == -1 && errno == EINVAL);
    CHECK(!set(300, 5000) && now().rlim_cur == 300 && now().rlim_max == 5000);
    CHECK(geteuid() == 0 || (set(300, 6000) == -1 && errno == EPERM));
    struct rlimit want = {400, 5000}, old = {0, 0};
    CHECK(!prlimit(getpid(), RLIMIT_NOFILE, &want, &old) && old.rlim_cur == 300 && now().rlim_cur == 400);
    // Every thread stands for its process.
    pthread_t thread;
    void *result = (void *)1;
    CHECK(!pthread_create(&thread, NULL, ask, NULL) && !pthread_join(thread, &result) && !result);
    CHECK(prlimit(4194000, RLIMIT_NOFILE, NULL, &old) == -1 && errno == ESRCH);
    CHECK(syscall(SYS_setrlimit, 16, &want) == -1 && errno == EINVAL);
    child = fork();
    if (!child) {
        execl(self, self, "400", "5000", NULL);
        _exit(9);
    }
    CHECK(waitpid(child, &status, 0) == child && status == 0);
    return 0;
}
/// Several programs open as much as they can. This one can still work.
static int crowd(const char *self, int pipes) {
    int ready[2], status;
    char c;
    CHECK(!pipe(ready));
    pid_t children[4];
    for (int i = 0; i < 4; i++) {
        children[i] = fork();
        if (children[i]) continue;
        struct rlimit l = now();
        set(l.rlim_max, l.rlim_max);
        int end[2], n = 0;
        if (pipes) while (!pipe(end)) n += 2;
        else n = fill(self);
        if (write(ready[1], "x", 1) != 1) _exit(1);
        for (;;) pause();
    }
    for (int i = 0; i < 4; i++) CHECK(read(ready[0], &c, 1) == 1);
    int ok = 1, end[2];
    for (int i = 0; i < 100 && ok; i++) ok = pipes ? !pipe(end) : open(self, O_RDONLY) >= 0;
    int error = errno;
    for (int i = 0; i < 4; i++) kill(children[i], SIGKILL), waitpid(children[i], &status, 0);
    errno = error;
    CHECK(ok);
    CHECK(!syscall(SYS_close_range, 3, ~0u, 0));
    return 0;
}
int main(int argc, char **argv) {
    if (argc >= 3) {
        if (argc == 4 && fcntl(HIGH, F_GETFD) == -1) return 2;
        rlim_t cur = strtoul(argv[1], 0, 10), max = strtoul(argv[2], 0, 10);
        if (now().rlim_cur != cur || now().rlim_max != max) return 1;
        return geteuid() && (set(cur, max + 1) != -1 || errno != EPERM);
    }
    // In a child, as an upper limit does not go up again
    pid_t child = fork();
    if (!child) exit(limits(argv[0]));
    int status = 0;
    CHECK(waitpid(child, &status, 0) == child && status == 0);
    // Twice: the places come back when the programs end.
    for (int i = 0; i < 2; i++) if (crowd(argv[0], 0) || crowd(argv[0], 1)) return 1;
    puts("linux_open_limit: PASS");
}
