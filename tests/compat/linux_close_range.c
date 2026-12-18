// SPDX-License-Identifier: MIT
// Check close_range across holes and a real exec on both Linux x86 ABIs.
extern int puts(const char *);
extern int strcmp(const char *, const char *);
extern long syscall(long, ...);
extern int *__errno_location(void);
extern int close(int);
extern int open(const char *, int, ...);
extern int dup(int);
extern int dup2(int, int);
extern int fork(void);
extern int getpid(void);
extern int snprintf(char *, __SIZE_TYPE__, const char *, ...);
extern int waitpid(int, int *, int);
extern void _exit(int) __attribute__((noreturn));
struct pollfd { int fd; short events, revents; };
extern int poll(struct pollfd *, unsigned long, int);
extern int fcntl(int, int, ...);
extern int execve(const char *, char *const *, char *const *);
extern int pthread_create(unsigned long *, const void *, void *(*)(void *), void *);
extern int pthread_join(unsigned long, void **);
extern void exit(int) __attribute__((noreturn));

enum { close_range_nr = 436, unshare = 2, cloexec = 4, getfd = 1,
       ebadf = 9, einval = 22, eopnotsupp = 95 };

static int closed(int fd) {
    return fcntl(fd, getfd) == -1 && *__errno_location() == ebadf;
}

static void *peer(void *token) {
    // When the kernel cannot detach a shared table it must reject the
    // request before changing any descriptors in the caller or its peers.
    if (!syscall(close_range_nr, 60u, 60u, unshare))
        return closed(60) ? token : 0;
    return *__errno_location() == eopnotsupp && !fcntl(60, getfd) ? token : 0;
}

static int check(char *arg) {
    if (!strcmp(arg, "after-exec")) {
        if (fcntl(60, getfd) || !closed(61) || !closed(64) || !closed(255) ||
            !closed(512) || !closed(1023) || close(60))
            return 1;
        puts("LXE_CLOSE_RANGE_OK");
        return 0;
    }
    for (int i = 60; i <= 64; ++i)
        if (dup2(1, i) != i)
            return 2;
    if (dup2(1, 255) != 255 || dup2(1, 1023) != 1023 ||
        fcntl(1, 0, 512) != 512 || close(63))
        return 3;
    // The child owns an independent copy of the high descriptors. Exhaust
    // it using aliases, without consuming the system-wide open file table.
    int pid = fork(), status;
    if (pid < 0) return 9;
    if (!pid) {
        if (fcntl(512, getfd) || fcntl(1023, getfd)) _exit(10);
        struct pollfd high = {1023, 4, 0};
        if (poll(&high, 1, 0) < 0 || (high.revents & 32)) _exit(15);
        char name[64];
        snprintf(name, sizeof name, "/dev/shm/full-fds-%d", getpid());
        for (int i = 0; i < 1024 && dup(1) >= 0; ++i) {}
        if (*__errno_location() != 24 || open("/proc/self/stat", 0) != -1 ||
            *__errno_location() != 24) _exit(11);
        if (open(name, 0xc2, 0600) != -1 || *__errno_location() != 24) _exit(16);
        if (close(512) || dup(1) != 512 || dup(1) != -1 ||
            *__errno_location() != 24) _exit(12);
        if (syscall(close_range_nr, 256u, ~0u, 0) || !closed(1023) ||
            dup(1) != 256) _exit(13);
        if (open(name, 0) != -1 || *__errno_location() != 2) _exit(17);
        _exit(0);
    }
    if (waitpid(pid, &status, 0) != pid || status) return 14;
    if (!syscall(close_range_nr, 62u, 60u, 0) || *__errno_location() != einval ||
        !syscall(close_range_nr, 60u, 64u, 1) || *__errno_location() != einval ||
        fcntl(60, getfd) || fcntl(62, getfd))
        return 4;
    if (syscall(close_range_nr, 62u, 63u, unshare) || !closed(62) || !closed(63) ||
        fcntl(61, getfd) || fcntl(64, getfd) || syscall(close_range_nr, ~0u, ~0u, 0))
        return 5;
    unsigned long thread;
    void *result;
    if (pthread_create(&thread, 0, peer, &thread) || pthread_join(thread, &result) ||
        result != &thread || fcntl(60, getfd))
        return 6;
    if (syscall(close_range_nr, 61u, ~0u, cloexec) || fcntl(60, getfd) ||
        fcntl(61, getfd) != 1 || fcntl(64, getfd) != 1 || fcntl(255, getfd) != 1 ||
        fcntl(512, getfd) != 1 || fcntl(1023, getfd) != 1)
        return 7;
    char *args[] = { "after-exec", 0 }, *env[] = { 0 };
    execve("/proc/self/exe", args, env);
    return 8;
}

#ifdef __i386__
__asm__(".global _start\n_start:\n pushl 4(%esp)\n call start_close_range\n");
__attribute__((force_align_arg_pointer)) void start_close_range(char *arg) { exit(check(arg)); }
#else
int main(int argc, char **argv) { return argc ? check(argv[0]) : 9; }
#endif
