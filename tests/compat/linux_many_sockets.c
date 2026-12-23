/* Many sockets at once in several processes. The kernel had one table of 256
 * sockets and one of 320 pipes for all programs together. */
#define _GNU_SOURCE
#include <arpa/inet.h>
#include <errno.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/socket.h>
#include <sys/wait.h>
#include <unistd.h>

enum { CHILDREN = 4, PAIRS = 300, UDP = 200 };

#define CHECK(c) do { if (!(c)) { \
    printf("linux_many_sockets: FAIL line %d: %s (%s)\n", __LINE__, #c, strerror(errno)); \
    fflush(stdout); _exit(1); } } while (0)

static void hold(int child, int ready, int go) {
    static int pair[PAIRS][2], udp[UDP];
    static struct sockaddr_in addr[UDP];
    for (int i = 0; i < PAIRS; i++)
        CHECK(socketpair(AF_UNIX, SOCK_STREAM | SOCK_NONBLOCK, 0, pair[i]) == 0);
    for (int i = 0; i < UDP; i++) {
        socklen_t len = sizeof addr[i];
        addr[i].sin_family = AF_INET;
        addr[i].sin_addr.s_addr = htonl(INADDR_LOOPBACK);
        CHECK((udp[i] = socket(AF_INET, SOCK_DGRAM, 0)) >= 0);
        CHECK(bind(udp[i], (void *)&addr[i], len) == 0);
        CHECK(getsockname(udp[i], (void *)&addr[i], &len) == 0 && addr[i].sin_port);
    }
    char byte = 1;
    CHECK(write(ready, &byte, 1) == 1);
    CHECK(read(go, &byte, 1) == 0); /* Every child holds its sockets now. */
    /* Write to all before reading, so that a mixed-up entry shows. */
    for (int i = 0; i < PAIRS; i++) {
        int out[2] = {child * 10000 + i, -i};
        CHECK(write(pair[i][0], &out[0], 4) == 4 && write(pair[i][1], &out[1], 4) == 4);
    }
    for (int i = 0; i < PAIRS; i++) {
        int in[2];
        CHECK(read(pair[i][1], &in[0], 4) == 4 && in[0] == child * 10000 + i);
        CHECK(read(pair[i][0], &in[1], 4) == 4 && in[1] == -i);
        CHECK(read(pair[i][0], in, 4) == -1 && errno == EAGAIN);
    }
    for (int i = 0; i < UDP; i++) {
        int out = child * 10000 + i, in = 0, to = (i + 1) % UDP;
        CHECK(sendto(udp[i], &out, 4, 0, (void *)&addr[to], sizeof addr[to]) == 4);
        CHECK(recv(udp[to], &in, 4, 0) == 4 && in == out);
    }
    _exit(0); /* The kernel closes everything. */
}

int main(void) {
    for (int round = 0; round < 3; round++) { /* A leak fills the tables. */
        int ready[2], go[2];
        CHECK(pipe(ready) == 0 && pipe(go) == 0);
        for (int i = 0; i < CHILDREN; i++) {
            pid_t pid = fork();
            CHECK(pid >= 0);
            if (!pid) {
                close(go[1]);
                close(ready[0]);
                hold(i, ready[1], go[0]);
            }
        }
        close(ready[1]);
        char byte;
        int count = 0;
        while (count < CHILDREN && read(ready[0], &byte, 1) == 1)
            count++;
        close(go[1]);
        int status, bad = count != CHILDREN;
        for (int i = 0; i < CHILDREN; i++)
            bad |= wait(&status) < 0 || status != 0;
        CHECK(!bad);
        close(ready[0]);
        close(go[0]);
    }
    puts("linux_many_sockets: PASS");
    return 0;
}
