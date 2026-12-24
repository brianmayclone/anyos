/* sendfile into sockets, pipes and files, and the first bytes of a server.
 *   lxe run /opt/linux_sendfile
 */
#define _GNU_SOURCE
#include <arpa/inet.h>
#include <errno.h>
#include <fcntl.h>
#include <pthread.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/ioctl.h>
#include <sys/mman.h>
#include <sys/sendfile.h>
#include <sys/socket.h>
#include <unistd.h>

#define SIZE (3 * 1024 * 1024 + 17)
static int failures;
static unsigned char *want;

static void check(int ok, const char *name, const char *what) {
    if (!ok) {
        failures++;
        printf("linux_sendfile: FAILED %s: %s (errno %d)\n", name, what, errno);
    }
}

struct reader { int fd; size_t from, got; int same; };

static void *drain(void *arg) {
    struct reader *r = arg;
    static __thread unsigned char buf[50000];
    ssize_t n;
    r->same = 1;
    while ((n = read(r->fd, buf, sizeof buf)) > 0) {
        if (memcmp(buf, want + r->from + r->got, n)) r->same = 0;
        r->got += n;
    }
    return NULL;
}

/* Send everything after `from`; `by_offset` leaves the file position alone. */
static void through(const char *name, int file, int out, int in, int by_offset) {
    size_t from = 1000, sent = 0;
    struct reader r = { in, from, 0, 0 };
    pthread_t thread;
    off_t offset = from;
    lseek(file, by_offset ? 5 : from, SEEK_SET);
    pthread_create(&thread, NULL, drain, &r);
    while (from + sent < SIZE) {
        ssize_t n = sendfile(out, file, by_offset ? &offset : NULL, SIZE);
        if (n < 0 && errno == EAGAIN) { usleep(500); continue; }
        check(n > 0, name, "sendfile");
        if (n <= 0) break;
        sent += n;
        check(!by_offset || offset == (off_t)(from + sent), name, "offset");
    }
    check(lseek(file, 0, SEEK_CUR) == (by_offset ? 5 : (off_t)(from + sent)), name, "position");
    close(out);
    pthread_join(thread, NULL);
    close(in);
    check(r.same && r.got == SIZE - from, name, "content");
}

static void tcp(int pair[2]) {
    struct sockaddr_in at = { .sin_family = AF_INET, .sin_addr.s_addr = htonl(INADDR_LOOPBACK) };
    socklen_t len = sizeof at;
    int listener = socket(AF_INET, SOCK_STREAM, 0);
    check(!bind(listener, (void *)&at, len) && !listen(listener, 1)
          && !getsockname(listener, (void *)&at, &len), "tcp", "listen");
    pair[0] = socket(AF_INET, SOCK_STREAM, 0);
    check(!connect(pair[0], (void *)&at, len), "tcp", "connect");
    pair[1] = accept(listener, NULL, NULL);
    close(listener);
}

int main(void) {
    int s[2], p[2], on = 1;
    want = malloc(SIZE);
    for (size_t i = 0; i < SIZE; i++) want[i] = i * 31 + (i >> 9);
    char path[] = "/tmp/sendfile-XXXXXX";
    int file = mkstemp(path);
    unlink(path);
    for (size_t at = 0; at < SIZE;) {
        ssize_t n = write(file, want + at, SIZE - at);
        if (n <= 0) { check(0, "file", "write"); return 1; }
        at += n;
    }

    for (int by_offset = 0; by_offset < 2; by_offset++) {
        tcp(s);
        through("tcp", file, s[0], s[1], by_offset);
        tcp(s);
        fcntl(s[0], F_SETFL, O_NONBLOCK);
        through("tcp nonblocking", file, s[0], s[1], by_offset);
        socketpair(AF_UNIX, SOCK_STREAM, 0, s);
        through("unix", file, s[0], s[1], by_offset);
        if (pipe(p)) return 1;
        through("pipe", file, p[1], p[0], by_offset);
    }

    int copy = memfd_create("copy", 0);
    lseek(file, 0, SEEK_SET);
    size_t done = 0;
    ssize_t n;
    while ((n = sendfile(copy, file, NULL, SIZE)) > 0) done += n;
    check(done == SIZE, "file", "length");

    if (pipe(p)) return 1;
    errno = 0;
    check(sendfile(copy, p[0], NULL, 1) == -1 && errno == EINVAL, "from pipe", "must be EINVAL");
    check(sendfile(copy, 999, NULL, 1) == -1 && errno == EBADF, "from nothing", "must be EBADF");

    /* What nginx asks of the channel to its workers. */
    socketpair(AF_UNIX, SOCK_STREAM, 0, s);
    check(!ioctl(s[0], FIOASYNC, &on) && !fcntl(s[0], F_SETOWN, getpid()), "channel", "FIOASYNC, F_SETOWN");

    if (!failures) puts("linux_sendfile: PASS");
    return failures != 0;
}
