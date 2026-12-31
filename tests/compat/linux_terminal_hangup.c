// SPDX-License-Identifier: MIT
// Run without arguments in Terminal. After HANG LISTEN run with "send"
// in a second tab. Close that tab after HANG SENT, then open a fresh tab
// and run with "go". The second descriptor stays queued until then.
#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <poll.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/ioctl.h>
#include <sys/socket.h>
#include <sys/stat.h>
#include <sys/un.h>
#include <termios.h>
#include <unistd.h>

#define RETRY(x) TEMP_FAILURE_RETRY(x)
#define CHECK(x) do { if (!(x)) { \
    printf("HANG FAIL line=%d errno=%d %s\n", __LINE__, errno, #x); return 1; \
} } while (0)

static int live(void) {
    struct termios mode;
    struct winsize size = {0};
    CHECK(RETRY(ioctl(STDIN_FILENO, TCGETS, &mode)) == 0);
    CHECK(RETRY(ioctl(STDIN_FILENO, TIOCGWINSZ, &size)) == 0);
    CHECK(size.ws_row && size.ws_col);
    return 0;
}

static int hung_up(int fd) {
    struct termios mode;
    struct winsize size;
    struct pollfd p = { .fd = fd, .events = POLLIN };
    char byte;
    int ready = RETRY(poll(&p, 1, 0));
    printf("HANG fd=%d poll=%d/%x\n", fd, ready, (unsigned)p.revents);
    CHECK(ready == 1 && p.revents == (POLLIN | POLLERR | POLLHUP));
    CHECK(RETRY(read(fd, &byte, 1)) == 0);
    CHECK(RETRY(ioctl(fd, TCGETS, &mode)) == -1 && errno == EIO);
    CHECK(RETRY(ioctl(fd, TIOCGWINSZ, &size)) == -1 && errno == EIO);
    return 0;
}

static int character_device(int fd) {
    struct stat st;
    struct statx sx;
    CHECK(RETRY(fstat(fd, &st)) == 0 && S_ISCHR(st.st_mode));
    CHECK(RETRY(statx(fd, "", AT_EMPTY_PATH, STATX_TYPE, &sx)) == 0);
    CHECK((sx.stx_mask & STATX_TYPE) && S_ISCHR(sx.stx_mode));
    return 0;
}

static int message(int s, int *received) {
    int fd = STDIN_FILENO;
    union { struct cmsghdr h; char room[CMSG_SPACE(sizeof fd)]; } c = {0};
    char byte = received ? 0 : 'T';
    struct iovec v = { &byte, 1 };
    struct msghdr m = { .msg_iov = &v, .msg_iovlen = 1,
                        .msg_control = &c, .msg_controllen = sizeof c };
    if (!received) {
        c.h.cmsg_type = SCM_RIGHTS;
        c.h.cmsg_level = SOL_SOCKET;
        c.h.cmsg_len = CMSG_LEN(sizeof fd);
        memcpy(CMSG_DATA(&c.h), &fd, sizeof fd);
        CHECK(RETRY(sendmsg(s, &m, MSG_NOSIGNAL)) == 1);
        return 0;
    }
    CHECK(RETRY(recvmsg(s, &m, 0)) == 1 && byte == 'T');
    CHECK(!(m.msg_flags & MSG_CTRUNC) && CMSG_FIRSTHDR(&m) == &c.h);
    CHECK(c.h.cmsg_type == SCM_RIGHTS && c.h.cmsg_level == SOL_SOCKET);
    CHECK(c.h.cmsg_len == CMSG_LEN(sizeof fd));
    memcpy(received, CMSG_DATA(&c.h), sizeof fd);
    CHECK(*received > 2);
    return 0;
}

static int transfer(int s, int sending) {
    if (sending) {
        char ack;
        if (message(s, NULL)) return 1;
        CHECK(RETRY(read(s, &ack, 1)) == 1 && ack == 'A');
        if (message(s, NULL)) return 1;
        puts("HANG SENT");
        return 0;
    }
    CHECK(RETRY(listen(s, 2)) == 0);
    puts("HANG LISTEN");
    int sender = RETRY(accept(s, NULL, NULL));
    CHECK(sender >= 0);
    int fds[2];
    if (message(sender, &fds[0]) || character_device(fds[0])) return 1;
    CHECK(RETRY(write(sender, "A", 1)) == 1);
    int go = RETRY(accept(s, NULL, NULL));
    CHECK(go >= 0 && close(go) == 0);
    if (message(sender, &fds[1])) return 1;
    CHECK(close(sender) == 0 && fds[0] != fds[1]);
    for (int i = 0; i < 2; ++i) {
        if (character_device(fds[i]) || hung_up(fds[i])) return 1;
        CHECK(close(fds[i]) == 0);
    }
    return live();
}

int main(int argc, char **argv) {
    setbuf(stdout, NULL);
    int sending = argc == 2 && !strcmp(argv[1], "send");
    CHECK(argc == 1 || sending || (argc == 2 && !strcmp(argv[1], "go")));
    const char *tmp = getenv("TMPDIR");
    struct sockaddr_un a = { .sun_family = AF_UNIX };
    int n = snprintf(a.sun_path, sizeof a.sun_path, "%s/linux-terminal-hangup-%lu.sock",
                     tmp && *tmp ? tmp : "/tmp", (unsigned long)getuid());
    CHECK(n > 0 && (size_t)n < sizeof a.sun_path);
    if (live()) return 1;
    int s = socket(AF_UNIX, SOCK_STREAM, 0);
    CHECK(s >= 0);
    if (argc == 2) {
        CHECK(RETRY(connect(s, (struct sockaddr *)&a, sizeof a)) == 0);
        if (sending && transfer(s, 1)) return 1;
        CHECK(close(s) == 0);
        return 0;
    }
    // Never remove a pre-existing endpoint or a replacement at this path.
    struct stat bound, current;
    CHECK(RETRY(bind(s, (struct sockaddr *)&a, sizeof a)) == 0);
    CHECK(RETRY(lstat(a.sun_path, &bound)) == 0 && S_ISSOCK(bound.st_mode));
    int failed = transfer(s, 0);
    CHECK(RETRY(lstat(a.sun_path, &current)) == 0 && S_ISSOCK(current.st_mode));
    CHECK(current.st_dev == bound.st_dev && current.st_ino == bound.st_ino);
    CHECK(RETRY(unlink(a.sun_path)) == 0);
    CHECK(close(s) == 0);
    if (failed) return 1;
    puts("HANG DONE");
    return 0;
}
