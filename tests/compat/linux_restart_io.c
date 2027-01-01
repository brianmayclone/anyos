// SPDX-License-Identifier: MIT
/* A call that waits goes on after a signal whose handler has SA_RESTART, and
 * ends with EINTR after one without it. Runs on Linux as well. */
#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <pthread.h>
#include <signal.h>
#include <stdio.h>
#include <string.h>
#include <sys/file.h>
#include <sys/socket.h>
#include <sys/stat.h>
#include <sys/time.h>
#include <sys/un.h>
#include <unistd.h>

static int failed;
static volatile sig_atomic_t signals;
static pthread_t waiter;
static int target = -1, file = -1;
static char big[1 << 20];
static const char *now;
#define CHECK(x) do { if (!(x)) { printf("FAIL line %d, %s: %s, errno %d\n", __LINE__, now, #x, errno); failed = 1; } } while (0)

static void handler(int s) { (void)s; signals++; }
static void handle(int flags)
{
    struct sigaction a = { .sa_handler = handler, .sa_flags = flags };
    sigaction(SIGUSR1, &a, 0);
    signals = 0;
}
enum { FEED, DRAIN, UNLOCK, CONNECT, OPEN };
static struct sockaddr_un name = { .sun_family = AF_UNIX };
static char fifo[100];
/* Two signals, then what the call waits for. */
static void *other(void *what)
{
    int fd = -1;
    for (int i = 0; i < 2; i++) { usleep(40000); pthread_kill(waiter, SIGUSR1); }
    usleep(40000);
    switch ((long)what) {
    case FEED: if (write(target, "x", 1) != 1) failed = 1; break;
    case DRAIN: while (read(target, big, sizeof big / 2) > 0) {} break;
    case UNLOCK: flock(file, LOCK_UN); break;
    case CONNECT: fd = socket(AF_UNIX, SOCK_STREAM, 0); connect(fd, (void *)&name, sizeof name); break;
    case OPEN: fd = open(fifo, O_WRONLY); break;
    }
    usleep(20000);
    if (fd >= 0) close(fd);
    return 0;
}
/* Runs `call` with and without SA_RESTART. */
#define BOTH(text, what, call, good) do { for (int again = 0; again < 2; again++) { pthread_t t; long r; \
    now = again ? text ", SA_RESTART" : text; handle(again ? SA_RESTART : 0); waiter = pthread_self(); \
    pthread_create(&t, 0, other, (void *)(long)(what)); errno = 0; r = (call); int e = errno; \
    if (again) { errno = e; CHECK(good); if (signals != 2) printf("%d signals\n", (int)signals); CHECK(signals == 2); } else { errno = e; CHECK(r == -1 && errno == EINTR); CHECK(signals == 1); } \
    again_rest(again, what); pthread_join(t, 0); } } while (0)
/* The byte of the round that ended early must not be there for the next one. */
static int rest = -1;
static void again_rest(int again, int what)
{
    char c;
    if (!again && what == FEED && rest >= 0) while (read(rest, &c, 1) < 0 && errno == EINTR) {}
}
static void fill(int fd)
{
    fcntl(fd, F_SETFL, O_NONBLOCK);
    while (write(fd, big, 4096) > 0) {}
    fcntl(fd, F_SETFL, 0);
}

int main(void)
{
    int p[2], s[2], fd;
    char c, path[100];
    alarm(40);
    now = "start";
    CHECK(!pipe(p));
    target = p[1]; rest = p[0];
    BOTH("read of a pipe", FEED, read(p[0], &c, 1), r == 1);
    for (int kind = 0; kind < 3; kind++) {
        struct iovec v = { &c, 1 };
        struct msghdr m = { .msg_iov = &v, .msg_iovlen = 1 };
        CHECK(!socketpair(AF_UNIX, (int[]){ SOCK_STREAM, SOCK_DGRAM, SOCK_SEQPACKET }[kind], 0, s));
        target = s[1]; rest = s[0];
        BOTH("read of a socket", FEED, read(s[0], &c, 1), r == 1);
        BOTH("recvmsg", FEED, recvmsg(s[0], &m, 0), r == 1);
        struct timeval limit = { 5, 0 };
        pthread_t t;
        setsockopt(s[0], SOL_SOCKET, SO_RCVTIMEO, &limit, sizeof limit);
        now = "read with a time limit, SA_RESTART";
        handle(SA_RESTART);
        waiter = pthread_self();
        pthread_create(&t, 0, other, (void *)FEED);
        errno = 0;
        CHECK(read(s[0], &c, 1) == -1 && errno == EINTR);
        pthread_join(t, 0);
        close(s[0]); close(s[1]);
    }

    /* A full pipe, and one that takes a part before the signal comes */
    for (int again = 0; again < 2; again++) {
        int q[2];
        pthread_t t;
        CHECK(!pipe(q));
        fill(q[1]);
        now = again ? "write to a full pipe, SA_RESTART" : "write to a full pipe";
        handle(again ? SA_RESTART : 0);
        waiter = pthread_self();
        target = q[0];
        fcntl(q[0], F_SETFL, O_NONBLOCK);
        pthread_create(&t, 0, other, (void *)DRAIN);
        errno = 0;
        long r = write(q[1], big, 1000);
        if (again) CHECK(r == 1000 && signals == 2);
        else CHECK(r == -1 && errno == EINTR && signals == 1);
        pthread_join(t, 0);
        close(q[0]); close(q[1]);

        CHECK(!pipe(q));
        now = "a part is written";
        handle(SA_RESTART);
        target = q[0];
        fcntl(q[0], F_SETFL, O_NONBLOCK);
        pthread_create(&t, 0, other, (void *)DRAIN);
        r = write(q[1], big, sizeof big);
        CHECK(r > 0 && r < (long)sizeof big);
        pthread_join(t, 0);
        close(q[0]); close(q[1]);
    }

    snprintf(path, sizeof path, "/tmp/restart-lock-%d", getpid());
    rest = -1;
    file = open(path, O_RDWR | O_CREAT, 0600);
    fd = open(path, O_RDWR);
    CHECK(!flock(file, LOCK_EX));
    BOTH("flock", again ? UNLOCK : -1, flock(fd, LOCK_EX), r == 0);
    close(fd); close(file);
    unlink(path);

    snprintf(name.sun_path, sizeof name.sun_path, "/tmp/restart-socket-%d", getpid());
    fd = socket(AF_UNIX, SOCK_STREAM, 0);
    CHECK(!bind(fd, (void *)&name, sizeof name) && !listen(fd, 4));
    BOTH("accept", again ? CONNECT : -1, accept(fd, 0, 0), r >= 0);
    close(fd);
    unlink(name.sun_path);

    snprintf(fifo, sizeof fifo, "/tmp/restart-fifo-%d", getpid());
    CHECK(!mkfifo(fifo, 0600));
    BOTH("open of a FIFO", again ? OPEN : -1, open(fifo, O_RDONLY), r >= 0);
    unlink(fifo);
    puts(failed ? "linux_restart_io: FAIL" : "linux_restart_io: PASS");
    return failed;
}
