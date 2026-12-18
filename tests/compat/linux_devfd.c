// SPDX-License-Identifier: MIT
// Exercise numbered pipe aliases and procfd directory traversal on both ABIs.
extern int puts(const char *);
extern long syscall(long, ...);
extern int open(const char *, int, ...);
extern int openat(int, const char *, int, ...);
extern int close(int);
extern int dup2(int, int);
extern int pipe2(int *, int);
extern int fcntl(int, int, ...);
extern long read(int, void *, __SIZE_TYPE__);
extern long write(int, const void *, __SIZE_TYPE__);
extern long readlink(const char *, char *, __SIZE_TYPE__);
extern int strcmp(const char *, const char *);
extern int getpid(void);
extern int mkdir(const char *, unsigned);
extern int rmdir(const char *);
extern int unlink(const char *);
extern int symlink(const char *, const char *);
extern int snprintf(char *, __SIZE_TYPE__, const char *, ...);
extern int *__errno_location(void);
extern void exit(int) __attribute__((noreturn));

#ifdef __i386__
enum { statx_nr = 383, getdents64_nr = 220, getrlimit_nr = 191, prlimit64_nr = 340 };
#else
enum { statx_nr = 332, getdents64_nr = 217, getrlimit_nr = 97, prlimit64_nr = 302 };
#endif

static int nofile_limit(void) {
    unsigned long native[2] = {0};
    unsigned long long wide[2] = {0};
    // i386 ugetrlimit uses two 32-bit words. prlimit64 uses 64-bit words
    // on either ABI, including when invoked directly by the guest libc.
    if (syscall(getrlimit_nr, 7, native) || syscall(prlimit64_nr, 0, 7, 0, wide) ||
        native[0] != wide[0] || native[1] != wide[1] ||
        native[0] <= 64 || native[0] > native[1] || native[0] > 0x7fffffff)
        return 18;
    int limit = (int)native[0];
    if (dup2(0, limit - 1) != limit - 1 || close(limit - 1))
        return 19;
    if (dup2(0, limit) >= 0 || *__errno_location() != 9) // EBADF
        return 20;
    return 0;
}

static int alias(const char *path, const char *target) {
    char link[64] = {0};
    unsigned short metadata[128] = {0};
    long n = readlink(path, link, sizeof link - 1);
    // Both Linux ABIs put stx_mode at offset 28 and stx_size at offset 40.
    return n > 0 && !strcmp(link, target) &&
           !syscall(statx_nr, -100, path, 0x100, 0x7ff, metadata) &&
           (metadata[14] & 0170000) == 0120000 && metadata[20] == n;
}

static int directory_suffix(int flags) {
    char base[64], name[96];
    snprintf(base, sizeof base, "/tmp/procfd-%d", getpid());
    if (mkdir(base, 0700))
        return 10;
    int dir = open(base, flags | 0x10000);
    snprintf(name, sizeof name, "/proc/self/fd/%d/lib", dir);
    if (dir < 0 || mkdir(name, 0700))
        return 11;
    // Reopen an O_PATH directory for actual enumeration.
    snprintf(name, sizeof name, "/proc/self/fd/%d", dir);
    int readable = open(name, 0x10000);
    char entries[1024];
    if (readable < 0 || syscall(getdents64_nr, readable, entries, sizeof entries) <= 0 ||
        close(readable))
        return 17;
    snprintf(name, sizeof name, "/dev/fd/%d/lib/item", dir);
    int file = open(name, 0xc2, 0600);
    if (file < 0 || write(file, "Q", 1) != 1)
        return 12;
    // A data open through an O_PATH file has an independent offset.
    int handle = open(name, 0x200000);
    snprintf(name, sizeof name, "/proc/self/fd/%d", handle);
    int data = open(name, 0x80000);
    char c;
    if (handle < 0 || data < 0 || open(name, 0x10000) >= 0 || *__errno_location() != 20 ||
        close(handle) || read(data, &c, 1) != 1 || c != 'Q' ||
        fcntl(data, 1) != 1 || close(data))
        return 18;
    char link[96];
    snprintf(link, sizeof link, "%s/lib/held-link", base);
    if (symlink("item", link) || (handle = open(link, 0x220000)) < 0)
        return 19;
    snprintf(name, sizeof name, "/proc/self/fd/%d", handle);
    if (open(name, 0) >= 0 || *__errno_location() != 40 || close(handle) || unlink(link))
        return 20;
    snprintf(name, sizeof name, "/proc/self/fd/%d/child", file);
    if (open(name, 0) >= 0 || *__errno_location() != 20 || close(file))
        return 13;
    int proc = open("/proc/self/fd", 0x10000);
    snprintf(name, sizeof name, "%d/lib/item", dir);
    int item = openat(proc, name, 0);
    if (proc < 0 || item < 0 || read(item, &c, 1) != 1 || c != 'Q' || close(item) || close(proc))
        return 14;
    snprintf(name, sizeof name, "/proc/%d/fd/%d/lib/item", getpid(), dir);
    if (unlink(name))
        return 15;
    snprintf(name, sizeof name, "/proc/self/fd/%d/lib", dir);
    if (rmdir(name) || close(dir) || mkdir(name, 0700) >= 0 || *__errno_location() != 2 || rmdir(base))
        return 16;
    return 0;
}

static int check(void) {
    if (!alias("/dev/fd", "/proc/self/fd") || !alias("/dev/stdin", "/proc/self/fd/0") ||
        !alias("/dev/stdout", "/proc/self/fd/1") || !alias("/dev/stderr", "/proc/self/fd/2"))
        return 1;
    int pair[2];
    if (pipe2(pair, 0) || dup2(pair[0], 62) != 62 || close(pair[0]))
        return 2;
    int dir = open("/dev/fd", 0x10000); // O_DIRECTORY
    int input = openat(dir, "62", 0x80000); // O_CLOEXEC
    if (dir < 0 || input < 0 || fcntl(input, 1) != 1 || close(dir))
        return 3;
    if (open("/dev/fd/62", 0x20000) >= 0 || *__errno_location() != 40) // O_NOFOLLOW
        return 4;
    int direct = open("/dev/fd/62", 0);
    if (direct < 0 || close(62) || open("/dev/fd/62", 0) >= 0 || *__errno_location() != 2)
        return 5;
    int saved = fcntl(1, 0, 3); // F_DUPFD
    if (saved < 0 || dup2(pair[1], 1) != 1 || close(pair[1]))
        return 6;
    int output = open("/dev/stdout", 0x241, 0600); // shell redirect to an existing pipe
    if (output < 0 || dup2(saved, 1) != 1 || close(saved) ||
        write(output, "ab", 2) != 2 || close(output))
        return 7;
    char c;
    if (read(input, &c, 1) != 1 || c != 'a' || read(direct, &c, 1) != 1 || c != 'b' ||
        read(input, &c, 1) != 0 || close(input) || close(direct))
        return 8;
    int rc = nofile_limit();
    if (rc)
        return rc;
    rc = directory_suffix(0);
    return rc ? rc : directory_suffix(0x200000); // O_PATH
}

#ifdef __i386__
__attribute__((force_align_arg_pointer)) void _start(void) {
#else
int main(void) {
#endif
    int result = check();
    if (!result)
        puts("LXE_DEVFD_OK");
    exit(result);
}
