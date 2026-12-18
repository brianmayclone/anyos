// SPDX-License-Identifier: MIT
// A fork must not leave the child's file table pointing at a slot that another
// thread has since closed and reused. Hold the child until the churn stops.
extern int close(int), fork(void), pipe(int *), waitpid(int, int *, int);
extern int socketpair(int, int, int, int *), pipe2(int *, int);
extern int open(const char *, int, ...), mkstemp(char *), unlink(const char *);
extern long read(int, void *, unsigned long), write(int, const void *, unsigned long);
extern long pread(int, void *, unsigned long, long);
extern int pthread_create(unsigned long *, const void *, void *(*)(void *), void *);
extern int pthread_join(unsigned long, void **);
extern int puts(const char *), sched_yield(void);
extern void _exit(int) __attribute__((noreturn));
extern void exit(int) __attribute__((noreturn));

enum { count = 24 };
static volatile unsigned char pages[8 << 20];
static char name[] = "/dev/shm/forkfd-XXXXXX";
static int files[count], generation, done;
static int channels[count][2];

static int create_channel(int i) {
    enum { af_unix = 1, stream = 1, nonblock = 0x800 };
    return i % 2 ? socketpair(af_unix, stream | nonblock, 0, channels[i])
                 : pipe2(channels[i], nonblock);
}

static void *churn(void *unused) {
    (void)unused;
    do {
        for (int i = 0; i < count; ++i) {
            if (close(files[i]) || close(channels[i][0]) || close(channels[i][1])) _exit(20);
        }
        for (int i = 0; i < count; ++i) {
            files[i] = open(name, 0);
            if (files[i] < 0 || create_channel(i)) _exit(21);
        }
        __atomic_add_fetch(&generation, 1, __ATOMIC_RELEASE);
    } while (!__atomic_load_n(&done, __ATOMIC_ACQUIRE));
    return 0;
}

static int check(void) {
    for (unsigned i = 0; i < sizeof pages; i += 4096) pages[i] = 1;
    int link[2], seed = mkstemp(name);
    if (seed < 0 || write(seed, "Q", 1) != 1 || close(seed) || pipe(link)) return 1;
    for (int i = 0; i < count; ++i)
        if ((files[i] = open(name, 0)) < 0 || create_channel(i)) return 2;
    for (int cycle = 0; cycle < 30; ++cycle) {
        unsigned long worker;
        __atomic_store_n(&generation, 0, __ATOMIC_RELEASE);
        __atomic_store_n(&done, 0, __ATOMIC_RELEASE);
        if (pthread_create(&worker, 0, churn, 0)) return 3;
        while (!__atomic_load_n(&generation, __ATOMIC_ACQUIRE)) sched_yield();
        int pid = fork(), status;
        char c;
        if (pid < 0) return 4;
        if (!pid) {
            if (read(link[0], &c, 1) != 1) _exit(5);
            _exit(0);
        }
        __atomic_store_n(&done, 1, __ATOMIC_RELEASE);
        if (pthread_join(worker, 0)) return 6;
        if (write(link[1], "?", 1) != 1 || waitpid(pid, &status, 0) != pid || status) return 7;
        for (int i = 0; i < count; ++i) {
            if (pread(files[i], &c, 1, 0) != 1 || c != 'Q') return 8;
            char sent = (char)(i + cycle);
            if (write(channels[i][1], &sent, 1) != 1 ||
                read(channels[i][0], &c, 1) != 1 || c != sent) return 11;
        }
    }
    for (int i = 0; i < count; ++i)
        if (close(files[i]) || close(channels[i][0]) || close(channels[i][1])) return 9;
    if (unlink(name)) return 10;
    puts("LXE_FORK_FD_OK");
    return 0;
}

#ifdef __i386__
__asm__(".global _start\n_start:\n call start_forkfd\n");
__attribute__((force_align_arg_pointer)) void start_forkfd(void) { exit(check()); }
#else
int main(void) { return check(); }
#endif
