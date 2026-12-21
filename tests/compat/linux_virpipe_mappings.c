// SPDX-License-Identifier: MIT
// Build with cc -O2 -static and run via lxe gui --user in a VirGL guest.
// Keep more mappings alive than fit in the 1024-entry native FD table.
// As in Mesa vtest v2, close each peer FD immediately after shared mmap.
#define _GNU_SOURCE
#include <assert.h>
#include <fcntl.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>
#include <sys/mman.h>
#include <sys/socket.h>
#include <sys/un.h>
#include <unistd.h>
int main(void) {
    int s = socket(AF_UNIX, SOCK_STREAM, 0);
    struct sockaddr_un a = {.sun_family = AF_UNIX, .sun_path = "/tmp/.virgl_test"};
    assert(!connect(s, (struct sockaddr *)&a, sizeof a));
#define sendcmd(...)                                                                               \
    do {                                                                                           \
        uint32_t t[] = {__VA_ARGS__};                                                              \
        assert(write(s, t, sizeof t) == sizeof t);                                                 \
    } while (0)
    sendcmd(4, 8, 0x70616d, 1, 11, 2);
    uint32_t r[3];
    assert(read(s, r, sizeof r) == sizeof r && r[2] == 2);
    unsigned char *p[1351];
    for (int i = 1; i <= 1350; i++) {
        sendcmd(11, 12, i, 2, 1, 10, 16, 16, 1, 1, 0, 0, 1024);
        _Alignas(struct cmsghdr) char ctrl[CMSG_SPACE(sizeof(int))], dummy;
        struct iovec io = {&dummy, 1};
        struct msghdr m = {
            .msg_iov = &io, .msg_iovlen = 1, .msg_control = ctrl, .msg_controllen = sizeof ctrl};
        assert(recvmsg(s, &m, 0) == 1);
        struct cmsghdr *c = CMSG_FIRSTHDR(&m);
        assert(c && c->cmsg_type == SCM_RIGHTS);
        int fd;
        memcpy(&fd, CMSG_DATA(c), sizeof fd);
        assert(fcntl(fd, F_GET_SEALS) == 7);
        p[i] = mmap(0, 1024, 3, MAP_SHARED, fd, 0);
        assert(p[i] != MAP_FAILED);
        close(fd);
        for (int j = 0; j < 1024; j++)
            p[i][j] = (i + j) % 256;
    }
    puts("1350 mappings");
    for (int i = 1; i <= 1350; i++) {
        for (int j = 0; j < 1024; j++)
            assert(p[i][j] == (i + j) % 256);
        sendcmd(1, 3, i);
        munmap(p[i], 1024);
    }
    sendcmd(2, 7, 0, 0);
    assert(read(s, r, sizeof r) == sizeof r && r[1] == 7);
    puts("mappings OK");
}
