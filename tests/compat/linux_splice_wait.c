// SPDX-License-Identifier: MIT
// Wake a blocked splice on either end. Exercise a destination that grew
// beyond its initial allocation, then force a full queue and a short move.
#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <signal.h>
#include <stdio.h>
#include <string.h>
#include <sys/wait.h>
#include <unistd.h>

#define CHECK(test) do { if (!(test)) { printf("splice wait failed at %d errno %d\n", __LINE__, errno); return 1; } } while (0)

static int joined(pid_t pid) {
    int status;
    return waitpid(pid, &status, 0) == pid && status == 0;
}

// Neither call may sleep if either pipe descriptor has O_NONBLOCK.
static int nonblocking(int in, int out) {
    for (int i = 0; i < 2; ++i) {
        int fd = i ? out : in;
        CHECK(fcntl(fd, F_SETFL, O_NONBLOCK) == 0);
        CHECK(tee(in, out, 1, 0) == -1 && errno == EAGAIN);
        CHECK(splice(in, NULL, out, NULL, 1, 0) == -1 && errno == EAGAIN);
        CHECK(fcntl(fd, F_SETFL, 0) == 0);
    }
    return 0;
}

int main(void) {
    alarm(15);
    int src[2], dst[2];
    CHECK(!pipe(src) && !pipe(dst));
    CHECK(!nonblocking(src[0], dst[1]));
    pid_t pid = fork();
    CHECK(pid >= 0);
    if (!pid) {
        usleep(30000);
        _exit(write(src[1], "pipe", 4) == 4 ? 0 : 1);
    }
    CHECK(splice(src[0], NULL, dst[1], NULL, 4, 0) == 4);
    CHECK(joined(pid));
    char buf[4096];
    CHECK(read(dst[0], buf, 4) == 4 && !memcmp(buf, "pipe", 4));
    int capacity = fcntl(dst[1], F_GETPIPE_SZ);
    CHECK(capacity >= 4096 && !(capacity % 4096));
    memset(buf, 'a', sizeof(buf));
    for (int n = 0; n < capacity; n += 4096) {
        CHECK(write(src[1], buf, sizeof(buf)) == sizeof(buf));
        CHECK(splice(src[0], NULL, dst[1], NULL, sizeof(buf), 0) == sizeof(buf));
    }
    int empty[2];
    CHECK(!pipe(empty) && !close(empty[1]));
    CHECK(!nonblocking(empty[0], dst[1]));
    CHECK(!close(empty[0]));
    CHECK(write(src[1], "last", 4) == 4);
    CHECK(tee(src[0], dst[1], 4, SPLICE_F_NONBLOCK) == -1 && errno == EAGAIN);
    CHECK(splice(src[0], NULL, dst[1], NULL, 4, SPLICE_F_NONBLOCK) == -1 && errno == EAGAIN);
    CHECK(!nonblocking(src[0], dst[1]));
    pid = fork();
    CHECK(pid >= 0);
    if (!pid) {
        usleep(30000);
        _exit(read(dst[0], buf, sizeof(buf)) == sizeof(buf) ? 0 : 2);
    }
    CHECK(splice(src[0], NULL, dst[1], NULL, 9, 0) == 4);
    CHECK(joined(pid));
    for (int n = 4096; n < capacity; n += 4096) {
        CHECK(read(dst[0], buf, sizeof(buf)) == sizeof(buf));
        for (size_t i = 0; i < sizeof(buf); ++i) CHECK(buf[i] == 'a');
    }
    CHECK(read(dst[0], buf, 4) == 4 && !memcmp(buf, "last", 4));
    puts("BLOCK_OK");
    return 0;
}
