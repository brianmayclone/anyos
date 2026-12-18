// SPDX-License-Identifier: MIT
// Keep this independent of host multilib headers.
struct iovec { void *base; __SIZE_TYPE__ len; };
struct pollfd { int fd; short events, revents; };
extern int puts(const char *);
extern int pipe2(int *, int);
extern int close(int), dup(int), fork(void), waitpid(int, int *, int);
extern int fcntl(int, int, ...), ioctl(int, unsigned long, ...);
extern int poll(struct pollfd *, unsigned long, int);
extern long read(int, void *, __SIZE_TYPE__), write(int, const void *, __SIZE_TYPE__);
extern long readv(int, const struct iovec *, int), writev(int, const struct iovec *, int);
extern int *__errno_location(void);
extern void _exit(int) __attribute__((noreturn));
extern void exit(int) __attribute__((noreturn));
enum { direct = 0x4000, cloexec = 0x80000, nonblock = 0x800, pipe_buf = 4096 };

static int check(void) {
    int pair[2] = {-1, -1}, n;
    if (pipe2(pair, direct | 1) != -1 || *__errno_location() != 22 ||
        pair[0] != -1 || pair[1] != -1)
        return 1;
    if (pipe2(pair, direct | nonblock | cloexec))
        return 2;
    int r = pair[0], w = pair[1];
    if (fcntl(r, 1) != 1 || fcntl(w, 1) != 1 || fcntl(r, 3) != nonblock ||
        fcntl(w, 3) != (direct | nonblock | 1))
        return 3;
    char buf[pipe_buf + 1] = {0};
    struct pollfd p = { r, 1, 0 };
    if (write(w, "", 0) || poll(&p, 1, 0) || read(r, buf, 1) != -1 ||
        *__errno_location() != 11)
        return 4;
    if (write(w, "abcdef", 6) != 6 || write(w, "XY", 2) != 2 ||
        ioctl(r, 0x541b, &n) || n != 8 || read(r, buf, 2) != 2 ||
        buf[0] != 'a' || buf[1] != 'b' || ioctl(r, 0x541b, &n) || n != 2 ||
        read(r, buf, sizeof buf) != 2 || buf[0] != 'X' || buf[1] != 'Y')
        return 5;
    struct iovec iov[] = {{"AB", 2}, {"CDE", 3}};
    struct iovec out[] = {{buf, 1}, {buf + 2, 4}};
    if (writev(w, iov, 2) != 5 || write(w, "Z", 1) != 1 ||
        readv(r, out, 2) != 5 || buf[0] != 'A' || buf[2] != 'B' || buf[5] != 'E' ||
        read(r, buf, sizeof buf) != 1 || buf[0] != 'Z')
        return 6;
    // Fill the bounded queue without a reader, then drain every intact
    // record before checking EOF. A zero-byte read must not consume one.
    int full = 0;
    while (write(w, buf, pipe_buf) == pipe_buf && ++full <= 256) {}
    if (!full || full > 256 || *__errno_location() != 11 ||
        read(r, buf, 0) || poll(&p, 1, 0) != 1 || p.revents != 1)
        return 11;
    while (full-- > 0)
        if (read(r, buf, sizeof buf) != pipe_buf)
            return 12;
    if (close(w) || read(r, buf, sizeof buf) || close(r))
        return 7;

    // Test the launcher's flags, descriptor inheritance and packet-sized
    // splitting without assuming a particular total pipe capacity.
    if (pipe2(pair, direct | cloexec))
        return 8;
    int child = fork(), status;
    if (!child) {
        close(pair[0]);
        int copy = dup(pair[1]);
        close(pair[1]);
        buf[0] = 'q';
        buf[pipe_buf] = 'z';
        _exit(copy < 0 || fcntl(copy, 1) || !(fcntl(copy, 3) & direct) ||
              write(copy, buf, sizeof buf) != (long)sizeof buf);
    }
    if (child < 0 || close(pair[1]) || read(pair[0], buf, sizeof buf) != pipe_buf ||
        buf[0] != 'q' || read(pair[0], buf, sizeof buf) != 1 || buf[0] != 'z' ||
        waitpid(child, &status, 0) != child || status || read(pair[0], buf, 1) ||
        close(pair[0]))
        return 9;
    if (pipe2(pair, 0) || write(pair[1], "ab", 2) != 2 || read(pair[0], buf, 1) != 1 ||
        buf[0] != 'a' || read(pair[0], buf, 1) != 1 || buf[0] != 'b' ||
        close(pair[0]) || close(pair[1]))
        return 10;
    puts("LXE_PACKET_OK");
    return 0;
}

#ifdef __i386__
__attribute__((force_align_arg_pointer)) void _start(void) { exit(check()); }
#else
int main(void) { return check(); }
#endif
