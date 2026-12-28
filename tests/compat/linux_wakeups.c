// SPDX-License-Identifier: MIT
// Threads that wait in read, poll, select or epoll sleep until something
// happens. Every change has to wake them, well before the safety net of 100 ms.
// linux_wakeups: check. linux_wakeups few: the same with 60 instead of 300
// threads, for a guest with little memory. linux_wakeups over: with 600, more
// than fit into it, so that pthread_create fails. linux_wakeups speed: times of a round trip.
// linux_wakeups idle SECONDS [mixed|many]: threads that wait for nothing, with
// pipes and eventfds, with a TCP connection among them, or for 200 eventfds.
// linux_wakeups killed COUNT: end processes that wait.
// linux_wakeups many COUNT: times until the last of 300 threads is awake.
// linux_wakeups once COUNT: each event reaches one of four waiting threads.
#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <poll.h>
#include <pthread.h>
#include <signal.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/epoll.h>
#include <sys/eventfd.h>
#include <sys/select.h>
#include <sys/socket.h>
#include <sys/timerfd.h>
#include <sys/un.h>
#include <arpa/inet.h>
#include <netinet/in.h>
#include <sys/wait.h>
#include <time.h>
#include <unistd.h>

#define CHECK(x) do { if (!(x)) { fprintf(stderr, "failed: %s at %d (errno %d)\n", #x, __LINE__, errno); exit(1); } } while (0)

static double now(void) {
    struct timespec t;
    clock_gettime(CLOCK_MONOTONIC, &t);
    return t.tv_sec * 1e3 + t.tv_nsec / 1e6;
}

static void pause_ms(int ms) {
    struct timespec t = { ms / 1000, ms % 1000 * 1000000L };
    while (nanosleep(&t, &t) && errno == EINTR) {}
}

// The change comes from another thread while the main thread sleeps.
struct job { void (*run)(void *); void *arg; double at; };
static void *run_job(void *p) {
    struct job *job = p;
    pause_ms(130); // past the first round of the safety net, and between two
    job->at = now();
    job->run(job->arg);
    return NULL;
}

// Runs the wait several times. The best time counts, the computer may be busy.
static int failures;
static void timed(const char *name, void (*prepare)(void), void (*wait)(void), void (*change)(void *), void *arg) {
    double best = 1e9;
    for (int i = 0; i < 4; i++) {
        pthread_t thread;
        struct job job = { change, arg, 0 };
        if (prepare) prepare();
        CHECK(pthread_create(&thread, NULL, run_job, &job) == 0);
        wait();
        double end = now();
        pthread_join(thread, NULL);
        CHECK(end >= job.at);
        if (end - job.at < best) best = end - job.at;
    }
    printf("%-34s %7.2f ms%s\n", name, best, best < 20 ? "" : "  TOO LATE");
    failures += best >= 20;
}

static int fds[2], back[2], counter, ep, extra;
static char page[65536];

static void put(void *fd) { CHECK(write(*(int *)fd, "x", 1) == 1); }
static void count_up(void *fd) { uint64_t one = 1; CHECK(write(*(int *)fd, &one, 8) == 8); }
static void take(void *fd) { CHECK(read(*(int *)fd, page, sizeof page) > 0); }
static void shut(void *fd) { close(*(int *)fd); }
static void half(void *fd) { CHECK(shutdown(*(int *)fd, SHUT_WR) == 0); }

static void drain(int fd) {
    int flags = fcntl(fd, F_GETFL);
    fcntl(fd, F_SETFL, flags | O_NONBLOCK);
    while (read(fd, page, sizeof page) > 0) {}
    fcntl(fd, F_SETFL, flags);
}
static void fill(int fd) {
    int flags = fcntl(fd, F_GETFL);
    fcntl(fd, F_SETFL, flags | O_NONBLOCK);
    while (write(fd, page, 4096) > 0) {}
    CHECK(errno == EAGAIN);
    fcntl(fd, F_SETFL, flags);
}
// Linux reports room in a socket only once most of its queue is empty.
static void take_all(void *fd) { drain(*(int *)fd); }
static void empty_all(void) { drain(fds[0]); }
static void fill_all(void) { fill(fds[1]); }
static void new_pipe(void) { CHECK(pipe(fds) == 0); }
static void full_pipe(void) { new_pipe(); fill(fds[1]); }
static void new_pair(void) { CHECK(socketpair(AF_UNIX, SOCK_STREAM, 0, fds) == 0); }

static void wait_read(void) { char c; CHECK(read(fds[0], &c, 1) == 1); }
static void wait_write(void) { CHECK(write(fds[1], page, 4096) == 4096); }
static void wait_end(void) { char c; CHECK(read(fds[0], &c, 1) == 0); close(fds[0]); }
static void wait_broken(void) { CHECK(write(fds[1], page, 4096) == -1 && errno == EPIPE); close(fds[1]); }
static short poll_for(int fd, short events) {
    struct pollfd p = { fd, events, 0 };
    CHECK(poll(&p, 1, 5000) == 1);
    return p.revents;
}
static void poll_in(void) { CHECK(poll_for(fds[0], POLLIN) & POLLIN); }
static void poll_out(void) { CHECK(poll_for(fds[1], POLLOUT) & POLLOUT); }
static void poll_end(void) { CHECK(poll_for(fds[0], POLLIN) & POLLHUP); close(fds[0]); }
static void poll_broken(void) { CHECK(poll_for(fds[1], POLLOUT) & POLLERR); close(fds[1]); }
static void poll_half(void) { CHECK(poll_for(fds[0], POLLIN) & POLLIN); close(fds[0]); close(fds[1]); }
static void select_in(void) {
    fd_set set; FD_ZERO(&set); FD_SET(fds[0], &set);
    CHECK(select(fds[0] + 1, &set, NULL, NULL, NULL) == 1 && FD_ISSET(fds[0], &set));
}
static void select_out(void) {
    fd_set set; FD_ZERO(&set); FD_SET(fds[1], &set);
    CHECK(select(fds[1] + 1, NULL, &set, NULL, NULL) == 1 && FD_ISSET(fds[1], &set));
}
static void read_counter(void) { uint64_t n; CHECK(read(counter, &n, 8) == 8); }
static void full_counter(void) {
    uint64_t n = UINT64_MAX - 1;
    drain(counter);
    CHECK(write(counter, &n, 8) == 8);
}
static void write_counter(void) { count_up(&counter); }
static void take_counter(void *unused) { (void)unused; read_counter(); }

static void watch(int op, int fd, unsigned events) {
    struct epoll_event e = { .events = events, .data.fd = fd };
    CHECK(epoll_ctl(ep, op, fd, &e) == 0);
}
static void wait_ep(void) {
    struct epoll_event e;
    CHECK(epoll_wait(ep, &e, 1, 5000) == 1);
    if (e.data.fd == counter) read_counter();
}
static void wait_nested(void) { wait_ep(); read_counter(); }
static void add_ready(void *unused) { (void)unused; watch(EPOLL_CTL_ADD, extra, EPOLLIN); }
static void remove_ready(void) { epoll_ctl(ep, EPOLL_CTL_DEL, extra, NULL); }
static void allow_ready(void *unused) { (void)unused; watch(EPOLL_CTL_MOD, extra, EPOLLIN); }
static void mute_ready(void) { watch(EPOLL_CTL_MOD, extra, 0); }
static void wait_ep_edge(void) { wait_ep(); drain(fds[0]); }

static int timer;
static void set_timer(void *unused) {
    (void)unused;
    struct itimerspec t = { .it_value.tv_nsec = 3000000 };
    CHECK(timerfd_settime(timer, 0, &t, NULL) == 0);
}
static void far_timer(void) {
    struct itimerspec t = { .it_value.tv_sec = 60 };
    CHECK(timerfd_settime(timer, 0, &t, NULL) == 0);
}
static void wait_timer(void) { uint64_t n; CHECK(read(timer, &n, 8) == 8); }
static void poll_timer(void) { CHECK(poll_for(timer, POLLIN) & POLLIN); wait_timer(); }

static int listener;
static struct sockaddr_un name = { .sun_family = AF_UNIX };
static socklen_t name_len;
static void call(void *unused) {
    (void)unused;
    int fd = socket(AF_UNIX, SOCK_STREAM, 0);
    CHECK(fd >= 0 && connect(fd, (struct sockaddr *)&name, name_len) == 0);
    close(fd);
}
static void answer(void) { int fd = accept(listener, NULL, NULL); CHECK(fd >= 0); close(fd); }
static void poll_answer(void) { CHECK(poll_for(listener, POLLIN) & POLLIN); answer(); }

// Only descriptors and no data: an empty packet with rights.
static void send_rights(void *fd) {
    char control[CMSG_SPACE(sizeof(int))] = {0};
    struct iovec none = { page, 0 };
    struct msghdr m = { .msg_iov = &none, .msg_iovlen = 1, .msg_control = control, .msg_controllen = sizeof control };
    struct cmsghdr *c = CMSG_FIRSTHDR(&m);
    c->cmsg_level = SOL_SOCKET; c->cmsg_type = SCM_RIGHTS; c->cmsg_len = CMSG_LEN(sizeof(int));
    memcpy(CMSG_DATA(c), &counter, sizeof(int));
    CHECK(sendmsg(*(int *)fd, &m, 0) == 0);
}
static void take_rights(void) {
    char control[CMSG_SPACE(sizeof(int))];
    struct iovec one = { page, 8 };
    struct msghdr m = { .msg_iov = &one, .msg_iovlen = 1, .msg_control = control, .msg_controllen = sizeof control };
    int fd;
    CHECK(recvmsg(fds[0], &m, 0) == 0);
    struct cmsghdr *c = CMSG_FIRSTHDR(&m);
    CHECK(c && c->cmsg_type == SCM_RIGHTS);
    memcpy(&fd, CMSG_DATA(c), sizeof fd);
    CHECK(fd >= 0 && close(fd) == 0);
}
static void poll_rights(void) { CHECK(poll_for(fds[0], POLLIN) & POLLIN); take_rights(); }
static void new_packets(void) { CHECK(socketpair(AF_UNIX, SOCK_SEQPACKET, 0, fds) == 0); }

// The inner list changes while a thread waits for the outer one.
static int inner_list, tcp_listener;
static struct sockaddr_in tcp_name;
static void leave_inner(void) { epoll_ctl(inner_list, EPOLL_CTL_DEL, extra, NULL); epoll_ctl(inner_list, EPOLL_CTL_DEL, tcp_listener, NULL); }
static void add_inner(void *unused) {
    (void)unused;
    struct epoll_event e = { .events = EPOLLIN, .data.fd = extra };
    drain(extra);
    CHECK(epoll_ctl(inner_list, EPOLL_CTL_ADD, extra, &e) == 0);
    pause_ms(40); // the waiting thread sleeps again by now
}
static double changed_at;
static void add_then_count(void *unused) { add_inner(unused); changed_at = now(); count_up(&extra); }
static void add_then_call(void *unused) {
    (void)unused;
    struct epoll_event e = { .events = EPOLLIN, .data.fd = tcp_listener };
    CHECK(epoll_ctl(inner_list, EPOLL_CTL_ADD, tcp_listener, &e) == 0);
    pause_ms(40);
    changed_at = now();
    int fd = socket(AF_INET, SOCK_STREAM, 0);
    CHECK(connect(fd, (struct sockaddr *)&tcp_name, sizeof tcp_name) == 0);
    close(fd);
}
static void inner_changes(int outer) {
    static void (*const ways[])(void *) = { add_then_count, add_then_call };
    static const char *const names[] = { "epoll in epoll: new eventfd", "epoll in epoll: new TCP listener" };
    for (int way = 0; way < 2; way++) {
        double best = 1e9;
        for (int i = 0; i < 6; i++) {
            pthread_t thread;
            struct epoll_event e;
            struct job job = { ways[way], NULL, 0 };
            leave_inner();
            CHECK(pthread_create(&thread, NULL, run_job, &job) == 0);
            if (i % 2) CHECK(poll_for(outer, POLLIN) & POLLIN);
            else CHECK(epoll_wait(outer, &e, 1, 5000) == 1);
            double end = now();
            pthread_join(thread, NULL);
            if (way) close(accept(tcp_listener, NULL, NULL));
            if (end - changed_at < best) best = end - changed_at;
        }
        printf("%-34s %7.2f ms%s\n", names[way], best, best < 20 ? "" : "  TOO LATE");
        failures += best >= 20;
    }
    leave_inner();
}

static pthread_t self;
static void on_signal(int sig) { (void)sig; }
static void hit(void *unused) { (void)unused; pthread_kill(self, SIGUSR1); }
static void poll_signal(void) {
    struct pollfd p = { fds[0], POLLIN, 0 };
    CHECK(poll(&p, 1, 5000) == -1 && errno == EINTR);
}
static void read_signal(void) { char c; CHECK(read(fds[0], &c, 1) == -1 && errno == EINTR); }
static void ep_signal(void) { struct epoll_event e; CHECK(epoll_wait(ep, &e, 1, 5000) == -1 && errno == EINTR); }

static void limits(void) {
    struct pollfd p = { fds[0], POLLIN, 0 };
    struct epoll_event e;
    static const int times[] = { 1, 7, 30, 99, 101, 230 };
    for (unsigned i = 0; i < sizeof times / sizeof *times; i++) {
        for (int way = 0; way < 3; way++) {
            double best = 1e9;
            for (int k = 0; k < 3; k++) {
                double start = now();
                if (way == 0) CHECK(poll(&p, 1, times[i]) == 0);
                if (way == 1) CHECK(epoll_wait(ep, &e, 1, times[i]) == 0);
                if (way == 2) CHECK(poll(NULL, 0, times[i]) == 0);
                double took = now() - start;
                CHECK(took >= times[i]);
                if (took < best) best = took;
            }
            if (best > times[i] + 10) {
                printf("limit %d ms, way %d: %.2f ms  TOO LATE\n", times[i], way, best);
                failures++;
            }
        }
    }
    puts("limits of poll and epoll_wait        done");
}

// A watched descriptor is closed, and its number is used again.
static void close_watched(void) {
    struct epoll_event e;
    for (int i = 0; i < 3; i++) {
        int p[2], q[2];
        CHECK(pipe(p) == 0 && pipe(q) == 0);
        watch(EPOLL_CTL_ADD, p[0], EPOLLIN);
        pthread_t thread;
        struct job job = { shut, &p[0], 0 };
        CHECK(pthread_create(&thread, NULL, run_job, &job) == 0);
        CHECK(epoll_wait(ep, &e, 1, 250) == 0);
        pthread_join(thread, NULL);
        CHECK(dup2(q[0], p[0]) == p[0] && write(q[1], "x", 1) == 1);
        CHECK(epoll_wait(ep, &e, 1, 30) == 0); // the new one was never added
        watch(EPOLL_CTL_ADD, p[0], EPOLLIN);
        CHECK(epoll_wait(ep, &e, 1, 1000) == 1 && e.data.fd == p[0]);
        close(p[0]); close(p[1]); close(q[0]); close(q[1]);
    }
    puts("watched descriptor closed            done");
}

// Four threads wait for one list. Each event reaches exactly one of them.
enum { EVENTS = 3000 };
static int once_list, once_fds[8], once_done;
static unsigned once_mode;
static void *once(void *unused) {
    struct epoll_event e;
    (void)unused;
    while (!__atomic_load_n(&once_done, __ATOMIC_ACQUIRE)) {
        int n = epoll_wait(once_list, &e, 1, 50);
        if (n == 0) continue;
        CHECK(n == 1);
        uint64_t value;
        // With one shot no other thread can have taken it.
        ssize_t got = read(once_fds[e.data.u32], &value, 8);
        if (once_mode & EPOLLONESHOT) CHECK(got == 8);
        else if (got != 8) { CHECK(errno == EAGAIN); continue; }
        __atomic_fetch_add((long *)&page[64], (long)value, __ATOMIC_RELAXED);
        if (once_mode & EPOLLONESHOT) {
            e.events = once_mode;
            CHECK(epoll_ctl(once_list, EPOLL_CTL_MOD, once_fds[e.data.u32], &e) == 0);
        }
    }
    return NULL;
}
static void many_waiters(unsigned mode, const char *what) {
    pthread_t t[4];
    long *sum = (long *)&page[64];
    *sum = 0; once_done = 0; once_mode = mode;
    CHECK((once_list = epoll_create1(0)) >= 0);
    for (unsigned i = 0; i < 8; i++) {
        struct epoll_event e = { .events = mode, .data.u32 = i };
        CHECK((once_fds[i] = eventfd(0, EFD_NONBLOCK)) >= 0 && epoll_ctl(once_list, EPOLL_CTL_ADD, once_fds[i], &e) == 0);
    }
    for (int i = 0; i < 4; i++) CHECK(pthread_create(&t[i], NULL, once, NULL) == 0);
    for (int i = 0; i < EVENTS; i++) { count_up(&once_fds[i % 8]); if (i % 200 == 0) pause_ms(2); }
    double start = now();
    while (__atomic_load_n(sum, __ATOMIC_RELAXED) != EVENTS && now() - start < 3000) pause_ms(1);
    CHECK(__atomic_load_n(sum, __ATOMIC_RELAXED) == EVENTS);
    __atomic_store_n(&once_done, 1, __ATOMIC_RELEASE);
    for (int i = 0; i < 4; i++) pthread_join(t[i], NULL);
    for (int i = 0; i < 8; i++) close(once_fds[i]);
    close(once_list);
    printf("%-37sdone\n", what);
}

// Four writers and four readers on one pipe lose nothing and never stop.
static int shared[2];
static void *writer(void *n) { for (int i = 0; i < 20000; i++) CHECK(write(shared[1], &n, 8) == 8); return NULL; }
static void *reader(void *sum) {
    void *value;
    struct pollfd p = { shared[0], POLLIN, 0 };
    for (;;) {
        CHECK(poll(&p, 1, 20000) == 1);
        ssize_t n = read(shared[0], &value, 8);
        if (n == 0) return NULL;
        if (n == -1 && errno == EAGAIN) continue;
        CHECK(n == 8);
        __atomic_fetch_add((long *)sum, (long)value, __ATOMIC_RELAXED);
    }
}
static void crowd(void) {
    pthread_t w[4], r[4];
    long sum = 0;
    CHECK(pipe(shared) == 0 && fcntl(shared[0], F_SETFL, O_NONBLOCK) == 0);
    double start = now();
    for (long i = 0; i < 4; i++) {
        CHECK(pthread_create(&w[i], NULL, writer, (void *)(i + 1)) == 0);
        CHECK(pthread_create(&r[i], NULL, reader, &sum) == 0);
    }
    for (int i = 0; i < 4; i++) pthread_join(w[i], NULL);
    close(shared[1]);
    for (int i = 0; i < 4; i++) pthread_join(r[i], NULL);
    close(shared[0]);
    CHECK(sum == 20000 * 10);
    printf("four writers, four readers         %7.0f ms\n", now() - start);
}

// A thread that is killed in its sleep leaves nothing behind that hurts.
static void killed(int count) {
    for (int i = 0; i < count; i++) {
        pid_t child = fork();
        CHECK(child >= 0);
        if (!child) { poll_in(); _exit(1); }
        pause_ms(15);
        double start = now();
        CHECK(kill(child, SIGKILL) == 0 && waitpid(child, NULL, 0) == child);
        CHECK(now() - start < 2000);
    }
    puts("killed while waiting                 done");
}

// Many threads wait for one eventfd. Those of killed processes come first, so
// that the kernel has to find and remove what they left.
enum { MOST = 600 };
static int many = 300; // fewer in a small guest, each has a kernel stack
static int many_fd, many_ready, many_stay, many_free, many_awake;
static double many_last, many_wrote;
static pthread_mutex_t many_lock = PTHREAD_MUTEX_INITIALIZER;
static void *many_wait(void *unused) {
    (void)unused;
    __atomic_fetch_add(&many_ready, 1, __ATOMIC_RELEASE);
    CHECK(poll_for(many_fd, POLLIN) & POLLIN);
    double end = now();
    pthread_mutex_lock(&many_lock);
    if (end > many_last) many_last = end;
    many_awake++;
    pthread_mutex_unlock(&many_lock);
    // Ending takes time as well. It is not what this measures.
    while (many_stay && !__atomic_load_n(&many_free, __ATOMIC_ACQUIRE)) pause_ms(20);
    return NULL;
}
static void many_start(pthread_t *t) {
    pthread_attr_t small;
    pthread_attr_init(&small);
    pthread_attr_setstacksize(&small, 65536);
    many_ready = 0;
    for (int i = 0; i < many; i++) CHECK(pthread_create(&t[i], &small, many_wait, NULL) == 0);
    while (__atomic_load_n(&many_ready, __ATOMIC_ACQUIRE) != many) pause_ms(1);
    pause_ms(50);
}
static double many_round(int kill_first) {
    static pthread_t t[MOST];
    if (kill_first) {
        int ready[2];
        char c;
        CHECK(pipe(ready) == 0);
        pid_t child = fork();
        CHECK(child >= 0);
        if (!child) { many_start(t); put(&ready[1]); for (;;) pause(); }
        close(ready[1]); // or this waits forever if the child has failed
        CHECK(read(ready[0], &c, 1) == 1 && kill(child, SIGKILL) == 0 && waitpid(child, NULL, 0) == child);
        close(ready[0]);
    }
    many_start(t);
    many_last = 0; many_free = 0; many_awake = 0;
    double start = now();
    count_up(&many_fd);
    many_wrote = now() - start;
    for (int all = 0; !all; pause_ms(5)) {
        pthread_mutex_lock(&many_lock);
        all = many_awake == many;
        pthread_mutex_unlock(&many_lock);
    }
    __atomic_store_n(&many_free, 1, __ATOMIC_RELEASE);
    for (int i = 0; i < many; i++) CHECK(pthread_join(t[i], NULL) == 0);
    drain(many_fd);
    return many_last - start;
}
static void after_killed(void) {
    double best = 1e9;
    CHECK((many_fd = eventfd(0, 0)) >= 0);
    many_stay = 1;
    for (int round = 0; round < 3 || (best >= 80 && round < 12); round++) { // a busy computer needs luck
        double took = many_round(1);
        if (took < best) best = took;
    }
    close(many_fd);
    // The net of 100 ms would wake them as well, but not all within this time.
    printf("%3d threads, after as many were killed %4.2f ms%s\n", many, best, best < 80 ? "" : "  TOO LATE");
    failures += best >= 80;
}

static void check(void) {
    struct sigaction action = { .sa_handler = on_signal };
    CHECK(sigaction(SIGUSR1, &action, NULL) == 0);
    signal(SIGPIPE, SIG_IGN);
    self = pthread_self();
    CHECK((counter = eventfd(0, 0)) >= 0 && (ep = epoll_create1(0)) >= 0 && (timer = timerfd_create(CLOCK_MONOTONIC, 0)) >= 0);

    new_pipe();
    timed("pipe: read", empty_all, wait_read, put, &fds[1]);
    timed("pipe: poll", empty_all, poll_in, put, &fds[1]);
    timed("pipe: select", empty_all, select_in, put, &fds[1]);
    timed("pipe: write when full", fill_all, wait_write, take, &fds[0]);
    timed("pipe: poll for room", fill_all, poll_out, take, &fds[0]);
    timed("pipe: select for room", fill_all, select_out, take, &fds[0]);
    drain(fds[0]);
    timed("signal ends read", NULL, read_signal, hit, NULL);
    timed("signal ends poll", NULL, poll_signal, hit, NULL);
    watch(EPOLL_CTL_ADD, fds[0], EPOLLIN | EPOLLET);
    timed("signal ends epoll_wait", NULL, ep_signal, hit, NULL);
    limits();
    killed(20);
    after_killed();
    timed("epoll: pipe, edge", NULL, wait_ep_edge, put, &fds[1]);
    CHECK(epoll_ctl(ep, EPOLL_CTL_DEL, fds[0], NULL) == 0);
    close(fds[0]); close(fds[1]);

    timed("pipe: last writer closes, read", new_pipe, wait_end, shut, &fds[1]);
    timed("pipe: last writer closes, poll", new_pipe, poll_end, shut, &fds[1]);
    timed("pipe: last reader closes, write", full_pipe, wait_broken, shut, &fds[0]);
    timed("pipe: last reader closes, poll", full_pipe, poll_broken, shut, &fds[0]);

    timed("eventfd: read", NULL, read_counter, count_up, &counter);
    timed("eventfd: write when full", full_counter, write_counter, take_counter, NULL);
    drain(counter);
    watch(EPOLL_CTL_ADD, counter, EPOLLIN);
    timed("epoll: eventfd", NULL, wait_ep, count_up, &counter);
    CHECK((extra = eventfd(1, 0)) >= 0);
    timed("epoll: descriptor added", remove_ready, wait_ep, add_ready, NULL);
    timed("epoll: events changed", mute_ready, wait_ep, allow_ready, NULL);
    remove_ready();
    int outer = epoll_create1(0), inner = ep;
    CHECK(outer >= 0);
    ep = outer;
    watch(EPOLL_CTL_ADD, inner, EPOLLIN);
    timed("epoll in epoll: eventfd", NULL, wait_nested, count_up, &counter);
    ep = inner;
    CHECK(epoll_ctl(ep, EPOLL_CTL_DEL, counter, NULL) == 0);
    socklen_t size = sizeof tcp_name;
    tcp_name.sin_family = AF_INET; tcp_name.sin_addr.s_addr = htonl(INADDR_LOOPBACK);
    CHECK((tcp_listener = socket(AF_INET, SOCK_STREAM, 0)) >= 0);
    CHECK(bind(tcp_listener, (struct sockaddr *)&tcp_name, size) == 0 && listen(tcp_listener, 8) == 0);
    CHECK(getsockname(tcp_listener, (struct sockaddr *)&tcp_name, &size) == 0);
    inner_list = inner;
    inner_changes(outer);
    close_watched();
    many_waiters(EPOLLIN | EPOLLET, "four waiters, edge");
    many_waiters(EPOLLIN | EPOLLONESHOT, "four waiters, one shot");
    many_waiters(EPOLLIN | EPOLLET | EPOLLONESHOT, "four waiters, edge and one shot");

    timed("timerfd: read, set by a thread", NULL, wait_timer, set_timer, NULL);
    timed("timerfd: poll, set by a thread", NULL, poll_timer, set_timer, NULL);

    timed("timerfd: read, set to earlier", far_timer, wait_timer, set_timer, NULL);
    timed("timerfd: poll, set to earlier", far_timer, poll_timer, set_timer, NULL);

    new_packets();
    timed("packets: only descriptors, read", NULL, take_rights, send_rights, &fds[1]);
    timed("packets: only descriptors, poll", NULL, poll_rights, send_rights, &fds[1]);
    close(fds[0]); close(fds[1]);
    new_pair();
    timed("socket pair: read", empty_all, wait_read, put, &fds[1]);
    timed("socket pair: poll", empty_all, poll_in, put, &fds[1]);
    timed("socket pair: poll for room", fill_all, poll_out, take_all, &fds[0]);
    close(fds[0]); close(fds[1]);
    timed("socket pair: other side closes", new_pair, poll_end, shut, &fds[1]);
    timed("socket pair: shutdown", new_pair, poll_half, half, &fds[1]);

    name_len = offsetof(struct sockaddr_un, sun_path) + 1 + sprintf(name.sun_path + 1, "wakeups-%d", getpid());
    CHECK((listener = socket(AF_UNIX, SOCK_STREAM, 0)) >= 0);
    CHECK(bind(listener, (struct sockaddr *)&name, name_len) == 0 && listen(listener, 8) == 0);
    timed("listener: accept", NULL, answer, call, NULL);
    timed("listener: poll", NULL, poll_answer, call, NULL);
    crowd();
}

// Round trips. The other thread answers each message.
static int by_poll;
static void get(int fd) {
    uint64_t n;
    if (by_poll) CHECK(poll_for(fd, POLLIN) & POLLIN);
    CHECK(read(fd, &n, 8) == 8);
}
static void *echo(void *rounds) {
    for (long i = 0; i < (long)rounds; i++) { uint64_t one = 1; get(fds[0]); CHECK(write(back[1], &one, 8) == 8); }
    return NULL;
}
static void trips(const char *what) {
    for (by_poll = 0; by_poll < 2; by_poll++) {
        const long rounds = 500;
        double best = 1e9;
        for (int k = 0; k < 5; k++) {
            pthread_t thread;
            double start = now();
            CHECK(pthread_create(&thread, NULL, echo, (void *)rounds) == 0);
            for (long i = 0; i < rounds; i++) { uint64_t one = 1; CHECK(write(fds[1], &one, 8) == 8); get(back[0]); }
            pthread_join(thread, NULL);
            if (now() - start < best) best = now() - start;
        }
        printf("%-12s %-5s %8.2f us\n", what, by_poll ? "poll" : "read", best * 1000 / rounds);
    }
}
static void speed(void) {
    CHECK(pipe(fds) == 0 && pipe(back) == 0);
    trips("pipe");
    CHECK((fds[0] = fds[1] = eventfd(0, 0)) >= 0 && (back[0] = back[1] = eventfd(0, 0)) >= 0);
    trips("eventfd");
    int a[2];
    CHECK(socketpair(AF_UNIX, SOCK_STREAM, 0, a) == 0);
    fds[1] = back[0] = a[0];
    fds[0] = back[1] = a[1];
    trips("socket pair");
}

static void *sleeper(void *n) {
    int p[2], fd = eventfd(0, 0), list = epoll_create1(0);
    struct epoll_event e = { .events = EPOLLIN };
    CHECK(pipe(p) == 0 && fd >= 0 && list >= 0 && epoll_ctl(list, EPOLL_CTL_ADD, fd, &e) == 0);
    if ((long)n % 2) (void)!read(p[0], page, 1);
    else epoll_wait(list, &e, 1, -1);
    return NULL;
}

static void *list_sleeper(void *with_tcp) {
    int list = epoll_create1(0), count = with_tcp ? 30 : 200;
    struct epoll_event e = { .events = EPOLLIN };
    CHECK(list >= 0);
    for (int i = 0; i < count; i++) {
        int fd = eventfd(0, 0);
        CHECK(fd >= 0 && epoll_ctl(list, EPOLL_CTL_ADD, fd, &e) == 0);
    }
    if (with_tcp) {
        struct sockaddr_in to = { .sin_family = AF_INET, .sin_addr.s_addr = htonl(INADDR_LOOPBACK) };
        socklen_t size = sizeof to;
        int from = socket(AF_INET, SOCK_STREAM, 0), fd = socket(AF_INET, SOCK_STREAM, 0);
        CHECK(bind(from, (struct sockaddr *)&to, size) == 0 && listen(from, 1) == 0);
        CHECK(getsockname(from, (struct sockaddr *)&to, &size) == 0);
        CHECK(connect(fd, (struct sockaddr *)&to, size) == 0 && accept(from, NULL, NULL) >= 0);
        CHECK(epoll_ctl(list, EPOLL_CTL_ADD, fd, &e) == 0);
    }
    epoll_wait(list, &e, 1, -1);
    return NULL;
}

int main(int argc, char **argv) {
    setvbuf(stdout, NULL, _IOLBF, 0);
    if (argc > 1 && !strcmp(argv[1], "speed")) {
        speed();
        puts("linux_wakeups speed OK");
        return 0;
    }
    if (argc > 2 && !strcmp(argv[1], "idle")) {
        pthread_t thread;
        const char *kind = argc > 3 ? argv[3] : "plain";
        if (strcmp(kind, "plain")) CHECK(pthread_create(&thread, NULL, list_sleeper, (void *)(long)!strcmp(kind, "mixed")) == 0);
        else for (long i = 0; i < 16; i++) CHECK(pthread_create(&thread, NULL, sleeper, (void *)i) == 0);
        pause_ms(200);
        struct timespec a, b;
        clock_gettime(CLOCK_PROCESS_CPUTIME_ID, &a);
        pause_ms(atoi(argv[2]) * 1000);
        clock_gettime(CLOCK_PROCESS_CPUTIME_ID, &b);
        printf("linux_wakeups idle %s: %.1f ms of processor time\n", kind,
               (b.tv_sec - a.tv_sec) * 1e3 + (b.tv_nsec - a.tv_nsec) / 1e6);
        return 0;
    }
    if (argc > 2 && !strcmp(argv[1], "killed")) {
        CHECK(pipe(fds) == 0);
        killed(atoi(argv[2]));
        return 0;
    }
    if (argc > 2 && !strcmp(argv[1], "once")) {
        for (int i = atoi(argv[2]); i--;) many_waiters(EPOLLIN | EPOLLONESHOT, "one shot");
        puts("linux_wakeups once OK");
        return 0;
    }
    if (argc > 2 && !strcmp(argv[1], "many")) {
        CHECK((many_fd = eventfd(0, 0)) >= 0);
        for (int i = atoi(argv[2]); i--;) {
            for (many_stay = 0; many_stay < 2; many_stay++) {
                double alone = many_round(0), wrote = many_wrote, killed = many_round(1);
                printf("%s 300 threads: %.1f ms (write %.1f), after 300 were killed: %.1f ms (write %.1f)\n",
                       many_stay ? "stay" : "end ", alone, wrote, killed, many_wrote);
            }
        }
        return 0;
    }
    if (argc > 1 && !strcmp(argv[1], "few")) many = 60;
    if (argc > 1 && !strcmp(argv[1], "over")) many = MOST;
    check();
    if (failures) { printf("linux_wakeups: %d too late\n", failures); return 1; }
    puts("linux_wakeups OK");
    return 0;
}
