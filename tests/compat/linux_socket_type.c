/* SO_TYPE names the kind of every socket. Python starts TLS only on a stream.
 *   lxe run /opt/linux_socket_type
 */
#include <linux/netlink.h>
#include <netinet/in.h>
#include <stdio.h>
#include <sys/socket.h>
#include <unistd.h>

static int failures;

static void check(int fd, int expected, const char *what) {
    int type = -1;
    socklen_t len = sizeof(type);
    if (fd < 0 || getsockopt(fd, SOL_SOCKET, SO_TYPE, &type, &len) || type != expected || len != sizeof(type)) {
        failures++;
        printf("linux_socket_type: FAILED %s: %d, expected %d\n", what, type, expected);
    }
}

int main(void) {
    struct sockaddr_in addr = {.sin_family = AF_INET, .sin_addr.s_addr = htonl(INADDR_LOOPBACK)};
    socklen_t len = sizeof(addr);
    int pair[2] = {-1, -1};

    check(socket(AF_INET, SOCK_STREAM | SOCK_CLOEXEC | SOCK_NONBLOCK, 0), SOCK_STREAM, "TCP with flags");
    check(socket(AF_INET6, SOCK_STREAM, 0), SOCK_STREAM, "TCP over IPv6");
    check(socket(AF_INET, SOCK_DGRAM, 0), SOCK_DGRAM, "UDP");
    check(socket(AF_INET6, SOCK_DGRAM, 0), SOCK_DGRAM, "UDP over IPv6");
    check(socket(AF_NETLINK, SOCK_RAW | SOCK_CLOEXEC, NETLINK_ROUTE), SOCK_RAW, "netlink, raw");
    check(socket(AF_NETLINK, SOCK_DGRAM, NETLINK_ROUTE), SOCK_DGRAM, "netlink, datagrams");
    socketpair(AF_UNIX, SOCK_STREAM, 0, pair);
    check(pair[0], SOCK_STREAM, "Unix stream");
    socketpair(AF_UNIX, SOCK_SEQPACKET, 0, pair);
    check(pair[1], SOCK_SEQPACKET, "Unix packets");
    check(socket(AF_UNIX, SOCK_DGRAM, 0), SOCK_DGRAM, "Unix datagrams");

    int server = socket(AF_INET, SOCK_STREAM, 0), client = socket(AF_INET, SOCK_STREAM, 0);
    if (bind(server, (void *)&addr, len) || listen(server, 1) || getsockname(server, (void *)&addr, &len)
        || connect(client, (void *)&addr, len)) {
        perror("linux_socket_type: connect");
        return 1;
    }
    check(client, SOCK_STREAM, "connected");
    check(accept(server, 0, 0), SOCK_STREAM, "accepted");
    if (!failures)
        puts("linux_socket_type: PASS");
    return failures != 0;
}
