// SPDX-License-Identifier: MIT
// Freestanding declarations let the i386 probe link directly to the guest libc.
extern int socket(int, int, int), bind(int, const void *, unsigned);
extern int close(int), dup(int), getsockname(int, void *, unsigned *);
extern long sendto(int, const void *, unsigned long, int, const void *, unsigned);
extern long recvfrom(int, void *, unsigned long, int, void *, unsigned *);
extern long recvmsg(int, void *, int), read(int, void *, unsigned long);
extern int *__errno_location(void);
extern int printf(const char *, ...), puts(const char *);
extern void exit(int) __attribute__((noreturn));
struct pollfd { int fd; short events, revents; };
extern int poll(struct pollfd *, unsigned long, int);
struct event { unsigned events; unsigned long long data; } __attribute__((packed));
extern int epoll_create1(int), epoll_ctl(int, int, int, struct event *), epoll_wait(int, struct event *, int, int);

struct addr { unsigned short family, pad; unsigned pid, groups; };
struct header { unsigned len; unsigned short type, flags; unsigned seq, pid; };
struct iovec { void *base; unsigned long len; };
struct message {
    void *name;
    unsigned namelen;
    struct iovec *iov;
    unsigned long count;
    void *control;
    unsigned long capacity;
    int flags;
};
enum { link = 1, notify = 2, ipv4 = 16, ipv6 = 256, all = link | notify | ipv4 | ipv6,
       peek = 2, trunc_flag = 32, again = 11, unsupported = 95 };
#define ERRNO (*__errno_location())
#define CHECK(e) do { if (!(e)) { printf("ROUTE FAIL line=%d errno=%d\n", __LINE__, ERRNO); return __LINE__; } } while (0)

static int subscribe(int kind, unsigned groups) {
    int fd = socket(16, 0x80800 | kind, 0);
    struct addr a = {16, 0, 0, groups};
    return fd >= 0 && !bind(fd, &a, sizeof a) ? fd : -1;
}

static int ready(int fd, int timeout) {
    struct pollfd p = {fd, 1, 0};
    int n = poll(&p, 1, timeout);
    return n == 1 && p.revents != 1 ? -1 : n;
}

static int check(void) {
    int fd = socket(16, 0x80803, 0), other = subscribe(2, ipv6);
    struct addr a = {16, 0, 0, all | 0x80000000u};
    unsigned size = sizeof a;
    CHECK(fd >= 0 && other >= 0);
    CHECK(bind(fd, &a, size) < 0 && ERRNO == unsupported);
    a.groups = all;
    CHECK(!bind(fd, &a, size) && !getsockname(fd, &a, &size));
    CHECK(size == sizeof a && a.family == 16 && a.groups == all && a.pid);
    int duplicate = socket(16, 0x80802, 0);
    CHECK(duplicate >= 0 && bind(duplicate, &a, size) < 0 && ERRNO == 98);
    CHECK(!close(duplicate));
    CHECK(!ready(fd, 0) && !ready(other, 0));
    struct header reply[64];
    CHECK(read(fd, reply, sizeof reply) < 0 && ERRNO == again);
    struct addr kernel = {16, 0, 0, 0};
    struct event interest = {0x80000001u, 42}, event;
    int ep = epoll_create1(0);
    CHECK(ep >= 0 && !epoll_ctl(ep, 1, fd, &interest));
    for (unsigned kind = 18; kind <= 22; kind += 4) {
        struct { struct header h; unsigned family; } req = {{20, kind, 0x301, 123, 0}, 0};
        CHECK(sendto(fd, &req, 20, 0, &a, size) < 0 && ERRNO == unsupported);
        CHECK(sendto(fd, &req, 20, 0, &kernel, size) == 20 && ready(fd, 0) == 1);
        CHECK(epoll_wait(ep, &event, 1, 0) == 1 && event.events == 1 && event.data == 42);
        CHECK(!epoll_wait(ep, &event, 1, 0));
        struct addr src = {0};
        struct iovec v[2] = {{reply, 5}, {(char *)reply + 5, sizeof reply - 5}};
        struct message m = {&src, size, v, 1, 0, 0, 0};
        long full = recvmsg(fd, &m, peek | trunc_flag);
        CHECK(full > 20 && m.flags == trunc_flag && ready(fd, 0) == 1);
        m.count = 2;
        CHECK(recvmsg(fd, &m, 0) == full && !m.flags && m.namelen == sizeof src);
        CHECK(src.family == 16 && src.pid == 0 && !src.groups);
        CHECK(reply[0].seq == 123 && reply[0].pid == a.pid && reply[0].type == kind - 2);
        CHECK(reply[0].flags == 2 && !ready(fd, 0) && !ready(other, 0));
    }
    CHECK(!close(ep));
    CHECK(close(fd) == 0 && close(other) == 0);
    puts("LXE_ROUTE_OK");
    return 0;
}

#ifdef __i386__
__attribute__((force_align_arg_pointer)) void _start(void) { exit(check()); }
#else
extern int open(const char *, int, ...), unlink(const char *);

// The native fixture sets both addresses, repeats the same settings, then
// clears both. No reconfiguration is requested through the Linux listener.
static int watch(void) {
    int fd = subscribe(3, all), only4 = subscribe(2, ipv4), only6 = subscribe(2, ipv6);
    int alias = dup(fd), only_notify = subscribe(2, notify), only_link = subscribe(3, link);
    CHECK(fd >= 0 && only4 >= 0 && only6 >= 0 && alias >= 0 && only_notify >= 0 && only_link >= 0);
    int mark = open("/tmp/lxe-route-ready", 0xc1, 0600);
    CHECK(mark >= 0 && !close(mark));
    for (int i = 0; i < 4; ++i) {
        struct addr src = {0};
        unsigned size = sizeof src;
        struct header msg[16];
        int family = i % 2 ? 10 : 2;
        CHECK(ready(fd, 4000) == 1);
        long n = recvfrom(fd, msg, sizeof msg, peek, &src, &size);
        CHECK(n > 24 && n == msg[0].len && src.family == 16 && !src.pid);
        CHECK(src.groups == (i % 2 ? ipv6 : ipv4));
        CHECK(!msg[0].flags && !msg[0].seq && !msg[0].pid && msg[0].type == (i < 2 ? 20 : 21));
        CHECK(((unsigned char *)msg)[16] == family && ((unsigned char *)msg)[17] == (i % 2 ? 64 : 24));
        CHECK(read(alias, msg, sizeof msg) == n);
        CHECK(read(i % 2 ? only6 : only4, msg, sizeof msg) == n);
    }
    CHECK(!ready(fd, 0) && !ready(only4, 0) && !ready(only6, 0));
    CHECK(!ready(only_notify, 0));
    // Signal the second phase. The native producer now overflows the
    // history with IPv4 changes, then sends one final IPv6 address.
    CHECK(!unlink("/tmp/lxe-route-ready"));
    struct header reply[16];
    CHECK(ready(only6, 4000) == 1 && read(only6, reply, sizeof reply) > 24);
    CHECK(reply[0].type == 20 && !ready(only6, 0));
    CHECK(!ready(only_notify, 0)); // missed no subscribed messages
    CHECK(ready(only4, 0) == 1 && read(only4, reply, sizeof reply) < 0 && ERRNO == 105);
    CHECK(read(only4, reply, sizeof reply) > 24); // recovered at first buffered address
    if (ready(only_link, 0)) { // NICs supporting administrative down/up
        for (int up = 0; up < 2; ++up) {
            CHECK(read(only_link, reply, sizeof reply) >= 32 && reply[0].type == 16);
            CHECK((((unsigned char *)reply)[24] & 1) == up);
        }
        CHECK(!ready(only_link, 0));
        puts("LXE_ROUTE_LINK_OK");
    }
    return 0;
}

int main(int argc, char **argv) {
    (void)argv;
    return argc == 2 ? watch() : check();
}
#endif
