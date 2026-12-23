// SPDX-License-Identifier: MIT
// Both i386 layouts of struct flock, without a C library.
static int call(int nr, int a, int b, int c) {
    int r;
    __asm__ volatile("int $0x80" : "=a"(r) : "a"(nr), "b"(a), "c"(b), "d"(c) : "memory");
    return r;
}
struct narrow { short type, whence; int start, len, pid; };
struct wide { short type, whence; long long start, len; int pid; } __attribute__((packed, aligned(4)));
enum { EXIT = 1, FORK, READ, WRITE, OPEN, CLOSE, WAITPID, UNLINK = 10, GETPID = 20, FCNTL = 55, FCNTL64 = 221 };

static int child_check(int fd, int parent) {
    struct narrow n = {1, 0, 0, 0, 0};
    if (call(FCNTL, fd, 5, (int)&n) || n.type != 1 || n.start != 10 || n.len != 5 || n.pid != parent) return 2;
    n = (struct narrow){1, 0, 12, 1, 0};
    if (call(FCNTL, fd, 6, (int)&n) != -11) return 3;
    struct wide w = {1, 0, 0x100000000LL, 0, 0};
    if (call(FCNTL64, fd, 12, (int)&w) || w.type != 0 || w.start != 0x100000005LL || w.len != 7 || w.pid != parent) return 4;
    w.type = 1; // the query stored the type of the lock it found
    if (call(FCNTL64, fd, 13, (int)&w) != -11) return 5;
    n = (struct narrow){1, 0, 0, 10, 0};
    return call(FCNTL, fd, 7, (int)&n) ? 6 : 0;
}

void _start(void) {
    static const char path[] = "/var/tmp/record_lock32", pass[] = "linux_record_lock32: PASS\n";
    static char fail[] = "linux_record_lock32: FAIL 0\n";
    int code = 1, status = 0, fd = call(OPEN, (int)path, 02 | 0100 | 01000, 0644);
    struct narrow n = {1, 0, 10, 5, 0};
    struct wide w = {0, 0, 0x100000005LL, 7, 0};
    if (fd >= 0 && !call(FCNTL, fd, 6, (int)&n) && !call(FCNTL64, fd, 14, (int)&w)) {
        int parent = call(GETPID, 0, 0, 0), child = call(FORK, 0, 0, 0);
        if (!child) call(EXIT, child_check(fd, parent), 0, 0);
        while (call(WAITPID, child, (int)&status, 0) == -4) {}
        code = status >> 8 | (status & 127);
    }
    call(UNLINK, (int)path, 0, 0);
    fail[26] = '0' + code;
    if (code) call(WRITE, 1, (int)fail, sizeof fail - 1);
    else call(WRITE, 1, (int)pass, sizeof pass - 1);
    call(EXIT, code != 0, 0, 0);
    for (;;) {}
}
