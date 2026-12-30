// SPDX-License-Identifier: MIT
// Run from a terminal. Only the socket is read, never the terminal input.
#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <stdio.h>
#include <string.h>
#include <sys/ioctl.h>
#include <sys/socket.h>
#include <termios.h>
#include <unistd.h>

#define CHECK(x) do { if (!(x)) { printf("TERMINAL_RIGHTS FAIL line=%d errno=%d %s\n", __LINE__, errno, #x); return 1; } } while (0)

static int transfer(int flags) {
    struct termios before, after;
    struct winsize a = {0}, b = {0};
    int s[2], got = -1;
    CHECK(tcgetattr(STDIN_FILENO, &before) == 0);
    CHECK(ioctl(STDIN_FILENO, TIOCGWINSZ, &a) == 0 && a.ws_row && a.ws_col);
    CHECK(socketpair(AF_UNIX, SOCK_STREAM, 0, s) == 0);
    int sent = dup(STDIN_FILENO);
    CHECK(sent >= 0);
    // Opposite flags expose a receiver that just copies the sender's flags.
    CHECK(fcntl(sent, F_SETFD, flags ? 0 : FD_CLOEXEC) == 0);

    union { struct cmsghdr h; char room[CMSG_SPACE(sizeof(int))]; } c = {0};
    char byte = 'T';
    struct iovec v = { &byte, 1 };
    struct msghdr m = { .msg_iov = &v, .msg_iovlen = 1, .msg_control = &c, .msg_controllen = sizeof c };
    c.h.cmsg_len = CMSG_LEN(sizeof(int));
    c.h.cmsg_level = SOL_SOCKET;
    c.h.cmsg_type = SCM_RIGHTS;
    memcpy(CMSG_DATA(&c.h), &sent, sizeof sent);
    CHECK(sendmsg(s[0], &m, MSG_NOSIGNAL) == 1);
    CHECK(close(sent) == 0);

    memset(&c, 0, sizeof c);
    byte = 0;
    CHECK(recvmsg(s[1], &m, flags | MSG_DONTWAIT) == 1 && byte == 'T');
    CHECK(!(m.msg_flags & MSG_CTRUNC) && CMSG_FIRSTHDR(&m) == &c.h);
    CHECK(c.h.cmsg_level == SOL_SOCKET && c.h.cmsg_type == SCM_RIGHTS && c.h.cmsg_len == CMSG_LEN(sizeof got));
    memcpy(&got, CMSG_DATA(&c.h), sizeof got);
    CHECK(got > 0 && got != s[0] && got != s[1]);
    CHECK(close(s[0]) == 0 && close(s[1]) == 0);
    int fdflags = fcntl(got, F_GETFD);
    CHECK(fdflags >= 0 && (fdflags & FD_CLOEXEC) == (flags ? FD_CLOEXEC : 0));
    CHECK(tcgetattr(got, &after) == 0);
    CHECK(before.c_iflag == after.c_iflag && before.c_oflag == after.c_oflag &&
          before.c_cflag == after.c_cflag && before.c_lflag == after.c_lflag);
    CHECK(ioctl(got, TIOCGWINSZ, &b) == 0 && a.ws_row == b.ws_row && a.ws_col == b.ws_col);
    CHECK(close(got) == 0 && tcgetattr(STDIN_FILENO, &after) == 0);
    return 0;
}

int main(void) {
    if (transfer(0) || transfer(MSG_CMSG_CLOEXEC)) return 1;
    puts("TERMINAL_RIGHTS_OK");
    return 0;
}
