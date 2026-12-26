/* A local service that is bound but not listening must refuse promptly.
 * Use the same socket as a positive control after listen(). */
#include <arpa/inet.h>
#include <errno.h>
#include <poll.h>
#include <stdio.h>
#include <string.h>
#include <sys/socket.h>
#include <unistd.h>

#define CHECK(expr) do { if (!(expr)) { perror(#expr); return 1; } } while (0)

static int verify(int family, struct sockaddr *addr, socklen_t size) {
    int service = socket(family, SOCK_STREAM, 0);
    CHECK(service >= 0);
    CHECK(bind(service, addr, size) == 0);

    for (int attempt = 0; attempt < 64; ++attempt) {
        int client = socket(family, SOCK_STREAM | SOCK_NONBLOCK, 0);
        CHECK(client >= 0);
        CHECK(connect(client, addr, size) == -1);
        if (errno == EINPROGRESS) {
            struct pollfd fd = { .fd = client, .events = POLLOUT };
            CHECK(poll(&fd, 1, 1500) == 1);
            int error = 0;
            socklen_t len = sizeof(error);
            CHECK(getsockopt(client, SOL_SOCKET, SO_ERROR, &error, &len) == 0);
            CHECK(error == ECONNREFUSED);
        } else {
            CHECK(errno == ECONNREFUSED);
        }
        close(client);
    }
    CHECK(listen(service, 1) == 0);
    int client = socket(family, SOCK_STREAM, 0);
    CHECK(client >= 0 && connect(client, addr, size) == 0);
    int accepted = accept(service, NULL, NULL);
    CHECK(accepted >= 0);
    char text[3] = "";
    CHECK(write(accepted, "ok", 2) == 2 && read(client, text, 2) == 2 && !strcmp(text, "ok"));
    close(accepted);
    close(client);
    close(service);
    return 0;
}

int main(void) {
    struct sockaddr_in local = {
        .sin_family = AF_INET, .sin_addr.s_addr = htonl(INADDR_LOOPBACK),
        .sin_port = htons(43832)
    };
    struct sockaddr_in6 local6 = {
        .sin6_family = AF_INET6, .sin6_addr = IN6ADDR_LOOPBACK_INIT,
        .sin6_port = htons(43833)
    };
    /* Debian gives the computer's own name this address. */
    struct sockaddr_in named = local;
    named.sin_addr.s_addr = htonl(0x7f000101);
    named.sin_port = htons(43834);
    if (verify(AF_INET, (struct sockaddr *)&named, sizeof(named)) ||
        verify(AF_INET, (struct sockaddr *)&local, sizeof(local)) ||
        verify(AF_INET6, (struct sockaddr *)&local6, sizeof(local6)))
        return 1;
    puts("LXE_LOOPBACK_REFUSAL_OK");
    return 0;
}
