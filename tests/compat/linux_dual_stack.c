/* IPv6 sockets also serve IPv4, unless a program asks for IPv6 only.
 *   lxe run /opt/linux_dual_stack
 */
#define _GNU_SOURCE
#include <arpa/inet.h>
#include <errno.h>
#include <poll.h>
#include <stdio.h>
#include <string.h>
#include <sys/epoll.h>
#include <sys/socket.h>
#include <unistd.h>

static int failures;

static void check(int ok, const char *what) {
    if (!ok) {
        failures++;
        printf("linux_dual_stack: FAILED %s (errno %d)\n", what, errno);
    }
}

static struct sockaddr_in v4(const char *ip, int port) {
    struct sockaddr_in a = {.sin_family = AF_INET, .sin_port = htons(port)};
    inet_pton(AF_INET, ip, &a.sin_addr);
    return a;
}

static struct sockaddr_in6 v6(const char *ip, int port) {
    struct sockaddr_in6 a = {.sin6_family = AF_INET6, .sin6_port = htons(port)};
    inet_pton(AF_INET6, ip, &a.sin6_addr);
    return a;
}

static int listener(int family, void *address, socklen_t size, int only) {
    int s = socket(family, SOCK_STREAM, 0);
    if (family == AF_INET6 && only >= 0)
        check(setsockopt(s, IPPROTO_IPV6, IPV6_V6ONLY, &only, sizeof only) == 0, "set IPV6_V6ONLY");
    if (bind(s, address, size) || listen(s, 4)) {
        int error = errno;
        close(s);
        errno = error;
        return -1;
    }
    return s;
}

static int port_of(int s) {
    struct sockaddr_in6 a;
    socklen_t size = sizeof a;
    return getsockname(s, (void *)&a, &size) ? -1 : ntohs(a.sin6_port);
}

static int is(struct sockaddr_in6 *a, socklen_t size, const char *ip) {
    char text[64] = "";
    inet_ntop(AF_INET6, &a->sin6_addr, text, sizeof text);
    return size == sizeof *a && a->sin6_family == AF_INET6 && !strcmp(text, ip);
}

static void serve(int server, int family, void *address, socklen_t size, const char *peer_ip) {
    char data[8] = "";
    int client = socket(family, SOCK_STREAM, 0), queue = epoll_create1(0);
    struct epoll_event event = {.events = EPOLLIN | EPOLLET};
    epoll_ctl(queue, EPOLL_CTL_ADD, server, &event);
    check(connect(client, address, size) == 0, "connect");
    struct pollfd p = {server, POLLIN, 0};
    check(poll(&p, 1, 2000) == 1 && p.revents == POLLIN, "poll");
    check(epoll_wait(queue, &event, 1, 2000) == 1, "epoll");
    if (p.revents == POLLIN) {
        struct sockaddr_in6 peer, local;
        socklen_t a = sizeof peer, b = sizeof local;
        int s = accept(server, (void *)&peer, &a);
        check(s >= 0 && is(&peer, a, peer_ip), "address from accept");
        b = sizeof local;
        check(getpeername(s, (void *)&peer, &b) == 0 && is(&peer, b, peer_ip), "getpeername");
        b = sizeof local;
        check(getsockname(s, (void *)&local, &b) == 0 && is(&local, b, peer_ip), "getsockname");
        check(send(client, "ping", 4, 0) == 4 && recv(s, data, 8, 0) == 4 && !memcmp(data, "ping", 4), "receive");
        check(send(s, "pong", 4, 0) == 4 && recv(client, data, 8, 0) == 4 && !memcmp(data, "pong", 4), "reply");
        close(s);
    }
    close(client);
    close(queue);
}

/* What glibc does to sort the addresses of a host. */
static void sorting(void) {
    struct sockaddr_in6 six = v6("::1", 53), name;
    struct sockaddr_in four = v4("127.0.0.1", 53);
    struct sockaddr none = {.sa_family = AF_UNSPEC};
    socklen_t size = sizeof name;
    int s = socket(AF_INET6, SOCK_DGRAM | SOCK_CLOEXEC, 0);
    check(connect(s, (void *)&six, sizeof six) == 0, "UDP to an IPv6 address");
    check(connect(s, &none, sizeof none) == 0, "dissolve an IPv6 datagram connection");
    check(send(s, "x", 1, MSG_NOSIGNAL) == -1, "send without a peer");
    check(connect(s, (void *)&four, sizeof four) == 0, "UDP over IPv6 socket to an IPv4 address");
    check(getsockname(s, (void *)&name, &size) == 0 && is(&name, size, "::ffff:127.0.0.1"),
          "the own address towards an IPv4 address");
    size = sizeof name;
    check(getpeername(s, (void *)&name, &size) == 0 && is(&name, size, "::ffff:127.0.0.1"),
          "the peer of an IPv6 datagram socket");
    check(connect(s, (void *)&six, 16) == -1 && errno == EINVAL, "short IPv6 address");
    close(s);
    int on = 1;
    s = socket(AF_INET6, SOCK_DGRAM, 0);
    setsockopt(s, IPPROTO_IPV6, IPV6_V6ONLY, &on, sizeof on);
    check(connect(s, (void *)&four, sizeof four) == -1 && errno == EAFNOSUPPORT, "IPv4 with IPV6_V6ONLY");
    close(s);
    s = socket(AF_INET, SOCK_DGRAM, 0);
    check(connect(s, (void *)&four, sizeof four) == 0 && connect(s, &none, sizeof none) == 0,
          "dissolve an IPv4 datagram connection");
    check(connect(s, (void *)&six, sizeof six) == -1 && errno == EAFNOSUPPORT, "IPv6 address on an IPv4 socket");
    close(s);
}

int main(void) {
    sorting();
    struct sockaddr_in6 any = v6("::", 0);
    int value = -1;
    socklen_t size = sizeof value;
    int server = listener(AF_INET6, &any, sizeof any, 0), port = port_of(server);
    check(server >= 0 && getsockopt(server, IPPROTO_IPV6, IPV6_V6ONLY, &value, &size) == 0 && value == 0, "default");
    value = 1;
    check(setsockopt(server, IPPROTO_IPV6, IPV6_V6ONLY, &value, sizeof value) == -1 && errno == EINVAL,
          "fixed after bind");
    struct sockaddr_in four = v4("127.0.0.1", port);
    struct sockaddr_in6 six = v6("::1", port), mapped = v6("::ffff:127.0.0.1", port);
    serve(server, AF_INET, &four, sizeof four, "::ffff:127.0.0.1");
    serve(server, AF_INET6, &six, sizeof six, "::1");
    serve(server, AF_INET6, &mapped, sizeof mapped, "::ffff:127.0.0.1");
    struct sockaddr_in any4 = v4("0.0.0.0", port);
    check(listener(AF_INET, &any4, sizeof any4, -1) == -1 && errno == EADDRINUSE, "IPv4 port is taken");
    close(server);

    /* Servers with one socket for each protocol. */
    server = listener(AF_INET6, &any, sizeof any, 1);
    port = port_of(server);
    four = v4("127.0.0.1", port), six = v6("::1", port), mapped = v6("::ffff:127.0.0.1", port), any4 = v4("0.0.0.0", port);
    int client = socket(AF_INET, SOCK_STREAM, 0);
    check(connect(client, (void *)&four, sizeof four) == -1 && errno == ECONNREFUSED, "IPv6 only");
    close(client);
    int other = listener(AF_INET, &any4, sizeof any4, -1);
    check(other >= 0, "IPv4 socket on the same port");
    serve(server, AF_INET6, &six, sizeof six, "::1");
    client = socket(AF_INET, SOCK_STREAM, 0);
    check(connect(client, (void *)&four, sizeof four) == 0, "connect to the IPv4 socket");
    int s = accept(other, 0, 0);
    check(s >= 0, "accept on the IPv4 socket");
    close(s), close(client), close(other), close(server);

    /* A socket bound to the IPv4 address in IPv6 form. */
    mapped = v6("::ffff:127.0.0.1", 0);
    server = listener(AF_INET6, &mapped, sizeof mapped, 0);
    four = v4("127.0.0.1", port_of(server));
    check(server >= 0, "bind to a mapped address");
    serve(server, AF_INET, &four, sizeof four, "::ffff:127.0.0.1");
    close(server);

    int in = socket(AF_INET, SOCK_DGRAM, 0), out = socket(AF_INET6, SOCK_DGRAM, 0);
    four = v4("127.0.0.1", 0);
    check(bind(in, (void *)&four, sizeof four) == 0, "UDP bind");
    mapped = v6("::ffff:127.0.0.1", port_of(in));
    char data[8];
    struct pollfd p = {in, POLLIN, 0};
    check(sendto(out, "data", 4, 0, (void *)&mapped, sizeof mapped) == 4 && poll(&p, 1, 2000) == 1
          && recv(in, data, 8, 0) == 4, "UDP to a mapped address");
    if (!failures) puts("linux_dual_stack: PASS");
    return failures != 0;
}
