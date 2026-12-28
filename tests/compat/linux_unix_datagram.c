/* Datagrams between programs over Unix sockets, as Samba, logging and programs
 * that run only once use them: boundaries, names, connections, descriptors.
 *   cc -O2 -static linux_unix_datagram.c && ./a.out
 */
#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <poll.h>
#include <stddef.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/ioctl.h>
#include <sys/socket.h>
#include <sys/time.h>
#include <sys/un.h>
#include <sys/wait.h>
#include <unistd.h>

#define CHECK(test) do { if (!(test)) { \
    printf("linux_unix_datagram: FAILED line %d, errno %d\n", __LINE__, errno); exit(1); \
} } while (0)

static struct sockaddr_un at(const char *path) {
    struct sockaddr_un a = {.sun_family = AF_UNIX};
    strcpy(a.sun_path, path);
    return a;
}

static int make(const struct sockaddr_un *name) {
    int fd = socket(AF_UNIX, SOCK_DGRAM | SOCK_CLOEXEC, 0);
    CHECK(fd >= 0);
    if (name) CHECK(!bind(fd, (const void *)name, sizeof(*name)));
    return fd;
}

static short ready(int fd, short events) {
    struct pollfd p = {fd, events, 0};
    CHECK(poll(&p, 1, 0) >= 0);
    return p.revents;
}

int main(void) {
    char dir[] = "/tmp/dgram-XXXXXX", path[2][64], buf[64];
    CHECK(mkdtemp(dir));
    for (int i = 0; i < 2; i++) snprintf(path[i], 64, "%s/%c", dir, 'a' + i);
    struct sockaddr_un an = at(path[0]), bn = at(path[1]), from;
    socklen_t len;

    /* Names, boundaries, the address of the sender, empty and cut messages. */
    int a = make(&an), b = make(&bn), c = make(NULL);
    CHECK(sendto(a, "one", 3, 0, (void *)&bn, sizeof(bn)) == 3);
    CHECK(sendto(c, "second", 6, 0, (void *)&bn, sizeof(bn)) == 6);
    CHECK(sendto(a, "", 0, 0, (void *)&bn, sizeof(bn)) == 0);
    CHECK(ready(b, POLLIN | POLLOUT) == (POLLIN | POLLOUT));
    int size = 0;
    CHECK(!ioctl(b, FIONREAD, &size) && size == 3);
    len = sizeof(from);
    CHECK(recvfrom(b, buf, 64, MSG_PEEK, (void *)&from, &len) == 3 && !strcmp(from.sun_path, path[0]));
    len = sizeof(from);
    CHECK(recvfrom(b, buf, 64, 0, (void *)&from, &len) == 3 && !memcmp(buf, "one", 3));
    CHECK(len == offsetof(struct sockaddr_un, sun_path) + strlen(path[0]) + 1 && !strcmp(from.sun_path, path[0]));
    len = sizeof(from);
    CHECK(recvfrom(b, buf, 2, MSG_TRUNC, (void *)&from, &len) == 6 && !memcmp(buf, "se", 2) && len == 0);
    CHECK(recv(b, buf, 64, 0) == 0 && ready(b, POLLIN) == 0);
    CHECK(recv(b, buf, 64, MSG_DONTWAIT) == -1 && errno == EAGAIN);

    /* Errors that programs decide by: OBS and others look for a first copy. */
    struct sockaddr_un none = at("/tmp/dgram-nobody");
    CHECK(sendto(c, "x", 1, 0, (void *)&none, sizeof(none)) == -1 && errno == ENOENT);
    CHECK(send(c, "x", 1, 0) == -1 && errno == ENOTCONN);
    int second = socket(AF_UNIX, SOCK_DGRAM, 0);
    CHECK(bind(second, (void *)&an, sizeof(an)) == -1 && errno == EADDRINUSE && !close(second));
    int stream = socket(AF_UNIX, SOCK_STREAM, 0);
    CHECK(connect(stream, (void *)&an, sizeof(an)) == -1 && errno == EPROTOTYPE && !close(stream));
    CHECK(listen(a, 1) == -1 && errno == EOPNOTSUPP);
    int type = 0;
    len = sizeof(type);
    CHECK(!getsockopt(a, SOL_SOCKET, SO_TYPE, &type, &len) && type == SOCK_DGRAM);
    struct timeval limit = {0, 100000};
    CHECK(!setsockopt(b, SOL_SOCKET, SO_RCVTIMEO, &limit, sizeof(limit)));
    CHECK(recv(b, buf, 64, 0) == -1 && errno == EAGAIN);

    /* A connected socket only takes messages of its partner. */
    CHECK(!connect(a, (void *)&bn, sizeof(bn)) && send(a, "hi", 2, 0) == 2 && recv(b, buf, 64, 0) == 2);
    len = sizeof(from);
    CHECK(!getpeername(a, (void *)&from, &len) && !strcmp(from.sun_path, path[1]));
    CHECK(sendto(c, "x", 1, 0, (void *)&an, sizeof(an)) == -1 && errno == EPERM);
    CHECK(sendto(b, "back", 4, 0, (void *)&an, sizeof(an)) == 4 && read(a, buf, 64) == 4);
    struct sockaddr unspec = {.sa_family = AF_UNSPEC};
    CHECK(!connect(a, &unspec, sizeof(unspec)) && send(a, "x", 1, 0) == -1 && errno == ENOTCONN);

    /* A name of its own, and the end of the receiver. */
    struct sockaddr_un hidden = {.sun_family = AF_UNIX};
    int n = snprintf(hidden.sun_path + 1, 60, "dgram-%d", getpid());
    len = offsetof(struct sockaddr_un, sun_path) + 1 + n;
    int d = socket(AF_UNIX, SOCK_DGRAM, 0);
    CHECK(!bind(d, (void *)&hidden, len) && !connect(c, (void *)&hidden, len));
    CHECK(send(c, "abc", 3, 0) == 3 && recv(d, buf, 64, 0) == 3 && !close(d));
    CHECK(send(c, "x", 1, MSG_NOSIGNAL) == -1 && errno == ECONNREFUSED);

    /* Descriptors and the identity of the sender. */
    int pipes[2], on = 1;
    CHECK(!pipe(pipes) && !setsockopt(b, SOL_SOCKET, SO_PASSCRED, &on, sizeof(on)));
    union { struct cmsghdr align; char bytes[256]; } control = {0};
    struct iovec parts[2] = {{"left", 4}, {"right", 5}};
    struct msghdr msg = {.msg_name = &bn, .msg_namelen = sizeof(bn), .msg_iov = parts, .msg_iovlen = 2,
        .msg_control = control.bytes, .msg_controllen = CMSG_SPACE(sizeof(int))};
    struct cmsghdr *c0 = CMSG_FIRSTHDR(&msg);
    *c0 = (struct cmsghdr){.cmsg_level = SOL_SOCKET, .cmsg_type = SCM_RIGHTS, .cmsg_len = CMSG_LEN(sizeof(int))};
    memcpy(CMSG_DATA(c0), &pipes[1], sizeof(int));
    CHECK(sendmsg(a, &msg, 0) == 9 && !close(pipes[1]));
    struct iovec whole = {buf, 64};
    msg = (struct msghdr){.msg_name = &from, .msg_namelen = sizeof(from), .msg_iov = &whole, .msg_iovlen = 1,
        .msg_control = control.bytes, .msg_controllen = sizeof(control)};
    CHECK(recvmsg(b, &msg, 0) == 9 && !memcmp(buf, "leftright", 9) && !strcmp(from.sun_path, path[0]));
    int got = -1, sender = 0;
    for (struct cmsghdr *h = CMSG_FIRSTHDR(&msg); h; h = CMSG_NXTHDR(&msg, h)) {
        if (h->cmsg_type == SCM_RIGHTS) memcpy(&got, CMSG_DATA(h), sizeof(int));
        if (h->cmsg_type == SCM_CREDENTIALS) sender = ((struct ucred *)CMSG_DATA(h))->pid;
    }
    CHECK(got >= 0 && sender == getpid() && write(got, "!", 1) == 1 && read(pipes[0], buf, 1) == 1);

    /* A pair: a full queue makes the sender wait, nothing is lost. */
    int pair[2], status;
    CHECK(!socketpair(AF_UNIX, SOCK_DGRAM, 0, pair));
    int queued = 0;
    while (send(pair[0], &queued, sizeof(int), MSG_DONTWAIT) == sizeof(int)) queued++;
    CHECK(errno == EAGAIN && queued > 0 && !(ready(pair[0], POLLOUT) & POLLOUT));
    pid_t child = fork();
    CHECK(child >= 0);
    if (!child) {
        for (int i = queued; i < queued + 2000; i++) CHECK(send(pair[0], &i, sizeof(int), 0) == sizeof(int));
        _exit(0);
    }
    for (int i = 0, value; i < queued + 2000; i++) CHECK(recv(pair[1], &value, sizeof(int), 0) == sizeof(int) && value == i);
    CHECK(waitpid(child, &status, 0) == child && status == 0);
    CHECK(!close(pair[0]) && send(pair[1], "x", 1, MSG_NOSIGNAL) == -1 && errno == ECONNREFUSED);

    unlink(path[0]), unlink(path[1]), rmdir(dir);
    puts("linux_unix_datagram: PASS");
    return 0;
}
