// SPDX-License-Identifier: MIT
// Both Linux ABIs, including legacy and time64 itimerspec layouts on i386.
extern int puts(const char *);
extern void perror(const char *);
extern int *__errno_location(void);
extern long syscall(long, ...);
extern int close(int);
extern int dup(int);
extern int fcntl(int, int, ...);
extern long read(int, void *, unsigned long);
extern long write(int, const void *, unsigned long);
extern int fork(void);
extern int waitpid(int, int *, int);
extern void _exit(int) __attribute__((noreturn));
extern void exit(int) __attribute__((noreturn));

struct pollfd { int fd; short events, revents; };
struct event { unsigned events; unsigned long long data; } __attribute__((packed));
extern int poll(struct pollfd *, unsigned long, int);
extern int epoll_create1(int);
extern int epoll_ctl(int, int, int, struct event *);
extern int epoll_wait(int, struct event *, int, int);
#ifdef __i386__
enum { CREATE = 322, SET = 411, GET = 410, SET32 = 325, GET32 = 326 };
#else
enum { CREATE = 283, SET = 286, GET = 287 };
#endif
enum { NONBLOCK = 0x800, CLOEXEC = 0x80000, ABSTIME = 1 };
struct spec { long long interval, interval_ns, sec, ns; };
#define CHECK(c) do { if (!(c)) { perror("TIMERFD FAIL " #c); return 1; } } while (0)
#define ERROR(c,e) ((c) == -1 && *__errno_location() == (e))

static int check(void) {
    CHECK(ERROR(syscall(CREATE, 2, 0), 22));
    CHECK(ERROR(syscall(CREATE, 1, 1), 22));
    int fd = syscall(CREATE, 1, NONBLOCK | CLOEXEC);
    CHECK(fd >= 0 && fcntl(fd, 1) == 1 && (fcntl(fd, 3) & NONBLOCK));
    int alias = dup(fd);
    CHECK(alias >= 0 && !fcntl(alias, 1));
    struct spec t = {0}, old = {0}, zero = {0};
    unsigned long long n = 0;
    CHECK(ERROR(syscall(GET, -1, &old), 9));
    CHECK(ERROR(syscall(GET, fd, 0), 14));
    CHECK(ERROR(syscall(SET, fd, 4, &zero, 0), 22));
    t.sec = -1;
    CHECK(ERROR(syscall(SET, fd, 0, &t, 0), 22));
    t.sec = 0;
    t.ns = 1000000000;
    CHECK(ERROR(syscall(SET, fd, 0, &t, 0), 22));
    CHECK(ERROR(read(fd, &n, 7), 22) && ERROR(write(fd, &n, 8), 22));
    CHECK(ERROR(read(fd, &n, 8), 11));
    struct pollfd p = {fd, 5, 0};
    CHECK(poll(&p, 1, 0) == 0);
    int ep = epoll_create1(CLOEXEC);
    struct event e = {1U | (1U << 31), 0x1234567887654321ULL}, result;
    CHECK(ep >= 0 && epoll_ctl(ep, 1, fd, &e) == 0);
    CHECK(ERROR(syscall(GET, ep, &old), 22));
    t.ns = 20000000;
    CHECK(!syscall(SET, fd, 0, &t, &old) && !old.sec && !old.ns);
    CHECK(poll(&p, 1, 1000) == 1 && p.revents == 1);
    CHECK(epoll_wait(ep, &result, 1, 200) == 1 && result.events == 1 && result.data == e.data);
    CHECK(epoll_wait(ep, &result, 1, 0) == 0);
    CHECK(read(alias, &n, 8) == 8 && n == 1 && ERROR(read(fd, &n, 8), 11));
    CHECK(!syscall(GET, fd, &old) && !old.sec && !old.ns);

    // Absolute deadline in the past. One read includes all missed periods.
    t.ns = 1;
    t.interval_ns = 1000000;
    CHECK(!syscall(SET, alias, ABSTIME, &t, 0));
    CHECK(epoll_wait(ep, &result, 1, 200) == 1);
    CHECK(read(fd, &n, 8) == 8 && n > 1);
    CHECK(!syscall(SET, fd, 0, &zero, &old) && old.interval_ns == 1000000);
    CHECK(ERROR(read(fd, &n, 8), 11));
    CHECK(!close(ep));
#ifdef __i386__
    int small[4] = {0, 0, 60, 0};
    CHECK(!syscall(SET32, alias, 0, small, 0));
    CHECK(!syscall(GET, fd, &old) && old.sec >= 50 && old.sec <= 60);
    CHECK(!syscall(GET32, fd, small) && small[2] >= 50 && small[2] <= 60);
    t = (struct spec){0, 0, 3000000000LL, 0};
    CHECK(!syscall(SET, fd, 0, &t, 0));
    CHECK(!syscall(GET, fd, &old) && old.sec > 2900000000LL);
    CHECK(ERROR(syscall(GET32, alias, small), 75));
#endif
    CHECK(!fcntl(alias, 4, 0) && !(fcntl(fd, 3) & NONBLOCK));
    t = (struct spec){0, 0, 0, 30000000};
    CHECK(!syscall(SET, alias, 0, &t, 0));
    int child = fork(), status;
    CHECK(child >= 0);
    if (!child) _exit(read(fd, &n, 8) == 8 && n == 1 ? 0 : 1);
    CHECK(waitpid(child, &status, 0) == child && status == 0);
    CHECK(!fcntl(fd, 4, NONBLOCK) && ERROR(read(alias, &n, 8), 11));
    CHECK(!close(alias) && !close(fd));
    fd = syscall(CREATE, 0, NONBLOCK);
    CHECK(fd >= 0 && !syscall(SET, fd, ABSTIME, &t, 0));
    CHECK(read(fd, &n, 8) == 8 && n == 1 && !close(fd));
    puts("LXE_TIMERFD_OK");
    return 0;
}

#ifdef __i386__
__attribute__((force_align_arg_pointer)) void _start(void) { exit(check()); }
#else
int main(void) { return check(); }
#endif
