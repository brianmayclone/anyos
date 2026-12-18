// SPDX-License-Identifier: MIT
// Exercise the numbered pipes used by Bash process substitution on both ABIs.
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
extern int *__errno_location(void);
extern void exit(int) __attribute__((noreturn));

#ifdef __i386__
enum { statx_nr = 383 };
#else
enum { statx_nr = 332 };
#endif

static int alias(const char *path, const char *target) {
    char link[64] = {0};
    unsigned short metadata[128] = {0};
    long n = readlink(path, link, sizeof link - 1);
    // Both Linux ABIs put stx_mode at offset 28 and stx_size at offset 40.
    return n > 0 && !strcmp(link, target) &&
           !syscall(statx_nr, -100, path, 0x100, 0x7ff, metadata) &&
           (metadata[14] & 0170000) == 0120000 && metadata[20] == n;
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
    return 0;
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
