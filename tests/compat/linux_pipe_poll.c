// SPDX-License-Identifier: MIT
// A partial page of space does not guarantee an atomic pipe write.
#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <poll.h>
#include <stdio.h>
#include <unistd.h>

#define CHECK(x) do { if (!(x)) { fprintf(stderr, "failed: %s at %d\n", #x, __LINE__); return 1; } } while (0)

int main(void) {
    char page[4096] = {0};
    int fds[2];
    CHECK(pipe2(fds, O_NONBLOCK) == 0);
    struct pollfd p = { .fd = fds[1], .events = POLLOUT };
    CHECK(poll(&p, 1, 0) == 1 && p.revents == POLLOUT);
    CHECK(write(fds[1], page, sizeof page) == sizeof page);
    while (write(fds[1], page, sizeof page) == sizeof page) {}
    CHECK(errno == EAGAIN);
    CHECK(read(fds[0], page, 1) == 1);
    CHECK(poll(&p, 1, 0) == 0 && p.revents == 0);
    CHECK(write(fds[1], page, 2) == -1 && errno == EAGAIN);
    CHECK(read(fds[0], page, sizeof page - 1) == sizeof page - 1);
    CHECK(poll(&p, 1, 0) == 1 && p.revents == POLLOUT);
    CHECK(write(fds[1], page, sizeof page) == sizeof page);
    close(fds[0]);
    close(fds[1]);
    puts("linux_pipe_poll OK");
    return 0;
}
