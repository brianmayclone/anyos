// SPDX-License-Identifier: MIT
// A list of descriptors may be empty. Android's LocalSocket sends one with
// every write. Such writes are plain ones: one read can take several.
#include <errno.h>
#include <stdio.h>
#include <string.h>
#include <sys/socket.h>
#include <unistd.h>
#define CHECK(e) do { if (!(e)) { printf("EMPTY_RIGHTS FAIL line=%d errno=%d\n", __LINE__, errno); return 1; } } while (0)

static ssize_t put(int fd, const char *text, const int *passed, int count) {
    union { struct cmsghdr h; char room[CMSG_SPACE(8)]; } c = {0};
    struct iovec v = { (void *)text, strlen(text) };
    struct msghdr m = { .msg_iov = &v, .msg_iovlen = 1, .msg_control = &c, .msg_controllen = CMSG_SPACE(count * sizeof(int)) };
    c.h.cmsg_len = CMSG_LEN(count * sizeof(int));
    c.h.cmsg_level = SOL_SOCKET;
    c.h.cmsg_type = SCM_RIGHTS;
    if (count) memcpy(CMSG_DATA(&c.h), passed, count * sizeof(int));
    return sendmsg(fd, &m, MSG_NOSIGNAL);
}

int main(void) {
    int s[2], p[2], got = -1;
    char b[64] = {0};
    CHECK(!socketpair(AF_UNIX, SOCK_STREAM, 0, s) && !pipe(p));
    for (int i = 0; i < 2000; i++) {
        CHECK(put(s[0], "abc", 0, 0) == 3 && put(s[0], "def", 0, 0) == 3);
        CHECK(read(s[1], b, sizeof b) == 6 && !memcmp(b, "abcdef", 6));
    }
    // One with content still arrives.
    CHECK(put(s[0], "x", &p[1], 1) == 1);
    union { struct cmsghdr h; char room[CMSG_SPACE(8)]; } c = {0};
    struct iovec v = { b, sizeof b };
    struct msghdr m = { .msg_iov = &v, .msg_iovlen = 1, .msg_control = &c, .msg_controllen = sizeof c };
    CHECK(recvmsg(s[1], &m, 0) == 1 && m.msg_controllen && c.h.cmsg_type == SCM_RIGHTS && c.h.cmsg_len == CMSG_LEN(4));
    memcpy(&got, CMSG_DATA(&c.h), 4);
    CHECK(got > 2 && write(got, "y", 1) == 1 && read(p[0], b, 1) == 1 && b[0] == 'y');
    puts("EMPTY_RIGHTS_OK");
    return 0;
}
