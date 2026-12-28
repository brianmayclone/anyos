/* Blocking sockets wait as long as it takes, unless the program sets a limit.
 *   lxe run /opt/linux_blocking_socket
 */
#define _GNU_SOURCE
#include <arpa/inet.h>
#include <errno.h>
#include <fcntl.h>
#include <poll.h>
#include <pthread.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/epoll.h>
#include <sys/socket.h>
#include <sys/time.h>
#include <time.h>
#include <unistd.h>

static int failures;
static volatile sig_atomic_t caught;

static void check(int ok, const char *name, const char *what) {
    if (!ok) {
        failures++;
        printf("linux_blocking_socket: FAILED %s: %s (errno %d)\n", name, what, errno);
    }
}

static long ms(void) {
    struct timespec t;
    clock_gettime(CLOCK_MONOTONIC, &t);
    return t.tv_sec * 1000 + t.tv_nsec / 1000000;
}

static void note(int sig) { (void)sig; caught++; }

struct job { int fd; long delay; const char *data; pthread_t signal; };

static void *later(void *arg) {
    struct job *job = arg;
    if (job->signal) {
        usleep(200000);
        pthread_kill(job->signal, SIGUSR1);
    }
    usleep(job->delay * 1000);
    if (job->data) check(send(job->fd, job->data, strlen(job->data), 0) == (ssize_t)strlen(job->data), "helper", "send");
    return 0;
}

static void limits(const char *name, int fd) {
    struct timeval limit = {0, 300000}, got = {9, 9};
    socklen_t size = sizeof got;
    char byte;
    check(setsockopt(fd, SOL_SOCKET, SO_RCVTIMEO, &limit, sizeof limit) == 0
          && getsockopt(fd, SOL_SOCKET, SO_RCVTIMEO, &got, &size) == 0 && size == sizeof got
          && got.tv_sec == 0 && got.tv_usec == 300000, name, "time limit reads back");
    long start = ms();
    check(recv(fd, &byte, 1, 0) == -1 && errno == EAGAIN, name, "time limit");
    long took = ms() - start;
    check(took >= 290 && took < 1500, name, "length of the time limit");
    limit.tv_usec = 1000000;
    check(setsockopt(fd, SOL_SOCKET, SO_RCVTIMEO, &limit, sizeof limit) == -1 && errno == EDOM, name, "invalid limit");
    limit.tv_usec = 0;
    check(setsockopt(fd, SOL_SOCKET, SO_RCVTIMEO, &limit, sizeof limit) == 0, name, "no limit");
}

static void receive(const char *name, int fd, int peer, int peek) {
    char data[16] = {0};
    pthread_t thread;
    struct job slow = {peer, 4000, "late", 0};
    limits(name, fd);
    long start = ms();
    pthread_create(&thread, 0, later, &slow);
    check(recv(fd, data, sizeof data, 0) == 4 && !memcmp(data, "late", 4), name, "data after four seconds");
    check(ms() - start >= 3900, name, "waiting time");
    pthread_join(thread, 0);

    if (peek) {
        struct sigaction sa = {.sa_handler = note};
        sigaction(SIGUSR1, &sa, 0);
        struct job signal = {peer, 0, 0, pthread_self()};
        caught = 0;
        pthread_create(&thread, 0, later, &signal);
        check(recv(fd, data, sizeof data, 0) == -1 && errno == EINTR && caught == 1, name, "signal");
        pthread_join(thread, 0);
        sa.sa_flags = SA_RESTART;
        sigaction(SIGUSR1, &sa, 0);
        signal.delay = 300, signal.data = "more", caught = 0;
        pthread_create(&thread, 0, later, &signal);
        check(recv(fd, data, sizeof data, 0) == 4 && caught == 1, name, "restart after a signal");
        pthread_join(thread, 0);

        check(send(peer, "peek", 4, 0) == 4 && recv(fd, data, 2, MSG_PEEK) == 2 && recv(fd, data, 16, MSG_PEEK) == 4
              && recv(fd, data, 16, 0) == 4 && !memcmp(data, "peek", 4), name, "MSG_PEEK");
        check(recv(fd, data, 16, MSG_DONTWAIT) == -1 && errno == EAGAIN, name, "MSG_DONTWAIT");
    }
}

enum { MANY = 8 << 20 };

static void *drain(void *arg) {
    static char data[65536];
    long got = 0;
    ssize_t n;
    usleep(500000);
    while (got < MANY && (n = recv(*(int *)arg, data, sizeof data, 0)) > 0) got += n;
    return (void *)got;
}

static void stream(int fd, int peer) {
    char data[16];
    pthread_t thread;
    struct job rest = {peer, 300, "5678", 0};
    check(send(peer, "1234", 4, 0) == 4, "TCP", "first half");
    pthread_create(&thread, 0, later, &rest);
    check(recv(fd, data, 8, MSG_WAITALL) == 8 && !memcmp(data, "12345678", 8), "TCP", "MSG_WAITALL");
    pthread_join(thread, 0);

    void *got;
    char *many = calloc(1, MANY);
    pthread_create(&thread, 0, drain, &peer);
    check(send(fd, many, MANY, 0) == MANY, "TCP", "one call sends everything");
    pthread_join(thread, &got);
    check((long)got == MANY, "TCP", "all bytes arrive");

    struct timeval limit = {0, 300000};
    setsockopt(fd, SOL_SOCKET, SO_SNDTIMEO, &limit, sizeof limit);
    long start = ms();
    ssize_t n = 1;
    for (int i = 0; i < 64 && n > 0; i++) n = send(fd, many, MANY, 0);
    check(n == -1 && errno == EAGAIN && ms() - start >= 290 && ms() - start < 5000, "TCP", "time limit for sending");
    free(many);
}

/* Without poll(), a program repeats connect() until it reports the result. */
static void repeat_connect(void) {
    struct sockaddr_in address = {.sin_family = AF_INET, .sin_addr.s_addr = htonl(INADDR_LOOPBACK)};
    socklen_t size = sizeof address;
    int server = socket(AF_INET, SOCK_STREAM, 0);
    check(bind(server, (void *)&address, size) == 0 && getsockname(server, (void *)&address, &size) == 0,
          "connect", "server");
    for (int listening = 0; listening < 2; listening++) {
        if (listening) check(listen(server, 1) == 0, "connect", "listen");
        int client = socket(AF_INET, SOCK_STREAM | SOCK_NONBLOCK, 0), result;
        long start = ms();
        while ((result = connect(client, (void *)&address, size)) == -1
               && (errno == EINPROGRESS || errno == EALREADY) && ms() - start < 3000) usleep(20000);
        if (listening) {
            check(result == 0, "connect", "repeated call reports success");
            check(connect(client, (void *)&address, size) == -1 && errno == EISCONN, "connect", "already connected");
        } else check(result == -1 && errno == ECONNREFUSED, "connect", "repeated call reports the error");
        close(client);
    }
    close(server);
}

/* Sending does not need poll() or a second connect() to learn the result. */
static void send_while_connecting(void) {
    for (int listening = 0; listening < 2; listening++) {
        struct sockaddr_in address = { .sin_family = AF_INET, .sin_addr.s_addr = htonl(INADDR_LOOPBACK) };
        socklen_t size = sizeof address;
        int server = socket(AF_INET, SOCK_STREAM, 0), client = socket(AF_INET, SOCK_STREAM | SOCK_NONBLOCK, 0);
        check(bind(server, (void *)&address, size) == 0 && getsockname(server, (void *)&address, &size) == 0,
              "early send", "address");
        if (listening) check(listen(server, 1) == 0, "early send", "listen");
        check(send(client, "x", 1, MSG_NOSIGNAL) == -1 && errno == EPIPE, "early send", "without a connection");
        char byte;
        check(recv(client, &byte, 1, 0) == -1 && errno == ENOTCONN, "early receive", "without a connection");
        struct pollfd wait = { client, POLLIN | POLLOUT, 0 };
        check(poll(&wait, 1, 0) == 1 && wait.revents == (POLLOUT | POLLHUP), "poll", "without a connection");
        int result = connect(client, (void *)&address, size);
        check(result == 0 || errno == EINPROGRESS || (!listening && errno == ECONNREFUSED), "early send", "connect");
        int told = result && errno == ECONNREFUSED;
        fcntl(client, F_SETFL, 0);
        if (listening) {
            char data[4];
            check(send(client, "abc", 3, 0) == 3, "early send", "send waits for the connection");
            int peer = accept(server, 0, 0);
            check(recv(peer, data, 3, MSG_WAITALL) == 3 && !memcmp(data, "abc", 3), "early send", "the data arrives");
            close(peer);
        } else {
            if (!told) check(send(client, "x", 1, MSG_NOSIGNAL) == -1 && errno == ECONNREFUSED, "early send", "reason");
            check(send(client, "x", 1, MSG_NOSIGNAL) == -1 && errno == EPIPE, "early send", "reason only once");
            signal(SIGPIPE, SIG_IGN);
            check(write(client, "x", 1) == -1 && errno == EPIPE, "early send", "write");
            check(recv(client, &byte, 1, 0) == 0, "failed connection", "nothing to receive");
            wait = (struct pollfd){ client, POLLIN | POLLOUT, 0 };
            check(poll(&wait, 1, 0) == 1 && wait.revents == (POLLIN | POLLOUT | POLLHUP), "poll", "after a failed connection");
            check(listen(server, 1) == 0, "failed connection", "listen");
            // Linux may first say that the old attempt was given up.
            result = connect(client, (void *)&address, size);
            if (result && errno == ECONNABORTED) result = connect(client, (void *)&address, size);
            check(result == 0 && send(client, "x", 1, 0) == 1, "failed connection", "second attempt");
        }
        close(client);
        close(server);
    }
}

/* A packet goes completely or not at all. When poll and epoll tell that there
 * is room, the largest one has to go, or a program would run in circles. */
static void packets(void) {
    static char bytes[16000];
    int pair[2], sent = 0, rounds = 0;
    check(socketpair(AF_UNIX, SOCK_SEQPACKET | SOCK_NONBLOCK, 0, pair) == 0, "packets", "socketpair");
    int queue = epoll_create1(0);
    struct epoll_event event = {.events = EPOLLOUT};
    epoll_ctl(queue, EPOLL_CTL_ADD, pair[0], &event);
    while (send(pair[0], bytes, 900, 0) == 900) sent++;
    check(errno == EAGAIN && sent >= 32, "packets", "many small ones wait");
    struct pollfd out = {pair[0], POLLOUT, 0};
    check(poll(&out, 1, 0) == 0 && epoll_wait(queue, &event, 1, 0) == 0, "packets", "no room in a full queue");
    while (poll(&out, 1, 0) == 0 && recv(pair[1], bytes, sizeof bytes, 0) == 900) rounds++;
    check(rounds > 0 && epoll_wait(queue, &event, 1, 0) == 1, "packets", "room after reading");
    check(send(pair[0], bytes, sizeof bytes, 0) == sizeof bytes, "packets", "a large one goes when there is room");
    close(queue); close(pair[0]); close(pair[1]);
}

/* Packets without data take no bytes, but there is a limit for them as well. */
static void empty_packets(void) {
    char byte;
    int pair[2], sent = 0, taken = 0;
    check(socketpair(AF_UNIX, SOCK_SEQPACKET | SOCK_NONBLOCK, 0, pair) == 0, "empty packets", "socketpair");
    while (sent < 100000 && send(pair[0], "", 0, 0) == 0) sent++;
    check(errno == EAGAIN && sent >= 32 && sent < 100000, "empty packets", "the queue has an end");
    struct pollfd out = {pair[0], POLLOUT, 0};
    check(poll(&out, 1, 0) == 0, "empty packets", "no room in a full queue");
    // Linux tells of room only when a good part is free.
    while (taken < sent && poll(&out, 1, 0) == 0 && recv(pair[1], &byte, 1, 0) == 0) taken++;
    check(taken > 0 && poll(&out, 1, 0) == 1 && send(pair[0], "", 0, 0) == 0, "empty packets", "room after reading");
    close(pair[0]); close(pair[1]);
}

static void *send_large(void *arg) {
    static char large[16000];
    memset(large, 'L', sizeof large);
    return (void *)send(*(int *)arg, large, sizeof large, 0);
}

/* The sender of a large packet sleeps while small ones are taken one by one. */
static void waiting_sender(void) {
    static char bytes[16000];
    int pair[2], small = 0, got = 0, in_order = 1;
    check(socketpair(AF_UNIX, SOCK_SEQPACKET, 0, pair) == 0, "waiting sender", "socketpair");
    for (; small < 100000; small++) {
        memcpy(bytes, &small, sizeof small);
        if (send(pair[0], bytes, 900, MSG_DONTWAIT) != 900) break;
    }
    check(errno == EAGAIN, "waiting sender", "full queue");
    pthread_t thread;
    void *result = 0;
    pthread_create(&thread, 0, send_large, &pair[0]);
    usleep(200000);
    struct timeval limit = {5, 0};
    setsockopt(pair[1], SOL_SOCKET, SO_RCVTIMEO, &limit, sizeof limit);
    ssize_t n;
    while ((n = recv(pair[1], bytes, sizeof bytes, 0)) == 900) {
        int number;
        memcpy(&number, bytes, sizeof number);
        in_order &= number == got++;
        if (got % 8 == 0) usleep(1000);
    }
    check(got == small && in_order, "waiting sender", "all small packets arrive in order");
    check(n == sizeof bytes && bytes[0] == 'L' && bytes[sizeof bytes - 1] == 'L', "waiting sender", "the large packet arrives whole");
    if (n != sizeof bytes) shutdown(pair[0], SHUT_RDWR);
    pthread_join(thread, &result);
    check((long)result == sizeof bytes, "waiting sender", "the sender wakes up");
    close(pair[0]); close(pair[1]);
}

struct letter { int socket, flags, file; size_t size; long result; int error; volatile int done; };

/* Sends a packet with an open file, with data or without. */
static void *send_file(void *arg) {
    struct letter *l = arg;
    char data[900] = {0};
    union { struct cmsghdr head; char bytes[CMSG_SPACE(sizeof(int))]; } control = {0};
    struct iovec part = {data, l->size};
    struct msghdr message = {.msg_iov = &part, .msg_iovlen = 1, .msg_control = &control, .msg_controllen = sizeof control};
    control.head = (struct cmsghdr){.cmsg_len = CMSG_LEN(sizeof(int)), .cmsg_level = SOL_SOCKET, .cmsg_type = SCM_RIGHTS};
    memcpy(CMSG_DATA(&control.head), &l->file, sizeof(int));
    l->result = sendmsg(l->socket, &message, l->flags);
    l->error = errno;
    l->done = 1;
    return 0;
}

/* A sender waits for room in a full queue, and its packet arrives once, with
 * its file. One that must not wait is told so, and nothing of it arrives. */
static void full_queue(const char *name, size_t size) {
    static char bytes[16000];
    int pair[2], ends[2], full = 0, plain = 0, files = 0, last = -1, file = -1;
    check(socketpair(AF_UNIX, SOCK_SEQPACKET, 0, pair) == 0 && pipe(ends) == 0, name, "creation");
    while (full < 100000 && send(pair[0], bytes, size, MSG_DONTWAIT) == (ssize_t)size) full++;
    check(full < 100000 && errno == EAGAIN, name, "full queue");
    struct letter hasty = {pair[0], MSG_DONTWAIT, ends[1], size, 0, 0, 0}, patient = {pair[0], 0, ends[1], size, 0, 0, 0};
    send_file(&hasty);
    check(hasty.result == -1 && hasty.error == EAGAIN, name, "no room for a file");
    pthread_t thread;
    pthread_create(&thread, 0, send_file, &patient);
    usleep(300000);
    check(!patient.done, name, "the sender waits");
    struct timeval limit = {2, 0};
    setsockopt(pair[1], SOL_SOCKET, SO_RCVTIMEO, &limit, sizeof limit);
    for (int i = 0; i <= full; i++) {
        union { struct cmsghdr head; char bytes[CMSG_SPACE(4 * sizeof(int))]; } control;
        struct iovec part = {bytes, sizeof bytes};
        struct msghdr message = {.msg_iov = &part, .msg_iovlen = 1, .msg_control = &control, .msg_controllen = sizeof control};
        ssize_t n = recvmsg(pair[1], &message, 0);
        if (n < 0) break;
        struct cmsghdr *c = CMSG_FIRSTHDR(&message);
        if (!c) { plain += n == (ssize_t)size; continue; }
        files += (c->cmsg_len - CMSG_LEN(0)) / sizeof(int);
        memcpy(&file, CMSG_DATA(c), sizeof file);
        last = n == (ssize_t)size ? i : -1;
    }
    pthread_join(thread, 0);
    check(patient.result == (long)size, name, "the sender wakes up");
    check(plain == full && files == 1 && last == full, name, "every packet once, the one with the file last");
    check(recv(pair[1], bytes, sizeof bytes, MSG_DONTWAIT) == -1 && errno == EAGAIN, name, "nothing more arrives");
    close(ends[1]);
    char byte = 0;
    check(write(file, "x", 1) == 1 && read(ends[0], &byte, 1) == 1 && byte == 'x', name, "the file can be used");
    close(file);
    check(read(ends[0], &byte, 1) == 0, name, "no second copy of the file is left");
    close(ends[0]); close(pair[0]); close(pair[1]);
}

int main(void) {
    repeat_connect();
    packets();
    empty_packets();
    waiting_sender();
    full_queue("full of empty packets", 0);
    full_queue("full of data", 900);
    send_while_connecting();
    struct sockaddr_in address = {.sin_family = AF_INET, .sin_addr.s_addr = htonl(INADDR_LOOPBACK)};
    socklen_t size = sizeof address;
    int server = socket(AF_INET, SOCK_STREAM, 0), client = socket(AF_INET, SOCK_STREAM, 0), pair[2];
    check(bind(server, (void *)&address, size) == 0 && listen(server, 1) == 0
          && getsockname(server, (void *)&address, &size) == 0, "TCP", "listen");
    struct timeval limit = {0, 300000}, none = {0, 0};
    setsockopt(server, SOL_SOCKET, SO_RCVTIMEO, &limit, sizeof limit);
    check(accept(server, 0, 0) == -1 && errno == EAGAIN, "TCP", "time limit for accept");
    setsockopt(server, SOL_SOCKET, SO_RCVTIMEO, &none, sizeof none);
    check(connect(client, (void *)&address, size) == 0, "TCP", "connect");
    int peer = accept(server, 0, 0);
    check(peer >= 0, "TCP", "accept");
    setsockopt(peer, SOL_SOCKET, SO_RCVTIMEO, &none, sizeof none);
    receive("TCP", client, peer, 1);
    stream(client, peer);

    int a = socket(AF_INET, SOCK_DGRAM, 0), b = socket(AF_INET, SOCK_DGRAM, 0);
    address.sin_port = 0;
    check(bind(a, (void *)&address, size) == 0 && getsockname(a, (void *)&address, &size) == 0
          && connect(b, (void *)&address, size) == 0, "UDP", "connection");
    receive("UDP", a, b, 1);
    check(socketpair(AF_UNIX, SOCK_STREAM, 0, pair) == 0, "socket pair", "creation");
    receive("socket pair", pair[0], pair[1], 0);
    if (!failures) puts("linux_blocking_socket: PASS");
    return failures != 0;
}
