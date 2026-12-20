// cc -O2 -static linux_nosignal.c -o checknosig
#define _GNU_SOURCE
#include <assert.h>
#include <errno.h>
#include <signal.h>
#include <stdio.h>
#include <string.h>
#include <sys/socket.h>
#include <unistd.h>

static volatile sig_atomic_t caught;
static void handle_pipe(int sig) { caught = sig; }

static void check_peer(int type) {
    int s[2], p[2];
    assert(socketpair(AF_UNIX, type, 0, s) == 0);
    assert(pipe(p) == 0);
    close(s[1]);
    caught = 0;
    assert(send(s[0], "a", 1, MSG_NOSIGNAL) == -1 && errno == EPIPE);
    assert(!caught);
    struct iovec v = { .iov_base = "b", .iov_len = 1 };
    struct msghdr m = { .msg_iov = &v, .msg_iovlen = 1 };
    assert(sendmsg(s[0], &m, MSG_NOSIGNAL) == -1 && errno == EPIPE);
    assert(!caught);
    union { struct cmsghdr align; char bytes[CMSG_SPACE(sizeof(int))]; } buf = {0};
    m.msg_control = buf.bytes;
    m.msg_controllen = sizeof(buf.bytes);
    struct cmsghdr *c = CMSG_FIRSTHDR(&m);
    c->cmsg_level = SOL_SOCKET;
    c->cmsg_type = SCM_RIGHTS;
    c->cmsg_len = CMSG_LEN(sizeof(int));
    memcpy(CMSG_DATA(c), &p[1], sizeof(int));
    assert(sendmsg(s[0], &m, MSG_NOSIGNAL) == -1 && errno == EPIPE);
    assert(!caught);
    close(p[1]);
    char b;
    assert(read(p[0], &b, 1) == 0);
    close(p[0]);
    assert(write(s[0], "c", 1) == -1 && errno == EPIPE);
    assert(caught == (type == SOCK_STREAM ? SIGPIPE : 0));
    close(s[0]);
}

int main(void) {
    assert(signal(SIGPIPE, handle_pipe) != SIG_ERR);
    check_peer(SOCK_STREAM);
    check_peer(SOCK_SEQPACKET);
    puts("Unix MSG_NOSIGNAL passed");
    return 0;
}
