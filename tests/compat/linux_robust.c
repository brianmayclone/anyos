// SPDX-License-Identifier: MIT
// The i386 probe links directly against the guest libc without host headers.
extern int puts(const char *);
extern long syscall(long, ...);
extern int *__errno_location(void);
extern int pipe(int *);
extern int close(int);
extern int usleep(unsigned int);
extern long read(int, void *, unsigned long);
extern long write(int, const void *, unsigned long);
extern int waitpid(int, int *, int);
extern void *mmap(void *, unsigned long, int, int, int, long);
extern int munmap(void *, unsigned long);
extern void _exit(int) __attribute__((noreturn));
extern void exit(int) __attribute__((noreturn));
extern int pthread_create(unsigned long *, const void *, void *(*)(void *), void *);
extern int pthread_join(unsigned long, void **);
extern int pthread_mutexattr_init(void *);
extern int pthread_mutexattr_setrobust(void *, int);
extern int pthread_mutex_init(void *, const void *);
extern int pthread_mutex_lock(void *);
extern int pthread_mutex_trylock(void *);
extern int pthread_mutex_consistent(void *);
extern int pthread_mutex_unlock(void *);

#ifdef __i386__
enum { set = 311, get = 312, tid = 224, futex = 240, rawfork = 2 };
#else
enum { set = 273, get = 274, tid = 186, futex = 202, rawfork = 57 };
#endif

struct head {
    void *first;
    long offset;
    void *pending;
};
struct node {
    unsigned long word;
    void *next;
};

static int registered(void *expected) {
    unsigned long len[2] = {0, 123};
    void *addr[2] = {0, (void *)456};
    return !syscall(get, 0, addr, len) && len[0] == sizeof(struct head) &&
        addr[0] == expected && len[1] == 123 && addr[1] == (void *)456;
}

static unsigned long mutex[8], attr[2];

static int malformed(int cycle) {
    int status;
    int child = syscall(rawfork);
    if (!child) {
        struct node nodes[2];
        nodes[0].word = nodes[1].word = 1;
        nodes[0].next = &nodes[1].next;
        nodes[1].next = &nodes[0].next;
        struct head loop = {&nodes[0].next, -(long)sizeof(unsigned long), (void *)2};
        // Registration itself does not dereference user memory. Neither
        // a stale head nor a cycle may prevent the task from exiting.
        if (syscall(set, cycle ? &loop : (void *)2, sizeof(loop)))
            _exit(1);
        _exit(0);
    }
    return child > 0 && waitpid(child, &status, 0) == child && !status;
}

static void *owner(void *value) {
    void *head;
    unsigned long size;
    if (syscall(get, syscall(tid), &head, &size) || !head || size != sizeof(struct head)
        || pthread_mutex_lock(value))
        return 0;
    return value; // Deliberately leave a real glibc robust mutex locked.
}

static int check(void) {
    struct head list = {&list, 0, 0};
    void *saved;
    unsigned long len;
    if (syscall(get, 0, &saved, &len) || len != sizeof(list) ||
        !syscall(set, &list, len - 1) || *__errno_location() != 22 ||
        !syscall(get, 0, 0, &len) || *__errno_location() != 14 ||
        !syscall(get, 0, &saved, 0) || *__errno_location() != 14 ||
        !syscall(get, -1, &saved, &len) || *__errno_location() != 3 ||
        syscall(set, &list, sizeof(list)) || !registered(&list))
        return 1;
    int channel[2];
    struct node *shared = mmap(0, 4096, 3, 0x21, -1, 0);
    if (shared == (void *)-1 || pipe(channel))
        return 2;
    int child = syscall(rawfork);
    if (!child) {
        close(channel[0]);
        if (!registered(0))
            _exit(3);
        unsigned me = syscall(tid);
        shared[0].word = 0x80000000u | me;
        shared[0].next = &shared[1].next;
        shared[1].word = 1; // Another owner's lock must survive intact.
        shared[1].next = &list;
        shared[2].word = me;
        list.first = &shared[0].next;
        list.offset = -(long)sizeof(unsigned long);
        list.pending = &shared[2].next;
        if (syscall(set, &list, sizeof(list)) || write(channel[1], "x", 1) != 1)
            _exit(4);
        usleep(100000);
        _exit(0);
    }
    close(channel[1]);
    char ch;
    if (child < 0 || read(channel[0], &ch, 1) != 1)
        return 5;
    long timeout[2] = {2, 0};
    if (syscall(futex, &shared[0].word, 0, 0x80000000u | (unsigned)child, timeout, 0, 0)
        && *__errno_location() != 11)
        return 6;
    int status;
    if (waitpid(child, &status, 0) != child || status || shared[0].word != 0xc0000000u ||
        shared[1].word != 1 || shared[2].word != 0x40000000u || !registered(&list))
        return 7;
    close(channel[0]);
    munmap(shared, 4096);
    if (syscall(set, saved, sizeof(list)) || !registered(saved))
        return 8;
    unsigned long worker;
    void *result;
    if (pthread_mutexattr_init(attr) || pthread_mutexattr_setrobust(attr, 1) ||
        pthread_mutex_init(mutex, attr) || pthread_create(&worker, 0, owner, mutex) ||
        pthread_join(worker, &result) || result != mutex)
        return 9;
    if (pthread_mutex_trylock(mutex) != 130 || pthread_mutex_consistent(mutex)
        || pthread_mutex_unlock(mutex))
        return 10;
    if (!malformed(0) || !malformed(1))
        return 11;
    puts("LXE_ROBUST_OK");
    return 0;
}

#ifdef __i386__
__asm__(".global _start\n_start:\n call start_robust\n");
__attribute__((force_align_arg_pointer)) void start_robust(void) { exit(check()); }
#else
int main(void) { return check(); }
#endif
