/* A server that answers with one byte and closes at once. The connection can
 * be over before connect() looks at it; connect() must succeed all the same,
 * and the byte must arrive.
 *   lxe run /opt/linux_connect_closed
 */
#include <arpa/inet.h>
#include <errno.h>
#include <pthread.h>
#include <stdio.h>
#include <stdlib.h>
#include <sys/socket.h>
#include <unistd.h>

#define CHECK(x) do { if (!(x)) { printf("linux_connect_closed: FAILED line %d: %s (errno %d)\n", \
    __LINE__, #x, errno); exit(1); } } while (0)
#define ROUNDS 300

static int listener, round_now;

static void *serve(void *unused) {
    for (int i = 0; i < ROUNDS; i++) {
        int c = accept(listener, NULL, NULL);
        CHECK(c >= 0);
        CHECK(write(c, "x", 1) == 1);
        close(c);
    }
    return unused;
}

/* connect() has no limit of its own, so the test needs one. */
static void *limit(void *unused) {
    sleep(60);
    printf("linux_connect_closed: FAILED, connection %d stands still\n", __atomic_load_n(&round_now, __ATOMIC_SEQ_CST));
    exit(1);
    return unused;
}

int main(void) {
    setvbuf(stdout, NULL, _IONBF, 0);
    struct sockaddr_in name = {.sin_family = AF_INET, .sin_addr.s_addr = htonl(INADDR_LOOPBACK)};
    socklen_t size = sizeof(name);
    listener = socket(AF_INET, SOCK_STREAM, 0);
    CHECK(listener >= 0);
    CHECK(bind(listener, (struct sockaddr *)&name, size) == 0);
    CHECK(listen(listener, 64) == 0);
    CHECK(getsockname(listener, (struct sockaddr *)&name, &size) == 0);
    pthread_t server, watch;
    CHECK(pthread_create(&server, NULL, serve, NULL) == 0);
    CHECK(pthread_create(&watch, NULL, limit, NULL) == 0);
    for (int i = 0; i < ROUNDS; i++) {
        char byte[8];
        __atomic_store_n(&round_now, i + 1, __ATOMIC_SEQ_CST);
        int c = socket(AF_INET, SOCK_STREAM, 0);
        CHECK(c >= 0);
        CHECK(connect(c, (struct sockaddr *)&name, sizeof(name)) == 0);
        CHECK(read(c, byte, sizeof(byte)) == 1 && byte[0] == 'x');
        CHECK(read(c, byte, sizeof(byte)) == 0);
        close(c);
    }
    pthread_join(server, NULL);
    puts("linux_connect_closed: PASS");
    return 0;
}
