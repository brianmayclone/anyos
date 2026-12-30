// SPDX-License-Identifier: MIT
// Linux x86-64 openat2. An unsupported resolution policy must fail closed.
#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <linux/openat2.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <sys/syscall.h>
#include <unistd.h>

_Static_assert(SYS_openat2 == 437 && sizeof(struct open_how) == 24, "openat2 ABI");
static int failed;
#define check(x) do { if (!(x)) { printf("linux_openat2: FAIL line %d: %s\n", __LINE__, #x); failed = 1; } } while (0)

static int request(int dir, const char *path, const void *how, size_t size) {
    return syscall(SYS_openat2, dir, path, how, size);
}

static void reject(int dir, const char *path, const void *how, size_t size,
                   int expected, int line) {
    int fd = request(dir, path, how, size);
    int error = fd < 0 ? errno : 0;
    if (fd >= 0) close(fd);
    if (fd != -1 || error != expected) {
        printf("linux_openat2: FAIL line %d fd=%d errno=%d expected=%d\n",
               line, fd, error, expected);
        failed = 1;
    }
}
#define expect(d, p, h, n, e) reject(d, p, h, n, e, __LINE__)
#define policy(d, p, r, e) reject(d, p, &(struct open_how){.resolve = r}, sizeof(struct open_how), lxe ? ENOSYS : (e), __LINE__)

int main(int argc, char **argv) {
    int lxe = argc == 2 && !strcmp(argv[1], "--lxe");
    if (argc != 1 && !lxe) return 2;
    char name[] = "/tmp/openat2-XXXXXX";
    if (!mkdtemp(name)) { perror("mkdtemp"); return 1; }
    int dir = open(name, O_RDONLY | O_DIRECTORY);
    if (dir < 0) { perror("directory"); rmdir(name); return 1; }

    struct open_how how = {.flags = O_RDWR | O_CREAT | O_EXCL | O_CLOEXEC, .mode = 0600};
    mode_t mask = umask(0);
    int file = request(dir, "data", &how, sizeof how);
    umask(mask);
    check(file >= 0);
    if (file >= 0) {
        struct stat st;
        check(fstat(file, &st) == 0 && S_ISREG(st.st_mode) && (st.st_mode & 0777) == 0600);
        int flags = fcntl(file, F_GETFD);
        check(flags >= 0 && (flags & FD_CLOEXEC));
        check(write(file, "abc", 3) == 3);
        expect(dir, "data", &how, sizeof how, EEXIST);
        check(close(file) == 0);
    }

    struct { struct open_how how; unsigned char extra[16]; } ext = {0};
    file = request(dir, "data", &ext, sizeof ext);
    check(file >= 0);
    if (file >= 0) {
        char buf[3];
        check(read(file, buf, sizeof buf) == 3 && !memcmp(buf, "abc", 3));
        check(close(file) == 0);
    }
    ext.extra[15] = 1;
    expect(dir, "data", &ext, sizeof ext, E2BIG);
    expect(dir, "data", &ext, sizeof how - 1, EINVAL);
    expect(dir, "data", NULL, sizeof how, EFAULT);
    static const unsigned char oversized[4097];
    expect(dir, "data", oversized, sizeof oversized, E2BIG);

    how = (struct open_how){0};
    expect(-1, "data", &how, sizeof how, EBADF);
    expect(dir, "missing", &how, sizeof how, ENOENT);
    how.flags = UINT64_C(1) << 63;
    expect(dir, "data", &how, sizeof how, EINVAL);
    how.flags = 3;
    if (lxe) {
        expect(dir, "data", &how, sizeof how, ENOSYS);
    } else {
        int restricted = request(dir, "data", &how, sizeof how);
        check(restricted >= 0);
        if (restricted >= 0) {
            char c;
            check(read(restricted, &c, 1) == -1 && errno == EBADF);
            check(write(restricted, "x", 1) == -1 && errno == EBADF);
            check(close(restricted) == 0);
        }
    }
    how.flags = O_TMPFILE | O_RDONLY;
    expect(dir, ".", &how, sizeof how, EINVAL);
    how.flags = (O_TMPFILE & ~O_DIRECTORY) | O_RDWR;
    expect(dir, ".", &how, sizeof how, EINVAL);
    if (lxe) {
        how.flags = O_TMPFILE | O_RDWR;
        expect(dir, ".", &how, sizeof how, ENOSYS);
    }
    how.flags = O_PATH | O_RDWR;
    expect(dir, "data", &how, sizeof how, EINVAL);
    how.flags = O_RDONLY;
    how.mode = 0600;
    expect(dir, "data", &how, sizeof how, EINVAL);
    how.flags = O_CREAT | O_WRONLY;
    how.mode = 010000;
    expect(dir, "invalid", &how, sizeof how, EINVAL);
    how.mode = UINT64_C(1) << 32;
    expect(dir, "invalid", &how, sizeof how, EINVAL);
    struct stat st;
    check(fstatat(dir, "invalid", &st, 0) == -1 && errno == ENOENT);
    how = (struct open_how){.resolve = UINT64_C(1) << 63};
    expect(dir, "data", &how, sizeof how, EINVAL);
    how.resolve = RESOLVE_IN_ROOT | RESOLVE_BENEATH;
    expect(dir, "data", &how, sizeof how, EINVAL);

    check(mkdirat(dir, "sub", 0700) == 0);
    int sub = openat(dir, "sub", O_DIRECTORY | O_RDONLY);
    check(sub >= 0);
    if (sub >= 0) {
        check(symlinkat("../data", sub, "alias") == 0);
        policy(sub, "../data", RESOLVE_BENEATH, EXDEV);
        policy(sub, "alias", RESOLVE_BENEATH, EXDEV);
        policy(sub, "../data", RESOLVE_IN_ROOT, ENOENT);
        policy(sub, "alias", RESOLVE_NO_SYMLINKS, ELOOP);
        check(unlinkat(sub, "alias", 0) == 0);
        check(close(sub) == 0);
    }
    policy(dir, "/proc/self/status", RESOLVE_NO_XDEV, EXDEV);
    char proc[64];
    snprintf(proc, sizeof proc, "/proc/self/fd/%d", dir);
    policy(dir, proc, RESOLVE_NO_MAGICLINKS, ELOOP);

    // The Debian browser probe asks for the root of the supplied directory.
    how = (struct open_how){.flags = O_PATH, .resolve = RESOLVE_IN_ROOT | RESOLVE_NO_MAGICLINKS};
    if (lxe) {
        expect(dir, "/", &how, sizeof how, ENOSYS);
    } else {
        struct stat root;
        int fd = request(dir, "/", &how, sizeof how);
        check(fd >= 0);
        if (fd >= 0) {
            check(fstat(fd, &root) == 0 && fstat(dir, &st) == 0 &&
                  root.st_dev == st.st_dev && root.st_ino == st.st_ino);
            check(close(fd) == 0);
        }
    }
    how = (struct open_how){.flags = O_CREAT | O_WRONLY, .mode = 0600, .resolve = RESOLVE_BENEATH};
    int child = openat(dir, "sub", O_DIRECTORY | O_RDONLY);
    check(child >= 0);
    if (child >= 0) {
        expect(child, "../invalid", &how, sizeof how, lxe ? ENOSYS : EXDEV);
        check(fstatat(dir, "invalid", &st, 0) == -1 && errno == ENOENT);
        check(close(child) == 0);
    }

    check(unlinkat(dir, "sub", AT_REMOVEDIR) == 0);
    check(unlinkat(dir, "data", 0) == 0);
    check(close(dir) == 0);
    check(rmdir(name) == 0);
    puts(failed ? "linux_openat2: FAIL" : "linux_openat2: PASS");
    return failed;
}
