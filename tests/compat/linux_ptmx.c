// SPDX-License-Identifier: MIT
// glibc's Unix98 PTY functions, including the actual compat-mode ioctls.
// The i386 test links directly against the guest libc without host headers.
extern int puts(const char *);
extern void perror(const char *);
extern int *__errno_location(void);
extern int open(const char *, int, ...);
extern int posix_openpt(int);
extern int grantpt(int);
extern int unlockpt(int);
extern int ptsname_r(int, char *, unsigned long);
extern int ioctl(int, unsigned long, ...);
extern int fcntl(int, int, ...);
extern int isatty(int);
extern int chmod(const char *, unsigned);
extern int chown(const char *, unsigned, unsigned);
extern int access(const char *, int);
extern int statx(int, const char *, int, unsigned, void *);
extern int dup(int);
extern int close(int);
extern long read(int, void *, unsigned long);
extern long write(int, const void *, unsigned long);
extern int fork(void);
extern int setsid(void);
extern void (*signal(int, void (*)(int)))(int);
extern int waitpid(int, int *, int);
extern void _exit(int) __attribute__((noreturn));
extern void exit(int) __attribute__((noreturn));

struct pollfd { int fd; short events, revents; };
extern int poll(struct pollfd *, unsigned long, int);
enum { RDWR = 2, NOCTTY = 256, NONBLOCK = 2048, CLOEXEC = 524288, FLAGS = RDWR|NOCTTY|NONBLOCK|CLOEXEC };
#define CHECK(c) do { if (!(c)) { perror("PTY FAIL " #c); return 1; } } while (0)
#define ERROR(c,e) ((c) == -1 && *__errno_location() == (e))

static volatile int resized;
static void on_resize(int number) { resized = number; }

// A terminal emulator forks a session leader, opens the slave, and
// expects /dev/tty and foreground job control to refer to that slave.
static int session(const char *path, int automatic) {
    int sid = setsid(), pgid;
    CHECK(sid > 0 && ERROR(open("/dev/tty", FLAGS), 6));
    int s = open(path, automatic ? RDWR : FLAGS);
    CHECK(s >= 0);
    if (!automatic) {
        CHECK(ERROR(open("/dev/tty", FLAGS), 6));
        CHECK(!ioctl(s, 0x540e, 0));
    }
    int tty = open("/dev/tty", FLAGS);
    CHECK(tty >= 0 && !ioctl(tty, 0x540f, &pgid) && pgid == sid);
    CHECK(!ioctl(s, 0x5410, &pgid));
    int other = fork(), status;
    CHECK(other >= 0);
    if (!other) {
        _exit(!(setsid() > 0 && ERROR(ioctl(s, 0x540e, 0), 1)
                && ERROR(open("/dev/tty", FLAGS), 6)));
    }
    CHECK(waitpid(other, &status, 0) == other && status == 0);
    // The programs in front learn that the window has a new size.
    unsigned short ws[4] = {0};
    signal(28, on_resize);
    CHECK(write(s, "R", 1) == 1);
    for (int i = 0; i < 200 && !resized; i++) poll(0, 0, 10);
    CHECK(resized == 28 && !ioctl(s, 0x5413, ws) && ws[0] == 12 && ws[1] == 34);
    CHECK(!close(tty) && !close(s));
    return 0;
}

static int check(void) {
    char path[64], buf[128];
    int m = posix_openpt(FLAGS);
    CHECK(m >= 0 && isatty(m) && !grantpt(m));
    CHECK(!ptsname_r(m, path, sizeof(path)));
    CHECK(!access(path, 6));
    unsigned st[64];
    CHECK(statx(-100, path, 0, 0x7ff, st) == 0 && (st[7] & 0170777) == 0020600);
    CHECK(st[32] == 136);
    CHECK(!chown(path, -1, -1) && !chmod(path, 0400));
    CHECK(!statx(-100, path, 0, 0x7ff, st) && (st[7] & 0777) == 0400);
    CHECK(!chmod(path, 0600) && !access(path, 6));
    CHECK(fcntl(m, 1) == 1 && (fcntl(m, 3) & (RDWR|NONBLOCK)) == (RDWR|NONBLOCK));
    int value;
    CHECK(!ioctl(m, 0x80045439UL, &value) && value == 1);
    // musl's openpty passes the request as a signed int. The kernel reads 32 bits
    // of it, and still tells an unknown request and the wrong side apart.
    if (sizeof(long) == 8) {
        int number = -1, extended = -2;
        CHECK(!ioctl(m, 0x80045430UL, &number) && number >= 0);
        CHECK(!ioctl(m, ~0UL << 32 | 0x80045430UL, &extended) && extended == number);
        CHECK(ERROR(ioctl(m, ~0UL << 32 | 0x800454ffUL, &extended), 25));
    }
    CHECK(ERROR(open(path, FLAGS), 5));
    CHECK(!unlockpt(m) && !ioctl(m, 0x80045439UL, &value) && !value);
    int s = open(path, FLAGS);
    CHECK(s >= 0 && isatty(s));
    if (sizeof(long) == 8) CHECK(ERROR(ioctl(s, ~0UL << 32 | 0x80045430UL, &value), 25));
    CHECK(ERROR(read(s, buf, sizeof(buf)), 11));
    CHECK(ERROR(read(m, buf, sizeof(buf)), 11));
    // VTE requests packet mode before unlocking. Verify control and data
    // are distinct, even with multiple reads and duplicated master fds.
    int on = 1, off = 0;
    CHECK(!ioctl(m, 0x80045438UL, &value) && !value);
    CHECK(!ioctl(m, 0x5420, &on));
    int dupmaster = dup(m);
    CHECK(dupmaster >= 0 && !ioctl(dupmaster, 0x80045438UL, &value) && value);
    CHECK(ERROR(read(m, buf, sizeof(buf)), 11));
    CHECK(write(s, "xy", 2) == 2);
    CHECK(read(m, buf, 1) == 1 && !buf[0]);
    CHECK(read(m, buf, 2) == 2 && !buf[0] && buf[1] == 'x');
    CHECK(read(dupmaster, buf, 2) == 2 && !buf[0] && buf[1] == 'y');
    unsigned original[9];
    CHECK(!ioctl(s, 0x5401, original));
    original[0] &= ~0x400U;
    CHECK(!ioctl(s, 0x5402, original));
    struct pollfd pri = {m, 3, 0};
    CHECK(poll(&pri, 1, 200) == 1 && (pri.revents & 3) == 3);
    CHECK(read(m, buf, sizeof(buf)) == 1 && buf[0] == 0x10);
    original[0] |= 0x400;
    CHECK(!ioctl(s, 0x5402, original));
    CHECK(read(m, buf, sizeof(buf)) == 1 && buf[0] == 0x20);
    CHECK(!ioctl(dupmaster, 0x5420, &off) && !close(dupmaster));
    CHECK(!ioctl(m, 0x80045438UL, &value) && !value);
    CHECK(write(m, "ab\177c\r", 5) == 5);
    CHECK(!ioctl(s, 0x541b, &value) && value == 3);
    CHECK(read(s, buf, sizeof(buf)) == 3 && buf[0] == 'a' && buf[1] == 'c' && buf[2] == '\n');
    CHECK(read(m, buf, sizeof(buf)) == 8); // canonical erase and echo
    CHECK(write(s, "X\n", 2) == 2);
    CHECK(read(m, buf, sizeof(buf)) == 3 && buf[0] == 'X' && buf[1] == '\r' && buf[2] == '\n');
    unsigned short ws[4] = {35, 101, 0, 0};
    CHECK(!ioctl(m, 0x5414, ws));
    ws[0] = ws[1] = 0;
    CHECK(!ioctl(s, 0x5413, ws) && ws[0] == 35 && ws[1] == 101);
    unsigned term[9];
    CHECK(!ioctl(s, 0x5401, term));
    term[0] = term[1] = term[3] = 0;
    CHECK(!ioctl(s, 0x5402, term));
    CHECK(write(m, "\r", 1) == 1 && read(s, buf, sizeof(buf)) == 1 && buf[0] == '\r');
    CHECK(ERROR(read(m, buf, sizeof(buf)), 11));
    int peer = ioctl(m, 0x5441, FLAGS);
    CHECK(peer >= 0 && !close(s));
    int copy = dup(m);
    CHECK(copy >= 0 && !close(m));
    int child = fork();
    CHECK(child >= 0);
    if (!child) {
        close(copy);
        _exit(write(peer, "OK", 2) != 2);
    }
    int status;
    CHECK(!close(peer) && waitpid(child, &status, 0) == child && status == 0);
    struct pollfd p = {copy, 1, 0};
    CHECK(poll(&p, 1, 200) == 1 && (p.revents & 17) == 17);
    CHECK(read(copy, buf, sizeof(buf)) == 2 && buf[0] == 'O' && buf[1] == 'K');
    CHECK(ERROR(read(copy, buf, sizeof(buf)), 5));
    s = open(path, FLAGS);
    CHECK(s >= 0 && !close(copy));
    CHECK(read(s, buf, sizeof(buf)) == 0 && ERROR(write(s, "!", 1), 5));
    CHECK(ERROR(open(path, FLAGS), 2) && !close(s));
    for (int automatic = 0; automatic <= 1; automatic++) {
        m = posix_openpt(FLAGS);
        CHECK(m >= 0 && !grantpt(m) && !unlockpt(m));
        CHECK(!ptsname_r(m, path, sizeof(path)));
        child = fork();
        CHECK(child >= 0);
        if (!child) _exit(session(path, automatic));
        p = (struct pollfd){m, 1, 0};
        CHECK(poll(&p, 1, 5000) == 1 && read(m, buf, 1) == 1 && buf[0] == 'R');
        unsigned short size[4] = {12, 34, 0, 0};
        CHECK(!ioctl(m, 0x5414, size));
        CHECK(waitpid(child, &status, 0) == child && status == 0);
        CHECK(!close(m));
    }
    // Repeated allocate/close must not consume the bounded PTY table.
    for (int i = 0; i < 80; ++i) {
        m = open("/dev/pts/ptmx", FLAGS);
        CHECK(m >= 0 && !close(m));
    }
    puts("LXE_PTMX_OK");
    return 0;
}

#ifdef __i386__
__attribute__((force_align_arg_pointer)) void _start(void) { exit(check()); }
#else
int main(void) { return check(); }
#endif
