// SPDX-License-Identifier: MIT
// Link directly to an i386 libc without requiring multilib development headers.
#ifdef __i386__
// Bookworm i386 large-file ABI. The companion amd64 probe below uses
// the system headers so both programs exercise glibc's public interface.
struct statvfs64 {
    unsigned long f_bsize, f_frsize;
    unsigned long long f_blocks, f_bfree, f_bavail, f_files, f_ffree, f_favail;
    unsigned long f_fsid, unused, f_flag, f_namemax;
    int spare[6];
};
_Static_assert(sizeof(struct statvfs64) == 96, "i386 struct statvfs64");
extern int statvfs64(const char *, struct statvfs64 *);
extern int fstatvfs64(int, struct statvfs64 *);
extern int open(const char *, int, ...);
extern int close(int);
extern int printf(const char *, ...);
#else
#define _LARGEFILE64_SOURCE
#include <fcntl.h>
#include <stdio.h>
#include <sys/statvfs.h>
#include <unistd.h>
#endif

static int check_capacity(void) {
    struct statvfs64 path, handle, proc;
    if (statvfs64("/opt/elf32", &path) || !path.f_blocks || !path.f_bsize ||
        !path.f_frsize || path.f_bfree > path.f_blocks || path.f_bavail > path.f_bfree ||
        path.f_namemax != 255)
        return 20;
    int fd = open("/opt/elf32", 0);
    if (fd < 0 || fstatvfs64(fd, &handle) || close(fd) ||
        handle.f_blocks != path.f_blocks || handle.f_frsize != path.f_frsize ||
        handle.f_fsid != path.f_fsid || handle.f_bavail > handle.f_blocks)
        return 21;
    if (statvfs64("/proc/self/status", &proc) || proc.f_blocks ||
        !statvfs64("/opt/nonexistent-capacity-directory", &proc))
        return 22;
    printf("LXE_SPACE_OK %lu %llu %llu\n", path.f_frsize,
           (unsigned long long)path.f_blocks, (unsigned long long)path.f_bavail);
    return 0;
}

#ifndef __i386__
int main(void) {
    return check_capacity();
}
#else
extern int puts(const char *);
extern int getpid(void);
extern int getppid(void);
extern int fork(void);
extern int waitpid(int, int *, int);
extern void _exit(int) __attribute__((noreturn));
extern int sched_yield(void);
extern void *malloc(unsigned);
extern void free(void *);
extern void exit(int) __attribute__((noreturn));
typedef unsigned long pthread_t;
extern int pthread_create(pthread_t *, const void *, void *(*)(void *), void *);
extern int pthread_join(pthread_t, void **);

static __thread volatile int marker = 37;

static void *worker(void *data) {
    volatile unsigned char *p = data;
    if (marker != 37 || p[32767] != 42)
        return 0;
    marker = 99;
    p[32767] = 17;
    for (int i = 0; i < 10; ++i) {
        if (sched_yield() || marker != 99)
            return 0;
    }
    return data;
}

__attribute__((force_align_arg_pointer)) void _start(void) {
    int capacity = check_capacity();
    if (capacity)
        exit(capacity);
    if (marker != 37 || getpid() < 1)
        exit(11);
    volatile unsigned char *p = malloc(32768);
    if (!p)
        exit(12);
    p[32767] = 42;
    marker = 19;
    for (int i = 0; i < 10; ++i) {
        if (sched_yield() || marker != 19 || p[32767] != 42)
            exit(13);
    }
    int parent = getpid();
    int child = fork();
    if (child < 0)
        exit(14);
    if (child == 0) {
        if (getppid() != parent || getpid() == parent || marker != 19 || p[32767] != 42)
            _exit(15);
        marker = 23;
        p[32767] = 9;
        if (sched_yield() || marker != 23 || p[32767] != 9)
            _exit(16);
        _exit(43);
    }
    int status = 0;
    if (waitpid(child, &status, 0) != child || status != (43 << 8)
        || marker != 19 || p[32767] != 42)
        exit(17);
    pthread_t thread;
    void *result = 0;
    if (pthread_create(&thread, 0, worker, (void *)p))
        exit(18);
    if (pthread_join(thread, &result) || result != p || marker != 19 || p[32767] != 17)
        exit(19);
    free((void *)p);
    puts("LXE_I386_LIBC_OK");
    exit(0);
}
#endif
