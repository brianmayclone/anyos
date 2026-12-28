// Locks of threads. A word is 0 if free, 1 if taken and 2 if somebody waits.
#include "runtime.h"
#include <linux/futex.h>
#include <pthread.h>
#include <stdarg.h>
#include <sys/syscall.h>
#include <time.h>
#include <unistd.h>

#define NEVER UINT64_MAX

typedef struct {
    uint32_t word, depth;
    uint64_t owner; // only for recursive locks
    uint32_t recursive;
} Lock;
typedef struct {
    uint32_t turn;
} Condition;
typedef struct {
    uint32_t count, turn; // count of readers, or WRITER
} Shared;
#define WRITER 0x80000000u
_Static_assert(sizeof(Lock) <= sizeof(pthread_mutex_t) && sizeof(Shared) <= sizeof(pthread_rwlock_t) &&
               sizeof(Condition) <= sizeof(pthread_cond_t), "the types of musl are large enough");

#define LOAD(p) __atomic_load_n(p, __ATOMIC_ACQUIRE)

static int take(uint32_t *word, uint32_t value) {
    uint32_t zero = 0;
    return __atomic_compare_exchange_n(word, &zero, value, 0, __ATOMIC_ACQUIRE, __ATOMIC_RELAXED);
}

static void acquire(uint32_t *word) {
    if (take(word, 1)) return;
    while (__atomic_exchange_n(word, 2, __ATOMIC_ACQUIRE)) host->wait(word, 2, NEVER);
}

static void release(uint32_t *word) {
    if (__atomic_exchange_n(word, 0, __ATOMIC_RELEASE) == 2) host->wake(word, 0);
}

// Small locks inside of musl.
void __lock(volatile int *word) {
    acquire((uint32_t *)word);
}

void __unlock(volatile int *word) {
    release((uint32_t *)word);
}

pthread_t pthread_self(void) {
    return (pthread_t)host->thread();
}

int pthread_mutexattr_init(pthread_mutexattr_t *a) {
    a->__attr = 0;
    return 0;
}

int pthread_mutexattr_settype(pthread_mutexattr_t *a, int type) {
    a->__attr = type == PTHREAD_MUTEX_RECURSIVE;
    return 0;
}

int pthread_mutexattr_destroy(pthread_mutexattr_t *a) {
    (void)a;
    return 0;
}

int pthread_mutex_init(pthread_mutex_t *restrict m, const pthread_mutexattr_t *restrict a) {
    *(Lock *)m = (Lock) {.recursive = a && a->__attr};
    return 0;
}

int pthread_mutex_destroy(pthread_mutex_t *m) {
    (void)m;
    return 0;
}

static int again(Lock *l) {
    if (!l->recursive || __atomic_load_n(&l->owner, __ATOMIC_RELAXED) != host->thread()) return 0;
    l->depth++;
    return 1;
}

static int owned(Lock *l) {
    if (l->recursive) __atomic_store_n(&l->owner, host->thread(), __ATOMIC_RELAXED);
    return 0;
}

int pthread_mutex_lock(pthread_mutex_t *m) {
    Lock *l = (Lock *)m;
    if (again(l)) return 0;
    acquire(&l->word);
    return owned(l);
}

int pthread_mutex_trylock(pthread_mutex_t *m) {
    Lock *l = (Lock *)m;
    if (again(l)) return 0;
    return take(&l->word, 1) ? owned(l) : EBUSY;
}

int pthread_mutex_unlock(pthread_mutex_t *m) {
    Lock *l = (Lock *)m;
    if (l->recursive && l->depth) {
        l->depth--;
        return 0;
    }
    if (l->recursive) __atomic_store_n(&l->owner, 0, __ATOMIC_RELAXED);
    release(&l->word);
    return 0;
}

int pthread_cond_destroy(pthread_cond_t *c) {
    (void)c;
    return 0;
}

static void sleep_on(pthread_cond_t *c, pthread_mutex_t *m, uint64_t limit) {
    uint32_t *turn = &((Condition *)c)->turn, seen = LOAD(turn);
    pthread_mutex_unlock(m);
    host->wait(turn, seen, limit);
    pthread_mutex_lock(m);
}

int pthread_cond_wait(pthread_cond_t *restrict c, pthread_mutex_t *restrict m) {
    sleep_on(c, m, NEVER);
    return 0;
}

// libc++ gives the time since 1970 here.
int pthread_cond_timedwait(pthread_cond_t *restrict c, pthread_mutex_t *restrict m, const struct timespec *restrict until) {
    uint64_t end = until->tv_sec * 1000000000ull + until->tv_nsec, now = host->time(1);
    if (now < end) sleep_on(c, m, end - now);
    return host->time(1) < end ? 0 : ETIMEDOUT;
}

static int advance(pthread_cond_t *c, int all) {
    uint32_t *turn = &((Condition *)c)->turn;
    __atomic_fetch_add(turn, 1, __ATOMIC_RELEASE);
    host->wake(turn, all);
    return 0;
}

int pthread_cond_signal(pthread_cond_t *c) {
    return advance(c, 0);
}

int pthread_cond_broadcast(pthread_cond_t *c) {
    return advance(c, 1);
}

int pthread_rwlock_rdlock(pthread_rwlock_t *l) {
    Shared *s = (Shared *)l;
    for (;;) {
        uint32_t turn = LOAD(&s->turn), n = LOAD(&s->count);
        if (n & WRITER)
            host->wait(&s->turn, turn, NEVER);
        else if (__atomic_compare_exchange_n(&s->count, &n, n + 1, 0, __ATOMIC_ACQUIRE, __ATOMIC_RELAXED))
            return 0;
    }
}

int pthread_rwlock_wrlock(pthread_rwlock_t *l) {
    Shared *s = (Shared *)l;
    for (;;) {
        uint32_t turn = LOAD(&s->turn);
        if (take(&s->count, WRITER)) return 0;
        host->wait(&s->turn, turn, NEVER);
    }
}

int pthread_rwlock_unlock(pthread_rwlock_t *l) {
    Shared *s = (Shared *)l;
    uint32_t mine = LOAD(&s->count) & WRITER ? WRITER : 1;
    if (__atomic_sub_fetch(&s->count, mine, __ATOMIC_RELEASE)) return 0;
    __atomic_fetch_add(&s->turn, 1, __ATOMIC_RELEASE);
    host->wake(&s->turn, 1);
    return 0;
}

// The locks of FEX speak to Linux directly. Waiting threads are of two kinds
// there, which a host does not know, so all of them wake up and look again.
static long futex(uint32_t *word, int operation, uint32_t value, const struct timespec *limit) {
    switch (operation & FUTEX_CMD_MASK) {
    case FUTEX_WAIT:
        host->wait(word, value, limit ? limit->tv_sec * 1000000000ull + limit->tv_nsec : NEVER);
        return limit && LOAD(word) == value ? refuse(ETIMEDOUT) : 0;
    case FUTEX_WAIT_BITSET:
        if (limit) return refuse(ENOSYS);
        host->wait(word, value, NEVER);
        return 0;
    case FUTEX_WAKE:
        host->wake(word, value > 1);
        return 0;
    case FUTEX_WAKE_BITSET:
        host->wake(word, 1);
        return 0;
    }
    return refuse(ENOSYS);
}

long syscall(long number, ...) {
    // Signals belong to the host. Its handlers never take a lock in here.
    if (number == SYS_rt_sigprocmask) return 0;
    if (number != SYS_futex) return refuse(ENOSYS);
    va_list list;
    va_start(list, number);
    uint32_t *word = va_arg(list, uint32_t *);
    int operation = va_arg(list, int);
    uint32_t value = va_arg(list, uint32_t);
    // Waking has no limit, and some calls do not name one then.
    int waits = (operation & FUTEX_CMD_MASK) == FUTEX_WAIT || (operation & FUTEX_CMD_MASK) == FUTEX_WAIT_BITSET;
    const struct timespec *limit = waits ? va_arg(list, const struct timespec *) : NULL;
    va_end(list);
    return futex(word, operation, value, limit);
}
