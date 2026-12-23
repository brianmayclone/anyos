// SPDX-License-Identifier: MIT
// No on-disk files. Exercise real pages, file offsets, seals and VMA ownership.
extern int open(const char *, int, ...);
extern long syscall(long, ...);
extern int close(int), dup(int), fcntl(int, int, ...), fork(void), waitpid(int, int *, int);
extern int ftruncate(int, long), fchmod(int, unsigned);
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
enum { memfd_create_nr = 356, execveat_nr = 358 };
#else
enum { memfd_create_nr = 319, execveat_nr = 322 };
#endif
enum { cloexec = 1, allow_sealing = 2, noexec_seal = 8, seal_exec = 32, getfd = 1, add = 1033, get = 1034,
       seal = 1, shrink = 2, grow = 4, seal_write = 8, future = 16,
       ro = 1, rw = 3, shared = 1, private_map = 2,
       eperm = 1, efault = 14, eacces = 13, enomem = 12, ebusy = 16, einval = 22, enospc = 28 };
#define ERRNO (*__errno_location())
#define CHECK(e) do { if (!(e)) { printf("MEMFD FAIL line=%d errno=%d\n", __LINE__, ERRNO); return 1; } } while (0)
#define FAILED ((void *)-1)

// Whether reading there ends a process with SIGSEGV.
static int crashes(const volatile unsigned char *at) {
    int child = fork(), result = 0;
    if (!child) { (void)*at; _exit(0); }
    return child > 0 && waitpid(child, &result, 0) == child && (result & 127) == 11;
}

static int check(void) {
    char name[251] = {0};
    for (int i = 0; i < 250; ++i) name[i] = 'x';
    CHECK(syscall(memfd_create_nr, name, 0) == -1 && ERRNO == einval);
    CHECK(syscall(memfd_create_nr, 0, 0) == -1 && ERRNO == efault);
    CHECK(syscall(memfd_create_nr, "a", 0x80000000u) == -1 && ERRNO == einval);
    // Firefox probes this flag before creating graphics buffers. It implies
    // ALLOW_SEALING even when passed alone.
    int data = syscall(memfd_create_nr, "data", noexec_seal);
    CHECK(data >= 0 && fcntl(data, get) == seal_exec);
    CHECK(fchmod(data, 0777) == -1 && ERRNO == eperm);
    char *empty[] = {0};
    CHECK(syscall(execveat_nr, data, "", empty, empty, 0x1000) == -1 && ERRNO == eacces);
    CHECK(!ftruncate(data, 4096) && !fcntl(data, add, shrink));
    CHECK(fcntl(data, get) == (seal_exec | shrink) && !close(data));
    // Chromium seals the size, then passes a read-only descriptor to a
    // renderer. The renderer must retain both the contents and the seals.
    int buffer = syscall(memfd_create_nr, "buffer", cloexec | allow_sealing | noexec_seal);
    CHECK(buffer >= 0 && !ftruncate(buffer, 4096));
    CHECK(!fcntl(buffer, add, seal | shrink | grow));
    char path[40];
    snprintf(path, sizeof(path), "/proc/self/fd/%d", buffer);
    int renderer = open(path, 0x80000);
    CHECK(renderer >= 0 && (fcntl(renderer, 3) & 3) == 0);
    CHECK(pwrite(buffer, "R", 1, 0) == 1 && !close(buffer));
    CHECK(fcntl(renderer, get) == (seal_exec | seal | shrink | grow));
    unsigned char *page = mmap(0, 4096, ro, shared, renderer, 0);
    CHECK(page != FAILED && *page == 'R' && !close(renderer));
    CHECK(mprotect(page, 4096, rw) == -1 && ERRNO == eacces);
    CHECK(!munmap(page, 4096));
    // .NET reserves the memory for its code without any access. Later it opens
    // pages of it, and writes the code through a second view.
    int code = syscall(memfd_create_nr, "doublemapper", cloexec);
    CHECK(code >= 0 && !ftruncate(code, 16384));
    // Far from everything else, so that it gets page tables of its own.
    unsigned long far_away = sizeof(long) == 8 ? 0x3a6a1f040000ul : 0x50000000ul;
    unsigned char *closed = mmap((void *)far_away, 16384, 0, shared | 0x10, code, 0);
    CHECK(closed == (void *)far_away);
    CHECK(crashes(closed));
    unsigned char *writer = mmap(0, 4096, rw, shared, code, 4096);
    CHECK(writer != FAILED);
    writer[0] = 0xc3; // ret
    CHECK(!mprotect(closed + 4096, 4096, 5) && closed[4096] == 0xc3);
    ((void (*)(void))(closed + 4096))();
    CHECK(!mprotect(closed, 4096, rw) && !closed[0]);
    closed[0] = 'N';
    char seen = 0;
    CHECK(pread(code, &seen, 1, 0) == 1 && seen == 'N');
    CHECK(crashes(closed + 8192));
    int reserved = fork(), result = -1;
    CHECK(reserved >= 0);
    if (!reserved) _exit(!mprotect(closed + 8192, 4096, rw) && (closed[8192] = 7) == 7 ? 0 : 1);
    CHECK(waitpid(reserved, &result, 0) == reserved && !result);
    CHECK(pread(code, &seen, 1, 8192) == 1 && seen == 7);
    CHECK(!munmap(writer, 4096) && !munmap(closed, 16384) && !close(code));
    int plain = syscall(memfd_create_nr, "lxe", 0);
    CHECK(plain >= 0 && !fcntl(plain, getfd) && fcntl(plain, get) == seal);
    CHECK(fcntl(plain, add, grow) == -1 && ERRNO == eperm);
    int fd = syscall(memfd_create_nr, "lxe", cloexec | allow_sealing);
    CHECK(fd >= 0 && fcntl(fd, getfd) == 1 && !fcntl(fd, get));
    char target[64] = {0};
    snprintf(path, sizeof(path), "/proc/self/fd/%d", fd);
    CHECK(readlink(path, target, sizeof(target)-1) > 0 && !strcmp(target, "/memfd:lxe (deleted)"));
    CHECK(fcntl(fd, add, 0x80000000u) == -1 && ERRNO == einval);
    // Mesa's Vulkan driver reserves 1 GiB and uses the beginning. Only what is
    // used counts towards the limit.
    char far = 1;
    CHECK(!ftruncate(fd, 1L << 30) && lseek(fd, 0, 2) == 1L << 30 && !lseek(fd, 0, 0));
    CHECK(pread(fd, &far, 1, (1L << 30) - 1) == 1 && !far);
    CHECK(pwrite(fd, "x", 1, 129L << 20) == -1 && ERRNO == enospc);
    CHECK(mmap(0, 4096, rw, shared, fd, 129L << 20) == FAILED && ERRNO == enomem);
    unsigned char *start = mmap(0, 8192, rw, shared, fd, 0);
    CHECK(start != FAILED && !start[4096]);
    start[4096] = 'S';
    CHECK(ftruncate(fd, 4096) == -1 && ERRNO == ebusy);
    CHECK(pread(fd, &far, 1, 4096) == 1 && far == 'S' && !munmap(start, 8192));
    CHECK(!ftruncate(fd, 0) && !lseek(fd, 0, 2));
    CHECK(write(fd, "a", 1) == 1 && pwrite(fd, "bc", 2, 4095) == 2);
    CHECK(lseek(fd, 0, 1) == 1 && lseek(fd, 0, 2) == 4097 && lseek(plain, 0, 2) == 0);
    CHECK(!close(plain));
    char bytes[2] = {};
    // A renderer receives an independent, read-only view of the same inode.
    int reader = open(path, 0x80000); // O_RDONLY | O_CLOEXEC
    CHECK(reader >= 0 && fcntl(reader, getfd) == 1 && (fcntl(reader, 3) & 3) == 0);
    CHECK((fcntl(fd, 3) & 3) == 2 && read(reader, bytes, 1) == 1 && bytes[0] == 'a');
    CHECK(lseek(fd, 0, 1) == 4097 && write(reader, "x", 1) == -1);
    CHECK(mmap(0, 4096, rw, shared, reader, 0) == FAILED && ERRNO == eacces);
    CHECK(!close(reader));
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
