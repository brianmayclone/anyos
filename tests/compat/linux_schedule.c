// SPDX-License-Identifier: MIT
// Exercise the common Linux sched_param layout under both LXE ABIs.
extern int puts(const char *);
extern int getpid(void);
extern long syscall(long, ...);
extern int *__errno_location(void);
extern int fork(void);
extern int waitpid(int, int *, int);
extern int pthread_create(unsigned long *, const void *, void *(*)(void *), void *);
extern int pthread_join(unsigned long, void **);
extern void _exit(int) __attribute__((noreturn));
extern void exit(int) __attribute__((noreturn));

#ifdef __i386__
enum { setparam = 154, getparam, setpolicy, getpolicy, gettid_nr = 224 };
#else
enum { setparam = 142, getparam, setpolicy, getpolicy, gettid_nr = 186 };
#endif

enum { OTHER = 0, FIFO = 1, BATCH = 3 };
#define FAILS(call, code) ((call) == -1 && *__errno_location() == (code))

static void *worker(void *token) {
    int priority = 0;
    long tid = syscall(gettid_nr);
    if (tid <= 0 || syscall(getpolicy, tid) != BATCH ||
        syscall(setpolicy, tid, OTHER, &priority) || syscall(getpolicy, 0) != OTHER)
        return 0;
    return token;
}

static int check(void) {
    int pid = getpid(), zero = 0, one = 1, priority = -1;
    if (syscall(getpolicy, 0) != OTHER || syscall(setpolicy, pid, BATCH, &zero)
        || syscall(getpolicy, pid) != BATCH || syscall(getpolicy, 0) != BATCH)
        return 1;
    if (syscall(setparam, 0, &zero) || syscall(getparam, pid, &priority)
        || priority || syscall(getpolicy, 0) != BATCH)
        return 2;
    if (!FAILS(syscall(setpolicy, 0, BATCH, &one), 22) ||
        !FAILS(syscall(setparam, pid, &one), 22) ||
        !FAILS(syscall(setpolicy, 0, 100, &zero), 22) ||
        !FAILS(syscall(setpolicy, 0, FIFO, &one), 1) ||
        !FAILS(syscall(getpolicy, -1), 22) ||
        !FAILS(syscall(setpolicy, 0x7fffffff, OTHER, &zero), 3) ||
        !FAILS(syscall(setpolicy, pid, OTHER, (void *)-1), 14) ||
        !FAILS(syscall(getparam, 0, (void *)-1), 14) ||
        syscall(getpolicy, 0) != BATCH)
        return 3;
    unsigned long thread;
    void *result;
    if (pthread_create(&thread, 0, worker, &zero) ||
        pthread_join(thread, &result) || result != &zero || syscall(getpolicy, 0) != BATCH)
        return 4;
    int child = fork(), status;
    if (!child)
        _exit(syscall(getpolicy, 0) != BATCH || syscall(setpolicy, 0, OTHER, &zero) ||
              syscall(getpolicy, 0) != OTHER);
    if (child < 0 || waitpid(child, &status, 0) != child || status ||
        syscall(getpolicy, 0) != BATCH || syscall(setpolicy, pid, OTHER, &zero) ||
        syscall(getpolicy, pid) != OTHER)
        return 5;
    puts("LXE_SCHEDULE_OK");
    return 0;
}

#ifdef __i386__
__attribute__((force_align_arg_pointer)) void _start(void) { exit(check()); }
#else
int main(void) { return check(); }
#endif
