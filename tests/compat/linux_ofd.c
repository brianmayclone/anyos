// SPDX-License-Identifier: MIT
// Raw x86-64 fcntl and i386 fcntl64 have different off_t alignment.
extern int puts(const char *);
extern int getpid(void);
extern int snprintf(char *, __SIZE_TYPE__, const char *, ...);
extern long syscall(long, ...);
extern int *__errno_location(void);
extern int open(const char *, int, ...);
extern int close(int);
extern int dup(int);
extern int unlink(const char *);
extern int fork(void);
extern int pipe(int *);
extern long read(int, void *, __SIZE_TYPE__);
extern long write(int, const void *, __SIZE_TYPE__);
extern int usleep(unsigned);
extern int waitpid(int, int *, int);
extern void _exit(int) __attribute__((noreturn));
extern void exit(int) __attribute__((noreturn));

#ifdef __i386__
enum { fcntl_nr = 221 };
#else
enum { fcntl_nr = 72 };
#endif
enum { query = 36, set = 37, wait_set = 38, shared = 0, exclusive = 1, unlock = 2,
       ebadf = 9, eagain = 11, einval = 22 };

struct record { short type, whence; long long start, len; int pid; };

static int lock(int fd, int cmd, short type, long long start, long long len) {
    struct record r = { type, 0, start, len, 0 };
    return syscall(fcntl_nr, fd, cmd, &r);
}

static int check(void) {
    char path[64];
    snprintf(path, sizeof path, "/tmp/lxe-ofd-%d", getpid());
    int a = open(path, 0xc2, 0600);
    int b = open(path, 2);
    int c = open(path, 0);
    if (a < 0 || b < 0 || c < 0)
        return 1;
    if (lock(a, set, shared, 0, 0) || lock(b, set, shared, 0, 0))
        return 2;
    if (lock(a, set, exclusive, 0, 0) != -1 || *__errno_location() != eagain)
        return 3;
    if (lock(c, set, exclusive, 0, 0) != -1 || *__errno_location() != ebadf || close(c))
        return 4;
    if (lock(b, set, unlock, 0, 0) || lock(a, set, unlock, 40, -20) ||
        lock(b, set, exclusive, 20, 20))
        return 5;
    struct record r = { exclusive, 0, 32, 1, 0 };
    if (syscall(fcntl_nr, a, query, &r) || r.type != exclusive || r.pid != -1 ||
        r.start != 20 || r.len != 20 || r.whence != 0)
        return 6;
    if (lock(b, set, exclusive, 19, 1) != -1 || *__errno_location() != eagain ||
        lock(b, set, exclusive, 40, 1) != -1 || *__errno_location() != eagain)
        return 7;
    // Replace both adjacent intervals and check through an independent FD.
    if (lock(b, set, unlock, 0, 0) || lock(a, set, shared, 20, 20))
        return 8;
    r = (struct record){ exclusive, 0, 1LL << 33, 1, 0 };
    if (syscall(fcntl_nr, b, query, &r) || r.type != shared || r.start || r.len)
        return 9;
    if (lock(a, set, shared, -1, 1) != -1 || *__errno_location() != einval)
        return 10;
    int copy = dup(a);
    if (copy < 0 || close(a) || lock(b, set, exclusive, 0, 0) != -1 ||
        *__errno_location() != eagain || lock(copy, set, exclusive, 0, 0))
        return 11;
    int ready[2];
    if (pipe(ready))
        return 12;
    int pid = fork(), status;
    if (pid == 0) {
        if (close(ready[0]) || lock(copy, set, exclusive, 0, 0) || close(copy) ||
            lock(b, set, shared, 0, 0) != -1 || *__errno_location() != eagain ||
            write(ready[1], "W", 1) != 1 || close(ready[1]))
            _exit(1);
        _exit(lock(b, wait_set, shared, 0, 0) || close(b));
    }
    char marker;
    if (pid < 0 || close(ready[1]) || read(ready[0], &marker, 1) != 1 ||
        marker != 'W' || close(ready[0]))
        return 13;
    // Let the child enter the blocking call while only the parent holds the lock.
    usleep(30000);
    if (close(copy) || waitpid(pid, &status, 0) != pid || status)
        return 14;
    if (lock(b, set, unlock, 0, 0) || close(b) || unlink(path))
        return 15;
    puts("LXE_OFD_OK");
    return 0;
}

#ifdef __i386__
__attribute__((force_align_arg_pointer)) void _start(void) { exit(check()); }
#else
int main(void) { return check(); }
#endif
