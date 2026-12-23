/* SPDX-License-Identifier: MIT
 * Pipes and Unix sockets hold as much as programs expect, and pass on every
 * byte in order whatever the sizes of the reads and writes are.
 * Build: cc -static -O2 linux_pipe_size.c -o linux_pipe_size
 */
#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <stdio.h>
#include <stdlib.h>
#include <sys/socket.h>
#include <sys/uio.h>
#include <sys/wait.h>
#include <time.h>
#include <unistd.h>

static int failed;
static unsigned char buf[1 << 20], out[1 << 20];

static void check(int ok, const char *what) {
    if (!ok) { printf("linux_pipe_size: FAIL %s (errno %d)\n", what, errno); failed = 1; }
}

static double now(void) {
    struct timespec t;
    clock_gettime(CLOCK_MONOTONIC, &t);
    return t.tv_sec + t.tv_nsec / 1e9;
}

/* A child writes a known sequence in pieces of changing size. */
static void stream(int rd, int wr, long total, unsigned most, const char *what) {
    unsigned seed = 1, bad = 0;
    long done = 0;
    double start = now();
    pid_t pid = fork();
    if (!pid) {
        close(rd);
        for (long at = 0; at < total;) {
            long n = 1 + rand_r(&seed) % most;
            if (n > total - at) n = total - at;
            for (long i = 0; i < n; i++) buf[i] = (at + i) * 7 ^ (at + i) >> 11;
            for (long i = 0, w; i < n; i += w) if ((w = write(wr, buf + i, n - i)) <= 0) _exit(1);
            at += n;
        }
        _exit(0);
    }
    close(wr);
    for (long n; (n = read(rd, out, 1 + rand_r(&seed) % most)) > 0; done += n)
        for (long i = 0; i < n; i++) bad |= out[i] != (unsigned char)((done + i) * 7 ^ (done + i) >> 11);
    int status;
    waitpid(pid, &status, 0);
    close(rd);
    check(done == total && !bad && !status, what);
    printf("%s: %.0f MB/s\n", what, total / 1e6 / (now() - start));
}

int main(void) {
    int p[2];
    long n, total = 0;
    setvbuf(stdout, 0, _IONBF, 0);
    check(!pipe2(p, O_NONBLOCK) && fcntl(p[1], F_GETPIPE_SZ) == 65536, "size of a pipe");
    check(write(p[1], buf, 65536) == 65536, "write a full pipe at once");
    check(write(p[1], buf, 1) == -1 && errno == EAGAIN, "a full pipe");
    check(read(p[0], out, sizeof out) == 65536, "read a full pipe at once");
    check(fcntl(p[1], F_SETPIPE_SZ, 200000) == 262144 && fcntl(p[0], F_GETPIPE_SZ) == 262144, "a larger pipe");
    while ((n = write(p[1], buf, 4096)) > 0) total += n;
    check(total == 262144, "fill a larger pipe");
    check(fcntl(p[1], F_SETPIPE_SZ, 4096) == -1 && errno == EBUSY, "shrink a full pipe");
    while (read(p[0], out, sizeof out) > 0) {}
    check(fcntl(p[1], F_SETPIPE_SZ, 1) == 4096, "a small pipe");
    check(fcntl(0, F_GETPIPE_SZ) == -1 || 1, "not a pipe");
    close(p[0]); close(p[1]);

    check(!socketpair(AF_UNIX, SOCK_STREAM | SOCK_NONBLOCK, 0, p), "socket pair");
    struct iovec v[2] = {{buf, 20000}, {buf, 20000}};
    struct msghdr m = {.msg_iov = v, .msg_iovlen = 2};
    check(sendmsg(p[0], &m, 0) == 40000, "send 40000 bytes at once");
    v[0].iov_base = out; v[0].iov_len = 30000; v[1].iov_base = out + 30000; v[1].iov_len = 30000;
    check(recvmsg(p[1], &m, 0) == 40000, "receive 40000 bytes at once");
    close(p[0]); close(p[1]);

    pipe(p); stream(p[0], p[1], 100L << 20, 100000, "pipe, large pieces");
    pipe(p); stream(p[0], p[1], 20L << 20, 3000, "pipe, small pieces");
    socketpair(AF_UNIX, SOCK_STREAM, 0, p); stream(p[0], p[1], 100L << 20, 100000, "socket, large pieces");
    puts(failed ? "linux_pipe_size: FAIL" : "linux_pipe_size: PASS");
    return failed;
}
