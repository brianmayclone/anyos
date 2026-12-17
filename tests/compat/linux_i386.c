// SPDX-License-Identifier: MIT
// Link directly to an i386 libc without requiring multilib development headers.
extern int puts(const char *);
extern int getpid(void);
extern int sched_yield(void);
extern void *malloc(unsigned);
extern void free(void *);
extern void exit(int) __attribute__((noreturn));

static __thread volatile int marker = 37;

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
    free((void *)p);
    puts("LXE_I386_LIBC_OK");
    exit(0);
}
