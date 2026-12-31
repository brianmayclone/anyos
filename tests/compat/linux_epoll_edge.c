/* Edge-triggered epoll: data that arrives after the program emptied a buffer
 * must be reported, even if the program did not wait in between.
 *   lxe run /opt/linux_epoll_edge
 * The terminal of a window is checked by hand: run it there with "keys" and
 * type ten letters quickly.
 */
#define _GNU_SOURCE
#include <arpa/inet.h>
#include <errno.h>
#include <fcntl.h>
#include <pty.h>
#include <stdio.h>
#include <string.h>
#include <sys/epoll.h>
#include <sys/socket.h>
#include <termios.h>
#include <unistd.h>

static int failures;

static void check(int ok, const char *name, const char *what) {
    if (!ok) {
        failures++;
        printf("linux_epoll_edge: FAILED %s: %s (errno %d)\n", name, what, errno);
    }
}

static int events(int queue, int ms) {
    struct epoll_event e = {0};
    return epoll_wait(queue, &e, 1, ms) == 1 ? (int)e.events : 0;
}

static int watch(int fd, unsigned mask) {
    int queue = epoll_create1(0);
    struct epoll_event e = {.events = mask | EPOLLET};
    fcntl(fd, F_SETFL, O_NONBLOCK);
    return epoll_ctl(queue, EPOLL_CTL_ADD, fd, &e) == 0 ? queue : -1;
}

static void input(const char *name, int in, int out) {
    char data[64];
    int queue = watch(in, EPOLLIN);
    check(write(out, "one\n", 4) == 4 && events(queue, 2000) == EPOLLIN, name, "first data");
    check(events(queue, 50) == 0, name, "reported once");
    for (int i = 0; i < 5; i++) {
        usleep(20000);
        check(read(in, data, sizeof data) == 4, name, "read");
        check(write(out, "two\n", 4) == 4, name, "write");
        usleep(20000); /* it has arrived before the program waits */
        check(events(queue, 2000) == EPOLLIN, name, "new data after the buffer was emptied");
    }
    check(write(out, "six\n", 4) == 4 && events(queue, 2000) == EPOLLIN, name, "more data");
    close(queue);
    while (read(in, data, sizeof data) > 0) {}
}

static void output(const char *name, int out, int in) {
    static char data[65536];
    int queue = watch(out, EPOLLOUT);
    fcntl(in, F_SETFL, O_NONBLOCK);
    check(events(queue, 2000) == EPOLLOUT, name, "writable");
    for (int i = 0; i < 3; i++) {
        long sent = 0, got = 0;
        ssize_t n;
        for (int idle = 0; idle < 20;) {
            if ((n = write(out, data, sizeof data)) > 0) sent += n, idle = 0;
            else usleep(5000), idle++;
        }
        for (int idle = 0; got < sent && idle < 400;) {
            if ((n = read(in, data, sizeof data)) > 0) got += n, idle = 0;
            else usleep(5000), idle++;
        }
        check(got == sent && sent > 0, name, "all bytes arrive");
        usleep(50000);
        check(events(queue, 2000) == EPOLLOUT, name, "writable again after a full buffer");
    }
    close(queue);
}

static void tcp(int family) {
    const char *name = family == AF_INET ? "TCP" : "TCP over IPv6";
    struct sockaddr_storage address = {0};
    socklen_t size = family == AF_INET ? sizeof(struct sockaddr_in) : sizeof(struct sockaddr_in6);
    address.ss_family = family;
    if (family == AF_INET) ((struct sockaddr_in *)&address)->sin_addr.s_addr = htonl(INADDR_LOOPBACK);
    else ((struct sockaddr_in6 *)&address)->sin6_addr = in6addr_loopback;
    int server = socket(family, SOCK_STREAM, 0), client = socket(family, SOCK_STREAM, 0);
    int ok = bind(server, (void *)&address, size) == 0 && listen(server, 1) == 0
        && getsockname(server, (void *)&address, &size) == 0 && connect(client, (void *)&address, size) == 0;
    int peer = ok ? accept(server, 0, 0) : -1;
    check(peer >= 0, name, "connection");
    if (peer < 0) return;
    input(name, client, peer);
    input(name, peer, client);
    output(name, client, peer);
    char byte;
    int queue = watch(client, EPOLLIN);
    check(write(peer, "x", 1) == 1 && events(queue, 2000) == EPOLLIN, name, "last byte");
    check(read(client, &byte, 1) == 1, name, "read the last byte");
    close(peer);
    usleep(50000);
    check(events(queue, 2000) & EPOLLIN, name, "end of the stream");
    check(read(client, &byte, 1) == 0, name, "read the end");
    close(queue), close(client), close(server);
}

static void udp(void) {
    struct sockaddr_in address = {.sin_family = AF_INET, .sin_addr.s_addr = htonl(INADDR_LOOPBACK)};
    socklen_t size = sizeof address;
    int a = socket(AF_INET, SOCK_DGRAM, 0), b = socket(AF_INET, SOCK_DGRAM, 0);
    check(bind(a, (void *)&address, size) == 0 && getsockname(a, (void *)&address, &size) == 0
          && connect(b, (void *)&address, size) == 0, "UDP", "connection");
    input("UDP", a, b);
    int queue = watch(a, EPOLLIN);
    char byte;
    check(send(b, "", 0, 0) == 0 && events(queue, 2000) == EPOLLIN && recv(a, &byte, 1, 0) == 0, "UDP", "empty datagram");
    close(queue), close(a), close(b);
}

/* Keys typed between a read and the next wait. */
static int keys(void) {
    struct termios old, raw;
    char data[64];
    int have = 0, queue = watch(0, EPOLLIN);
    tcgetattr(0, &old);
    raw = old;
    cfmakeraw(&raw);
    tcsetattr(0, TCSANOW, &raw);
    puts("TYPE TEN LETTERS\r");
    while (have < 10 && events(queue, have ? 4000 : 30000) & EPOLLIN) {
        int n = read(0, data, sizeof data);
        if (n > 0) have += n;
        usleep(300000);
    }
    tcsetattr(0, TCSANOW, &old);
    printf("linux_epoll_edge keys: %s, %d of 10\n", have == 10 ? "PASS" : "FAILED", have);
    return have != 10;
}

int main(int argc, char **argv) {
    int fds[2], master, slave;
    if (argc > 1 && !strcmp(argv[1], "keys")) return keys();
    check(pipe(fds) == 0, "pipe", "creation");
    input("pipe", fds[0], fds[1]);
    check(socketpair(AF_UNIX, SOCK_STREAM, 0, fds) == 0, "socket pair", "creation");
    input("socket pair", fds[0], fds[1]);
    tcp(AF_INET);
    tcp(AF_INET6);
    udp();
    check(openpty(&master, &slave, 0, 0, 0) == 0, "terminal", "creation");
    struct termios raw;
    tcgetattr(slave, &raw);
    cfmakeraw(&raw);
    check(tcsetattr(slave, TCSANOW, &raw) == 0, "terminal", "raw mode");
    input("terminal master", master, slave);
    input("terminal", slave, master);
    if (!failures) puts("linux_epoll_edge: PASS");
    return failures != 0;
}
