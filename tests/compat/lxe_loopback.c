/* A local service that is bound but not listening must refuse promptly.
 * Use the same socket as a positive control after listen(). */
#include <arpa/inet.h>
#include <errno.h>
#include <poll.h>
#include <stdio.h>
#include <sys/socket.h>
#include <unistd.h>

#define CHECK(expr) do { if (!(expr)) { perror(#expr); return 1; } } while (0)

int main(void) {
    struct sockaddr_in local = {
        .sin_family = AF_INET, .sin_addr.s_addr = htonl(INADDR_LOOPBACK),
        .sin_port = htons(43832)
    };
    struct sockaddr *addr = (struct sockaddr *)&local;
    int service = socket(AF_INET, SOCK_STREAM, 0);
    CHECK(service >= 0);
    CHECK(bind(service, addr, sizeof(local)) == 0);

    int client = socket(AF_INET, SOCK_STREAM | SOCK_NONBLOCK, 0);
    CHECK(client >= 0);
    CHECK(connect(client, addr, sizeof(local)) == -1);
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
    CHECK(listen(service, 1) == 0);
    client = socket(AF_INET, SOCK_STREAM, 0);
    CHECK(client >= 0 && connect(client, addr, sizeof(local)) == 0);
    int accepted = accept(service, NULL, NULL);
    CHECK(accepted >= 0);
    close(accepted);
    close(client);
    close(service);
    puts("LXE_LOOPBACK_REFUSAL_OK");
    return 0;
}
