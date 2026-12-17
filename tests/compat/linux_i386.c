// SPDX-License-Identifier: MIT
// Link directly to an i386 libc without requiring multilib development headers.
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
