// SPDX-License-Identifier: MIT
// Build with cc -static and run as a normal LXE user. No packets leave
// the guest. The LXE blocking receive fallback would wait three seconds.
#include <arpa/inet.h>
#include <assert.h>
#include <errno.h>
#include <fcntl.h>
#include <stdio.h>
#include <sys/socket.h>
#include <time.h>
#include <unistd.h>

static void check_empty(int family) {
    int fd = socket(family, SOCK_DGRAM, IPPROTO_UDP);
    assert(fd >= 0);
    struct sockaddr_in v4 = {.sin_family = AF_INET};
    struct sockaddr_in6 v6 = {.sin6_family = AF_INET6};
    if (family == AF_INET) {
        assert(bind(fd, (struct sockaddr *)&v4, sizeof v4) == 0);
    } else {
        assert(bind(fd, (struct sockaddr *)&v6, sizeof v6) == 0);
    }
    int flags = fcntl(fd, F_GETFL);
    assert(flags >= 0 && !(flags & O_NONBLOCK));
    char byte;
    struct iovec vec = {&byte, 1};
    struct msghdr msg = {.msg_iov = &vec, .msg_iovlen = 1};
    struct timespec begin, end;
    assert(clock_gettime(CLOCK_MONOTONIC, &begin) == 0);
    assert(recvfrom(fd, &byte, 1, MSG_DONTWAIT, NULL, NULL) < 0 && errno == EAGAIN);
    assert(recvmsg(fd, &msg, MSG_DONTWAIT) < 0 && errno == EAGAIN);
    assert(fcntl(fd, F_GETFL) == flags);
    assert(fcntl(fd, F_SETFL, flags | O_NONBLOCK) == 0);
    assert(recvfrom(fd, &byte, 1, 0, NULL, NULL) < 0 && errno == EAGAIN);
    assert(clock_gettime(CLOCK_MONOTONIC, &end) == 0);
    long elapsed = (end.tv_sec - begin.tv_sec) * 1000 + (end.tv_nsec - begin.tv_nsec) / 1000000;
    printf("UDP family %d: three empty reads took %ld ms\n", family, elapsed);
    assert(elapsed >= 0 && elapsed < 1000);
    assert(close(fd) == 0);
}

int main(void) {
    check_empty(AF_INET);
    check_empty(AF_INET6);
    return 0;
}
