// SPDX-License-Identifier: MIT
// Threads that wait for sockets, inotify, signalfd or netlink sleep until
// something happens. Whenever the change comes, before, during or after the
// thread falls asleep, it has to arrive well before the safety net of 100 ms.
// linux_net_wakeups [ROUNDS]: check, also on Linux.
// linux_net_wakeups bind ROUNDS: only sockets that get their address during poll.
// linux_net_wakeups idle SECONDS: wait for all of them while nothing happens.
#define _GNU_SOURCE
#include <arpa/inet.h>
#include <errno.h>
#include <fcntl.h>
#include <linux/netlink.h>
#include <linux/rtnetlink.h>
#include <netinet/in.h>
#include <netinet/tcp.h>
#include <poll.h>
#include <pthread.h>
#include <sched.h>
#include <signal.h>
#include <stdatomic.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/epoll.h>
#include <sys/inotify.h>
#include <sys/signalfd.h>
#include <sys/socket.h>
#include <time.h>
#include <unistd.h>

#define CHECK(x) do { if (!(x)) { fprintf(stderr, "failed: %s at %d (errno %d)\n", #x, __LINE__, errno); exit(1); } } while (0)
#define LATE 45.0 // milliseconds, half of the safety net

static double now(void) {
    struct timespec t;
    clock_gettime(CLOCK_MONOTONIC, &t);
    return t.tv_sec * 1e3 + t.tv_nsec / 1e6;
}

static void pause_us(long us) {
    struct timespec t = { us / 1000000, us % 1000000 * 1000 };
    while (nanosleep(&t, &t) && errno == EINTR) {}
}

static struct sockaddr_in local(int fd) {
    struct sockaddr_in a = {0};
    socklen_t n = sizeof a;
    CHECK(!getsockname(fd, (void *)&a, &n));
    a.sin_addr.s_addr = htonl(INADDR_LOOPBACK);
    return a;
}

static int bound(int type) {
    struct sockaddr_in a = { .sin_family = AF_INET, .sin_addr.s_addr = htonl(INADDR_LOOPBACK) };
    int fd = socket(AF_INET, type, 0);
    CHECK(fd >= 0 && !bind(fd, (void *)&a, sizeof a));
    if (type == SOCK_STREAM) CHECK(!listen(fd, 64));
    return fd;
}

static int listener, client, server, udp, sender, watch, sigfd, late_bound;
static char file[64];
static pthread_t waiter;

static int dial(void) {
    struct sockaddr_in a = local(listener);
    int fd = socket(AF_INET, SOCK_STREAM, 0), one = 1;
    CHECK(fd >= 0 && !connect(fd, (void *)&a, sizeof a));
    CHECK(!setsockopt(fd, IPPROTO_TCP, TCP_NODELAY, &one, sizeof one));
    return fd;
}

// Each source: how to change it, and how to take the change back.
static int dialled;
static void tcp_send(void) { CHECK(write(client, "x", 1) == 1); }
static void tcp_take(void) { char c; CHECK(read(server, &c, 1) == 1); }
static void accept_send(void) { dialled = dial(); }
static void accept_take(void) {
    int fd = accept(listener, 0, 0);
    CHECK(fd >= 0);
    close(fd);
}
static void udp_send(void) { CHECK(write(sender, "x", 1) == 1); }
static void udp_take(void) { char c; CHECK(read(udp, &c, 1) == 1); }
static void file_send(void) {
    int fd = open(file, O_WRONLY | O_APPEND);
    CHECK(fd >= 0 && write(fd, "x", 1) == 1);
    close(fd);
}
static void file_take(void) {
    char events[4096];
    pause_us(2000);
    CHECK(read(watch, events, sizeof events) > 0);
}
static void signal_send(void) { CHECK(!pthread_kill(waiter, SIGUSR1)); }
static void signal_take(void) {
    struct signalfd_siginfo info;
    CHECK(read(sigfd, &info, sizeof info) == sizeof info && info.ssi_signo == SIGUSR1);
}
static void bind_send(void) {
    // The waiting thread knew this socket before it had an address.
    struct sockaddr_in a = { .sin_family = AF_INET, .sin_addr.s_addr = htonl(INADDR_LOOPBACK) };
    CHECK(!bind(late_bound, (void *)&a, sizeof a));
    a = local(late_bound);
    pause_us(300);
    CHECK(sendto(sender, "x", 1, 0, (void *)&a, sizeof a) == 1);
}
static void bind_take(void) {
    char c;
    CHECK(read(late_bound, &c, 1) == 1);
    int fresh = socket(AF_INET, SOCK_DGRAM, 0);
    CHECK(fresh >= 0 && dup2(fresh, late_bound) == late_bound && !close(fresh));
}

// `tight`: the change comes while the other thread is still on its way to sleep.
struct source { const char *name; int *fd; void (*send)(void), (*take)(void); int tight; };
static struct source sources[] = {
    { "tcp", &server, tcp_send, tcp_take, 0 },
    { "accept", &listener, accept_send, accept_take, 0 },
    { "udp", &udp, udp_send, udp_take, 0 },
    { "inotify", &watch, file_send, file_take, 0 },
    { "signalfd", &sigfd, signal_send, signal_take, 0 },
    { "bound later", &late_bound, bind_send, bind_take, 0 },
    { "bound at once", &late_bound, bind_send, bind_take, 1 },
};
#define COUNT (sizeof sources / sizeof *sources)

static pthread_barrier_t start;
static double sent;
static struct source *current;
static int rounds;
static atomic_int begun;
static void *change(void *arg) {
    unsigned seed = 7;
    sigset_t all;
    (void)arg;
    sigfillset(&all);
    pthread_sigmask(SIG_BLOCK, &all, 0);
    for (int i = 0; i < rounds; i++) {
        pthread_barrier_wait(&start);
        // Mostly around the moment when the other thread falls asleep.
        if (current->tight) {
            while (atomic_load(&begun) != i + 1) sched_yield();
            for (double until = now() + rand_r(&seed) % 40000 / 1e6; now() < until;) {}
        } else {
            pause_us(i % 16 ? rand_r(&seed) % 400 : 130000);
        }
        sent = now();
        current->send();
        pthread_barrier_wait(&start);
    }
    return 0;
}

// 0: poll. 1: one epoll instance for all rounds. 2: that one, edge-triggered.
static int check(struct source *source, int way) {
    int late = 0, ep = epoll_create1(0);
    double worst = 0, sum = 0;
    struct epoll_event e = { .events = EPOLLIN | (way == 2 ? EPOLLET : 0) };
    pthread_t other;
    CHECK(!epoll_ctl(ep, EPOLL_CTL_ADD, *source->fd, &e));
    current = source;
    atomic_store(&begun, 0);
    CHECK(!pthread_create(&other, 0, change, 0));
    for (int i = 0; i < rounds; i++) {
        struct pollfd p = { *source->fd, POLLIN, 0 };
        pthread_barrier_wait(&start);
        atomic_store(&begun, i + 1);
        int n = way ? epoll_wait(ep, &e, 1, 5000) : poll(&p, 1, 5000);
        double end = now();
        CHECK(n == 1);
        pthread_barrier_wait(&start);
        double t = end - sent;
        late += t > LATE;
        worst = t > worst ? t : worst;
        sum += t;
        source->take();
        if (dialled) { close(dialled); dialled = 0; }
        if (way && source->fd == &late_bound) {
            e.events = EPOLLIN | (way == 2 ? EPOLLET : 0);
            CHECK(!epoll_ctl(ep, EPOLL_CTL_ADD, late_bound, &e) || errno == EEXIST);
        }
    }
    pthread_join(other, 0);
    close(ep);
    printf("%-12s %-5s mean %6.2f ms, worst %6.2f ms, late %d of %d\n", source->name,
           (const char *[]){ "poll", "epoll", "edge" }[way], sum / rounds, worst, late, rounds);
    return late;
}

// The other side takes data, so that there is room again.
static void *drain(void *arg) {
    char data[65536];
    pause_us(130000);
    sent = now();
    while (recv(server, data, sizeof data, MSG_DONTWAIT) > 0) {}
    return arg;
}
static void *hang_up(void *arg) {
    pause_us(130000);
    sent = now();
    close(server);
    return arg;
}

static int single(const char *name, void *(*run)(void *), int fd, int events) {
    struct pollfd p = { fd, events, 0 };
    pthread_t other;
    CHECK(!pthread_create(&other, 0, run, 0));
    CHECK(poll(&p, 1, 5000) == 1);
    double t = now() - sent;
    pthread_join(other, 0);
    printf("%-18s %6.2f ms\n", name, t);
    return t > LATE;
}

int main(int argc, char **argv) {
    sigset_t mask;
    int late = 0, route;
    struct sockaddr_nl groups = { .nl_family = AF_NETLINK, .nl_groups = RTMGRP_LINK | RTMGRP_IPV4_IFADDR };
    setvbuf(stdout, 0, _IOLBF, 0);
    waiter = pthread_self();
    sigemptyset(&mask);
    sigaddset(&mask, SIGUSR1);
    CHECK(!pthread_sigmask(SIG_BLOCK, &mask, 0));
    CHECK((sigfd = signalfd(-1, &mask, 0)) >= 0);
    listener = bound(SOCK_STREAM);
    client = dial();
    CHECK((server = accept(listener, 0, 0)) >= 0);
    udp = bound(SOCK_DGRAM);
    struct sockaddr_in a = local(udp);
    CHECK((sender = socket(AF_INET, SOCK_DGRAM, 0)) >= 0 && !connect(sender, (void *)&a, sizeof a));
    CHECK((late_bound = socket(AF_INET, SOCK_DGRAM, 0)) >= 0);
    snprintf(file, sizeof file, "/tmp/net-wakeups-%d", getpid());
    int fd = open(file, O_CREAT | O_WRONLY, 0600);
    CHECK(fd >= 0 && !close(fd));
    CHECK((watch = inotify_init()) >= 0 && inotify_add_watch(watch, file, IN_MODIFY) >= 0);
    CHECK((route = socket(AF_NETLINK, SOCK_RAW, NETLINK_ROUTE)) >= 0 && !bind(route, (void *)&groups, sizeof groups));

    if (argc > 2 && !strcmp(argv[1], "idle")) {
        struct pollfd p[COUNT + 1] = { { route, POLLIN, 0 } };
        for (size_t i = 0; i < COUNT; i++) p[i + 1] = (struct pollfd){ *sources[i].fd, POLLIN, 0 };
        int n = poll(p, COUNT + 1, atoi(argv[2]) * 1000);
        unlink(file);
        printf("idle: %d\n", n);
        return n != 0;
    }

    int only_bind = argc > 2 && !strcmp(argv[1], "bind");
    rounds = argc > 1 ? atoi(argv[1 + only_bind]) : 300;
    CHECK(rounds > 0 && !pthread_barrier_init(&start, 0, 2));
    int most = rounds;
    for (size_t i = only_bind ? COUNT - 1 : 0; i < COUNT; i++) {
        rounds = sources[i].tight && !only_bind ? most * 10 : most;
        for (int way = 0; way < 3; way++)
            late += check(&sources[i], way);
    }
    if (only_bind) {
        unlink(file);
        puts(late ? "NET WAKEUPS FAILED" : "NET WAKEUPS PASS");
        return late != 0;
    }

    char data[4096] = {0};
    CHECK(!fcntl(client, F_SETFL, O_NONBLOCK));
    for (int quiet = 0; quiet < 3; quiet++) {
        while (write(client, data, sizeof data) > 0) quiet = 0;
        pause_us(50000);
    }
    late += single("tcp room", drain, client, POLLOUT);
    late += single("tcp end", hang_up, client, POLLRDHUP);
    unlink(file);
    puts(late ? "NET WAKEUPS FAILED" : "NET WAKEUPS PASS");
    return late != 0;
}
