// cc -O2 -static -DLXE_LIMIT_TEST linux_seqpacket.c -o checkseq
#define _GNU_SOURCE
#include <assert.h>
#include <errno.h>
#include <fcntl.h>
#include <stdio.h>
#include <string.h>
#include <sys/socket.h>
#include <unistd.h>

enum { LIMIT = 16384 };
static char data[LIMIT + 1], copy[LIMIT];

int main(void) {
    for (size_t i = 0; i < sizeof(data); ++i) data[i] = (char)(i * 13);
    int s[2], p[2];
    assert(socketpair(AF_UNIX, SOCK_SEQPACKET | SOCK_NONBLOCK, 0, s) == 0);
    assert(pipe(p) == 0);
    struct iovec vec[] = {{data, 4095}, {data + 4095, LIMIT - 4095}};
    union { struct cmsghdr align; char bytes[CMSG_SPACE(sizeof(int))]; } buf = {0};
    struct msghdr m = {.msg_iov = vec, .msg_iovlen = 2,
                       .msg_control = buf.bytes, .msg_controllen = sizeof(buf.bytes)};
    struct cmsghdr *c = CMSG_FIRSTHDR(&m);
    c->cmsg_level = SOL_SOCKET;
    c->cmsg_type = SCM_RIGHTS;
    c->cmsg_len = CMSG_LEN(sizeof(int));
    memcpy(CMSG_DATA(c), &p[0], sizeof(int));
    assert(sendmsg(s[0], &m, 0) == LIMIT);
    close(p[0]);
    memset(&buf, 0, sizeof(buf));
    vec[0] = (struct iovec){copy, 8192};
    vec[1] = (struct iovec){copy + 8192, LIMIT - 8192};
    assert(recvmsg(s[1], &m, 0) == LIMIT);
    assert(!(m.msg_flags & (MSG_TRUNC | MSG_CTRUNC)) && !memcmp(data, copy, LIMIT));
    c = CMSG_FIRSTHDR(&m);
    assert(c && c->cmsg_type == SCM_RIGHTS && c->cmsg_len == CMSG_LEN(sizeof(int)));
    int fd;
    memcpy(&fd, CMSG_DATA(c), sizeof(fd));
    char b;
    assert(write(p[1], "x", 1) == 1 && read(fd, &b, 1) == 1 && b == 'x');
    close(fd);
    close(p[1]);
    assert(write(s[0], data, LIMIT) == LIMIT);
    assert(read(s[1], copy, LIMIT) == LIMIT && !memcmp(data, copy, LIMIT));
    assert(send(s[0], data, 8000, 0) == 8000);
    assert(write(s[0], "z", 1) == 1);
    m = (struct msghdr){.msg_iov = vec, .msg_iovlen = 1};
    vec[0].iov_len = 37;
    assert(recvmsg(s[1], &m, 0) == 37 && (m.msg_flags & MSG_TRUNC));
    assert(read(s[1], &b, 1) == 1 && b == 'z');
#ifdef LXE_LIMIT_TEST
    assert(send(s[0], data, sizeof(data), 0) == -1 && errno == EMSGSIZE);
    assert(read(s[1], &b, 1) == -1 && errno == EAGAIN);
#endif
    close(s[0]);
    close(s[1]);
    assert(pipe2(p, O_DIRECT) == 0);
    assert(write(p[1], data, 4097) == 4097);
    assert(read(p[0], copy, LIMIT) == 4096 && read(p[0], copy, LIMIT) == 1);
    close(p[0]);
    close(p[1]);
    puts("large seqpacket and packet pipe checks passed");
    return 0;
}
