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
enum { setparam = 154, getparam, setpolicy, getpolicy, max_nr = 159, min_nr, interval_nr, gettid_nr = 224, setattr_nr = 351, getattr_nr = 352 };
#else
enum { setparam = 142, getparam, setpolicy, getpolicy, max_nr, min_nr, interval_nr, gettid_nr = 186, setattr_nr = 314, getattr_nr = 315 };
#endif

enum { OTHER = 0, FIFO = 1, BATCH = 3 };
#define FAILS(call, code) ((call) == -1 && *__errno_location() == (code))

static int interval(int pid) {
    struct { long sec, ns; unsigned guard; } t = {-1, -1, 42};
    if (syscall(interval_nr, pid, &t) || t.sec || t.ns != 1000000 || t.guard != 42)
        return 0;
#ifdef __i386__
    struct { long long sec, ns; unsigned guard; } wide = {-1, -1, 43};
    if (syscall(423, pid, &wide) || wide.sec != t.sec || wide.ns != t.ns || wide.guard != 43
        || !FAILS(syscall(423, pid, (void *)-1), 14))
        return 0;
#endif
    return FAILS(syscall(interval_nr, -1, &t), 22)
        && FAILS(syscall(interval_nr, 0x7fffffff, &t), 3)
        && FAILS(syscall(interval_nr, pid, (void *)-1), 14);
}

static int attributes(int pid, unsigned policy, unsigned size) {
    struct {
        unsigned size, policy;
        unsigned long long flags;
        int nice;
        unsigned priority;
        unsigned long long runtime, deadline, period;
        unsigned minimum, maximum, guard;
    } a = {.minimum = 7, .maximum = 7, .guard = 42};
    if (syscall(getattr_nr, pid, &a, size, 0) || a.size != (size > 56 ? 56 : size) ||
        a.policy != policy || a.flags || a.nice < -20 || a.nice > 19 ||
        a.priority || a.runtime || a.deadline || a.period || a.guard != 42)
        return 0;
    if (size == 48)
        return a.minimum == 7 && a.maximum == 7;
    return !a.minimum && a.maximum == 1024;
}

// Passing on the own attributes has to work, as GLib does it for each thread.
static int set_attributes(int pid) {
    unsigned a[16] = {0}, b[16] = {0};
    if (syscall(getattr_nr, pid, a, 56, 0)) return 0;
    a[14] = 0;
    if (syscall(setattr_nr, pid, a, 0)) return 0;
    a[1] = BATCH; a[4] = 5;
    if (syscall(setattr_nr, 0, a, 0) || syscall(getattr_nr, 0, b, 56, 0) || b[1] != BATCH || b[4] != 5) return 0;
    a[1] = FIFO; a[5] = 1;
    if (!FAILS(syscall(setattr_nr, 0, a, 0), 1)) return 0;
    a[0] = 64; a[1] = OTHER; a[5] = 0; a[14] = 1;
    if (!FAILS(syscall(setattr_nr, 0, a, 0), 7)) return 0;
    a[0] = 56;
    return FAILS(syscall(setattr_nr, 0, a, 1), 22) && FAILS(syscall(setattr_nr, 0, (void *)-1, 0), 14)
        && FAILS(syscall(setattr_nr, 0x7fffffff, a, 0), 3) && !syscall(setattr_nr, 0, a, 0)
        && syscall(getpolicy, 0) == OTHER;
}

static void *worker(void *token) {
    int priority = 0;
    long tid = syscall(gettid_nr);
    if (tid <= 0 || syscall(getpolicy, tid) != BATCH ||
        syscall(setpolicy, tid, OTHER, &priority) || syscall(getpolicy, 0) != OTHER)
        return 0;
    return token;
}

static int check(void) {
    for (int policy = 0; policy <= 7; ++policy) {
        if (policy == 4)
            continue;
        int realtime = policy == FIFO || policy == 2;
        if (syscall(max_nr, policy) != (realtime ? 99 : 0) ||
            syscall(min_nr, policy) != realtime)
            return 31;
    }
    if (!FAILS(syscall(max_nr, -1), 22) || !FAILS(syscall(min_nr, 4), 22))
        return 32;
    int pid = getpid(), zero = 0, one = 1, priority = -1;
    if (!interval(0) || !interval(pid)) return 33;
    if (syscall(getpolicy, 0) != OTHER || syscall(setpolicy, pid, BATCH, &zero)
        || syscall(getpolicy, pid) != BATCH || syscall(getpolicy, 0) != BATCH)
        return 1;
    if (!interval(pid)) return 34;
    if (syscall(setparam, 0, &zero) || syscall(getparam, pid, &priority)
        || priority || syscall(getpolicy, 0) != BATCH)
        return 2;
    if (!attributes(pid, BATCH, 56) || !attributes(0, BATCH, 48) ||
        !attributes(0, BATCH, 4096) ||
        !FAILS(syscall(getattr_nr, pid, &priority, 47, 0), 22) ||
        !FAILS(syscall(getattr_nr, pid, &priority, 4097, 0), 22) ||
        !FAILS(syscall(getattr_nr, pid, &priority, 56, 1), 22) ||
        !FAILS(syscall(getattr_nr, 0, (void *)-1, 56, 0), 14) ||
        !FAILS(syscall(getattr_nr, 0x7fffffff, &priority, 56, 0), 3))
        return 6;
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
        syscall(getpolicy, pid) != OTHER || !attributes(pid, OTHER, 56))
        return 5;
    child = fork();
    if (!child)
        _exit(!set_attributes(getpid()));
    if (child < 0 || waitpid(child, &status, 0) != child || status)
        return 7;
    puts("LXE_SCHEDULE_OK");
    return 0;
}

#ifdef __i386__
__attribute__((force_align_arg_pointer)) void _start(void) { exit(check()); }
#else
int main(void) { return check(); }
#endif
