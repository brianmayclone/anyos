// SPDX-License-Identifier: MIT
// No on-disk files. Exercise real pages, file offsets, seals and VMA ownership.
extern long syscall(long, ...);
extern int close(int), dup(int), fcntl(int, int, ...), fork(void), waitpid(int, int *, int);
extern int ftruncate(int, long);
extern long lseek(int, long, int);
extern long write(int, const void *, unsigned long), read(int, void *, unsigned long);
extern long pwrite(int, const void *, unsigned long, long), pread(int, void *, unsigned long, long);
extern long readlink(const char *, char *, unsigned long);
extern void *mmap(void *, unsigned long, int, int, int, long);
extern int munmap(void *, unsigned long), mprotect(void *, unsigned long, int);
extern int *__errno_location(void);
extern int printf(const char *, ...), snprintf(char *, unsigned long, const char *, ...);
extern int strcmp(const char *, const char *), puts(const char *);
extern void exit(int) __attribute__((noreturn));
extern void _exit(int) __attribute__((noreturn));

#ifdef __i386__
enum { memfd_create_nr = 356 };
#else
enum { memfd_create_nr = 319 };
#endif
enum { cloexec = 1, allow_sealing = 2, getfd = 1, add = 1033, get = 1034,
       seal = 1, shrink = 2, grow = 4, seal_write = 8, future = 16,
       ro = 1, rw = 3, shared = 1, private_map = 2,
       eperm = 1, efault = 14, eacces = 13, ebusy = 16, einval = 22, enospc = 28 };
#define ERRNO (*__errno_location())
#define CHECK(e) do { if (!(e)) { printf("MEMFD FAIL line=%d errno=%d\n", __LINE__, ERRNO); return 1; } } while (0)
#define FAILED ((void *)-1)

static int check(void) {
    char name[251] = {0};
    for (int i = 0; i < 250; ++i) name[i] = 'x';
    CHECK(syscall(memfd_create_nr, name, 0) == -1 && ERRNO == einval);
    CHECK(syscall(memfd_create_nr, 0, 0) == -1 && ERRNO == efault);
    CHECK(syscall(memfd_create_nr, "a", 0x80000000u) == -1 && ERRNO == einval);
    int plain = syscall(memfd_create_nr, "lxe", 0);
    CHECK(plain >= 0 && !fcntl(plain, getfd) && fcntl(plain, get) == seal);
    CHECK(fcntl(plain, add, grow) == -1 && ERRNO == eperm);
    int fd = syscall(memfd_create_nr, "lxe", cloexec | allow_sealing);
    CHECK(fd >= 0 && fcntl(fd, getfd) == 1 && !fcntl(fd, get));
    char path[40], target[64] = {0};
    snprintf(path, sizeof(path), "/proc/self/fd/%d", fd);
    CHECK(readlink(path, target, sizeof(target)-1) > 0 && !strcmp(target, "/memfd:lxe (deleted)"));
    CHECK(fcntl(fd, add, 0x80000000u) == -1 && ERRNO == einval);
    CHECK(ftruncate(fd, 129L << 20) == -1 && ERRNO == enospc);
    CHECK(write(fd, "a", 1) == 1 && pwrite(fd, "bc", 2, 4095) == 2);
    CHECK(lseek(fd, 0, 1) == 1 && lseek(fd, 0, 2) == 4097 && lseek(plain, 0, 2) == 0);
    CHECK(!close(plain));
    char bytes[2] = {};
    CHECK(pread(fd, bytes, 2, 4095) == 2 && bytes[0] == 'b' && bytes[1] == 'c');
    CHECK(!ftruncate(fd, 2) && !ftruncate(fd, 8192));
    unsigned char *view = mmap(0, 8192, rw, shared, fd, 0);
    CHECK(view != FAILED && view[0] == 'a' && !view[1] && !view[4095] && !view[4096]);
    int other = dup(fd);
    CHECK(other >= 0 && fcntl(other, add, seal_write | grow) == -1 && ERRNO == ebusy && !fcntl(fd, get));
    CHECK(!fcntl(other, add, future | grow | shrink));
    CHECK(write(fd, "x", 1) == -1 && ERRNO == eperm);
    CHECK(pwrite(fd, "x", 1, 0) == -1 && ERRNO == eperm);
    CHECK(ftruncate(fd, 0) == -1 && ERRNO == eperm);
    CHECK(ftruncate(fd, 8193) == -1 && ERRNO == eperm);
    CHECK(mmap(0, 4096, rw, shared, fd, 0) == FAILED && ERRNO == eperm);
    unsigned char *snapshot = mmap(0, 4096, rw, private_map, fd, 0);
    CHECK(snapshot != FAILED && snapshot[0] == 'a');
    snapshot[0] = 'X';
    CHECK(view[0] == 'a' && !munmap(snapshot, 4096));
    int pid = fork(), status;
    CHECK(pid >= 0);
    if (!pid) {
        view[0] = 'Y';
        _exit(fcntl(other, get) != (future | grow | shrink));
    }
    CHECK(waitpid(pid, &status, 0) == pid && !status && view[0] == 'Y');
    CHECK(pread(fd, bytes, 1, 0) == 1 && bytes[0] == 'Y' && !munmap(view, 8192));
    CHECK(!fcntl(fd, add, seal | seal_write) && fcntl(other, get) == 31);
    CHECK(fcntl(other, add, seal_write) == -1 && ERRNO == eperm);
    view = mmap(0, 4096, ro, shared, other, 0);
    CHECK(view != FAILED && mprotect(view, 4096, rw) == -1 && ERRNO == eacces);
    CHECK(!close(fd) && !close(other) && view[0] == 'Y' && !munmap(view, 4096));
    puts("LXE_MEMFD_OK");
    return 0;
}

#ifdef __i386__
__attribute__((force_align_arg_pointer)) void _start(void) { exit(check()); }
#else
int main(void) { return check(); }
#endif
