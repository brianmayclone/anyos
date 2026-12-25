/* SO_REUSEADDR of TCP sockets is stored and used. gRPC reads it back and does
 * not start a server otherwise.
 *   lxe run /opt/linux_reuse_address
 */
#include <arpa/inet.h>
#include <errno.h>
#include <netinet/in.h>
#include <stdio.h>
#include <sys/socket.h>
#include <unistd.h>

static int failures;

static void check(int ok, const char *what) {
    if (!ok) {
        failures++;
        printf("linux_reuse_address: FAILED %s (errno %d)\n", what, errno);
    }
}

static int reuse(int fd) {
    int value = -1;
    socklen_t len = sizeof(value);
    return getsockopt(fd, SOL_SOCKET, SO_REUSEADDR, &value, &len) == 0 ? value : -1;
}

static int open_socket(int family, int shared) {
    int fd = socket(family, SOCK_STREAM, 0), one = 1;
    check(reuse(fd) == 0, "off by default");
    if (shared) {
        check(setsockopt(fd, SOL_SOCKET, SO_REUSEADDR, &one, sizeof(one)) == 0, "set");
        check(reuse(fd) == 1, "read back");
    }
    return fd;
}

int main(void) {
    struct sockaddr_in addr = {.sin_family = AF_INET, .sin_addr.s_addr = htonl(INADDR_LOOPBACK)};
    socklen_t len = sizeof(addr);
    int first = open_socket(AF_INET, 1);
    check(bind(first, (void *)&addr, len) == 0, "bind");
    check(getsockname(first, (void *)&addr, &len) == 0 && addr.sin_port, "port");

    int second = open_socket(AF_INET, 1), plain = open_socket(AF_INET, 0);
    check(bind(plain, (void *)&addr, len) == -1 && errno == EADDRINUSE, "bind without the option");
    check(bind(second, (void *)&addr, len) == 0, "bind to a port nobody listens on");
    check(listen(first, 4) == 0, "listen");
    check(listen(second, 4) == -1 && errno == EADDRINUSE, "second listener");
    int third = open_socket(AF_INET, 1);
    check(bind(third, (void *)&addr, len) == -1 && errno == EADDRINUSE, "bind to a listening port");

    /* A server restarts on its port although a connection was open. */
    int client = socket(AF_INET, SOCK_STREAM, 0);
    check(connect(client, (void *)&addr, len) == 0, "connect");
    int server = accept(first, 0, 0);
    check(server >= 0, "accept");
    close(first);
    close(second);
    close(server);
    check(bind(third, (void *)&addr, len) == 0 && listen(third, 4) == 0, "restart");
    close(client);

    int v6 = open_socket(AF_INET6, 1), zero = 0;
    check(setsockopt(v6, SOL_SOCKET, SO_REUSEADDR, &zero, sizeof(zero)) == 0 && reuse(v6) == 0, "switch off");
    int local = socket(AF_UNIX, SOCK_STREAM, 0), one = 1;
    check(setsockopt(local, SOL_SOCKET, SO_REUSEADDR, &one, sizeof(one)) == 0, "Unix socket");
    if (!failures) puts("linux_reuse_address: PASS");
    return failures != 0;
}
