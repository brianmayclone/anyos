/* SPDX-License-Identifier: MIT
 * Threads, sleep queues, locks and read-copy-update. No driver code runs in
 * interrupts: handlers and timers have threads, so every lock may sleep. */
#include "glue.h"
#include <sys/kthread.h>
#include <sys/rtprio.h>
#include <sys/rwlock.h>
#include <sys/sched.h>
#include <sys/sleepqueue.h>
#include <sys/smp.h>
#include <sys/sx.h>
#include <sys/sysent.h>
#include <sys/ucred.h>
#include <linux/sched.h>
#include <linux/irq_work.h>
#include <linux/kthread.h>
#include <linux/mm.h>
#include <linux/rcupdate.h>
#include <linux/srcu.h>
#include <linux/workqueue.h>
#undef current

/* ---- threads ---- */

struct waiter {
	struct thread td; /* first, and aligned: lock words keep flags below */
	struct ak_semaphore *wake;
	const void *channel; /* set while queued, under the bucket's lock */
	TAILQ_ENTRY(waiter) next;
	sbintime_t timeout;
	void (*entry)(void *);
	void *arg, *leave[5];
	uint32_t id;
	bool program; /* a program's thread, signals end its waits */
	SLIST_ENTRY(waiter) spare;
	struct proc process;
} __aligned(64);

#define SLOTS 4096u
#define PROBES 256u /* a slot is at most this far from its thread's number */
#define GONE UINT32_MAX
static struct { volatile uint32_t id; struct waiter *volatile thread; } slots[SLOTS];
static struct proc kernel_process;
/* Programs speak Linux' numbers, and drivers ask for that. */
static struct sysentvec linux_programs = {.sv_flags = SV_ABI_LINUX | SV_LP64};
static struct ucred kernel_user;
static volatile int last_thread = PID_MAX;

static struct pcpu *processors[MAXCPU];
uintptr_t dpcpu_off[MAXCPU];
int mp_ncpus, mp_ncores;
u_int mp_maxid;
cpuset_t all_cpus;
struct mtx Giant;

struct pcpu *anyos_processor(void) { return processors[ak_cpu()]; }

static void bind(struct waiter *w, uint32_t id)
{
	w->id = id;
	for (unsigned n = 0, i = id % SLOTS; n < PROBES; n++, i = (i + 1) % SLOTS) {
		uint32_t old = slots[i].id;
		if ((old == 0 || old == GONE) && __sync_bool_compare_and_swap(&slots[i].id, old, id)) {
			slots[i].thread = w;
			return;
		}
	}
	panic("too many threads");
}
static void unbind(struct waiter *w)
{
	for (unsigned n = 0, i = w->id % SLOTS; n < PROBES; n++, i = (i + 1) % SLOTS) {
		if (slots[i].id == w->id && slots[i].thread == w) {
			slots[i].thread = NULL;
			slots[i].id = GONE;
			return;
		}
	}
}

struct thread *thread_new(const char *name)
{
	char *base = ak_alloc(sizeof(struct waiter) + 64 + sizeof(void *));
	if (base == NULL)
		return NULL;
	struct waiter *w = (void *)roundup2((uintptr_t)base + sizeof(void *), 64);
	((void **)w)[-1] = base;
	w->wake = ak_semaphore_new(0);
	w->td.td_proc = &kernel_process;
	w->td.td_ucred = &kernel_user;
	w->td.td_tid = __sync_add_and_fetch(&last_thread, 1);
	w->td.td_priority = PVM;
	strlcpy(w->td.td_name, name, sizeof(w->td.td_name));
	static struct mtx lock;
	w->td.td_lock = &lock; /* only guards scheduling hints, which are ignored */
	return &w->td;
}
static void drop_thread(struct waiter *w)
{
	ak_semaphore_free(w->wake);
	ak_free(((void **)w)[-1]);
}

static struct waiter *known(uint32_t id)
{
	for (unsigned n = 0, i = id % SLOTS; n < PROBES && slots[i].id != 0; n++, i = (i + 1) % SLOTS) {
		if (slots[i].id == id && slots[i].thread != NULL)
			return slots[i].thread;
	}
	return NULL;
}

/* Threads of programs come and go unseen, so each call borrows an identity. */
static SLIST_HEAD(, waiter) spares = SLIST_HEAD_INITIALIZER(spares);
static struct raw_lock spares_lock;

struct thread *program_enter(void)
{
	uint32_t id = ak_thread_id();
	if (known(id) != NULL)
		return NULL;
	raw_lock(&spares_lock);
	struct waiter *w = SLIST_FIRST(&spares);
	if (w != NULL)
		SLIST_REMOVE_HEAD(&spares, spare);
	raw_unlock(&spares_lock);
	if (w == NULL) {
		w = (struct waiter *)thread_new("program");
		if (w == NULL)
			panic("no memory for a program's thread");
		mtx_init(&w->process.p_mtx, "process", NULL, MTX_DEF);
		w->process.p_sysent = &linux_programs;
		w->td.td_proc = &w->process;
	}
	char name[32] = "";
	uint32_t process = ak_process(name);
	w->program = process != 0;
	w->process.p_pid = process;
	strlcpy(w->process.p_comm, name, sizeof(w->process.p_comm));
	strlcpy(w->td.td_name, name, sizeof(w->td.td_name));
	bind(w, id);
	struct task_struct *task = w->td.td_lkpi_task;
	if (task != NULL) {
		task->pid = id;
		task->tgid = process;
	} else
		w->td.td_tid = id;
	return &w->td;
}
void program_leave(struct thread *own)
{
	struct waiter *w = (struct waiter *)own;
	if (w == NULL)
		return;
	unbind(w);
	raw_lock(&spares_lock);
	SLIST_INSERT_HEAD(&spares, w, spare);
	raw_unlock(&spares_lock);
}

struct thread *anyos_thread(void)
{
	uint32_t id = ak_thread_id();
	struct waiter *known_one = known(id);
	if (known_one != NULL)
		return &known_one->td;
	struct waiter *w = (struct waiter *)thread_new("anyos");
	if (w == NULL)
		panic("no memory for a thread");
	bind(w, id);
	return &w->td;
}

static void thread_main(void *arg)
{
	struct waiter *w = arg;
	bind(w, ak_thread_id());
	if (__builtin_setjmp(w->leave) == 0)
		w->entry(w->arg);
	struct task_struct *task = w->td.td_lkpi_task;
	w->td.td_lkpi_task = NULL;
	if (task != NULL)
		put_task_struct(task);
	unbind(w);
	drop_thread(w);
}
int thread_start(struct thread *td, void (*entry)(void *), void *arg)
{
	struct waiter *w = (struct waiter *)td;
	if (entry != NULL) {
		w->entry = entry;
		w->arg = arg;
	}
	return ak_thread(thread_main, w);
}
void kthread_exit(void)
{
	__builtin_longjmp(((struct waiter *)curthread)->leave, 1);
}
int kthread_add(void (*func)(void *), void *arg, struct proc *p, struct thread **out,
    int flags, int pages, const char *fmt, ...)
{
	char name[MAXCOMLEN + 1];
	va_list ap;
	va_start(ap, fmt);
	vsnprintf(name, sizeof(name), fmt, ap);
	va_end(ap);
	struct waiter *w = (struct waiter *)thread_new(name);
	if (w == NULL)
		return ENOMEM;
	w->entry = func;
	w->arg = arg;
	if (out != NULL)
		*out = &w->td;
	if ((flags & RFSTOPPED) == 0 && !thread_start(&w->td, NULL, NULL)) {
		drop_thread(w);
		return ENOMEM;
	}
	return 0;
}
/* Starts a thread that kthread_add left stopped. Drops the thread's lock. */
void sched_add(struct thread *td, int flags)
{
	thread_unlock(td);
	if (!thread_start(td, NULL, NULL))
		panic("no thread for %s", td->td_name);
}
void thread_lock_flags_(struct thread *td, int opts, const char *file, int line)
{
	__mtx_lock_flags(&td->td_lock->mtx_lock, opts, file, line);
}
void sched_prio(struct thread *td, u_char priority) {}
int rtp_to_pri(struct rtprio *rtp, struct thread *td) { return 0; }
void sched_relinquish(struct thread *td) { ak_sleep_us(0); }
void kern_yield(int priority) { ak_sleep_us(0); }
int cpuset_setthread(lwpid_t id, cpuset_t *mask) { return 0; }
void critical_enter_KBI(void) { curthread->td_critnest++; }
void critical_exit_KBI(void) { curthread->td_critnest--; }

/* Without a way to interrupt other processors only this one runs it. All
 * callers write back caches, which snoop on x86-64. */
void smp_no_rendezvous_barrier(void *arg) {}
void smp_rendezvous(void (*setup)(void *), void (*action)(void *), void (*teardown)(void *), void *arg)
{
	if (setup != NULL && setup != smp_no_rendezvous_barrier)
		setup(arg);
	if (action != NULL)
		action(arg);
	if (teardown != NULL && teardown != smp_no_rendezvous_barrier)
		teardown(arg);
}

/* ---- sleep queues ---- */

#define BUCKETS 256
static struct bucket {
	struct raw_lock lock;
	TAILQ_HEAD(, waiter) queue;
} __aligned(64) buckets[BUCKETS];

static struct bucket *bucket(const void *channel)
{
	uintptr_t p = (uintptr_t)channel;
	return &buckets[(p >> 4 ^ p >> 12 ^ p) % BUCKETS];
}
void sleepq_lock(const void *channel) { raw_lock(&bucket(channel)->lock); }
void sleepq_release(const void *channel) { raw_unlock(&bucket(channel)->lock); }

void sleepq_add(const void *channel, struct lock_object *lock, const char *text, int flags, int queue)
{
	struct waiter *w = (struct waiter *)curthread;
	w->channel = channel;
	w->timeout = -1;
	w->td.td_wmesg = text;
	TAILQ_INSERT_TAIL(&bucket(channel)->queue, w, next);
}
void sleepq_set_timeout_sbt(const void *channel, sbintime_t sbt, sbintime_t precision, int flags)
{
	((struct waiter *)curthread)->timeout = flags & C_ABSOLUTE ? MAX(sbt - sbinuptime(), 0) : sbt;
}
/* The bucket is not locked. A wake-up since sleepq_add is not lost. */
static int sleep(struct waiter *w, bool interruptible)
{
	uint64_t left = w->timeout < 0 ? AK_FOREVER : sbttous(w->timeout) + 1;
	if (!interruptible || !w->program) {
		do {
			if (ak_down(w->wake, left))
				return 0;
		} while (left == AK_FOREVER);
		return EWOULDBLOCK;
	}
	/* Nobody tells the semaphore about signals. */
	const uint64_t slice = 10000;
	for (;;) {
		if (ak_down(w->wake, MIN(left, slice)))
			return 0;
		if (ak_interrupted())
			return EINTR;
		if (left != AK_FOREVER) {
			if (left <= slice)
				return EWOULDBLOCK;
			left -= slice;
		}
	}
}
static int block(bool interruptible)
{
	struct waiter *w = (struct waiter *)curthread;
	int error = 0, reason = sleep(w, interruptible);
	if (reason != 0) {
		const void *channel = *(const void *volatile *)&w->channel;
		if (channel != NULL) {
			sleepq_lock(channel);
			if (w->channel != NULL) {
				TAILQ_REMOVE(&bucket(channel)->queue, w, next);
				w->channel = NULL;
				error = reason;
			}
			sleepq_release(channel);
		}
		if (error == 0) {
			while (!ak_down(w->wake, AK_FOREVER))
				;
		}
	}
	w->td.td_wmesg = NULL;
	return error;
}
int sleepq_timedwait(const void *channel, int priority)
{
	sleepq_release(channel);
	return block(false);
}
void sleepq_wait(const void *channel, int priority) { sleepq_timedwait(channel, priority); }
int sleepq_timedwait_sig(const void *channel, int priority)
{
	sleepq_release(channel);
	return block(true);
}
int sleepq_wait_sig(const void *channel, int priority) { return sleepq_timedwait_sig(channel, priority); }

static void wake(const void *channel, bool all)
{
	struct bucket *b = bucket(channel);
	struct waiter *w, *next;
	TAILQ_FOREACH_SAFE(w, &b->queue, next, next) {
		if (w->channel != channel)
			continue;
		TAILQ_REMOVE(&b->queue, w, next);
		w->channel = NULL;
		ak_up(w->wake);
		if (!all)
			return;
	}
}
void sleepq_signal(const void *channel, int flags, int priority, int queue)
{
	wake(channel, false);
	if (flags & SLEEPQ_DROP)
		sleepq_release(channel);
}
void sleepq_broadcast(const void *channel, int flags, int priority, int queue) { wake(channel, true); }
struct sleepqueue *sleepq_lookup(const void *channel)
{
	struct waiter *w;
	TAILQ_FOREACH(w, &bucket(channel)->queue, next) {
		if (w->channel == channel)
			return (struct sleepqueue *)w;
	}
	return NULL;
}
void wakeup(const void *channel)
{
	sleepq_lock(channel);
	wake(channel, true);
	sleepq_release(channel);
}
void wakeup_one(const void *channel)
{
	sleepq_lock(channel);
	wake(channel, false);
	sleepq_release(channel);
}
void wakeup_any(const void *channel) { wakeup_one(channel); }

int _sleep(const void *channel, struct lock_object *lock, int priority, const char *text,
    sbintime_t sbt, sbintime_t precision, int flags)
{
	struct lock_class *class = lock != NULL ? LOCK_CLASS(lock) : NULL;
	uintptr_t state = 0;
	sleepq_lock(channel);
	sleepq_add(channel, lock, text, 0, 0);
	if (sbt != 0)
		sleepq_set_timeout_sbt(channel, sbt, precision, flags);
	sleepq_release(channel);
	if (class != NULL)
		state = class->lc_unlock(lock);
	int error = block((priority & PCATCH) != 0);
	if (class != NULL && (priority & PDROP) == 0)
		class->lc_lock(lock, state);
	return error;
}
int msleep_spin_sbt(const void *channel, struct mtx *m, const char *text, sbintime_t sbt,
    sbintime_t precision, int flags)
{
	return _sleep(channel, &m->lock_object, 0, text, sbt, precision, flags);
}
int pause_sbt(const char *text, sbintime_t sbt, sbintime_t precision, int flags)
{
	ak_sleep_us(MAX(sbttous(sbt), 1));
	return EWOULDBLOCK;
}
void DELAY(int us) { ak_spin_us(us); }

/* ---- locks ----
 * One lock word serves mutexes and shared locks. FreeBSD's headers read the
 * owner, so its layout stays: the owner's address, or a reader count from
 * bit 5 with bit 0 set. Bit 1 tells that somebody sleeps on the word. It is
 * only set under the sleep queue's lock and vanishes when the word is freed. */
#define SHARED 1ul
#define SLEEPERS 2ul
#define READER 32ul
_Static_assert(SHARED == RW_LOCK_READ && SHARED == SX_LOCK_SHARED, "shared bit");
_Static_assert(READER == RW_ONE_READER && READER == SX_ONE_SHARER, "reader count");
_Static_assert(SLEEPERS == MTX_WAITERS && MTX_UNOWNED == 0, "mutex word");

typedef volatile uintptr_t word_t;

static bool take_exclusive(word_t *word, uintptr_t unowned)
{
	return *word == unowned && atomic_cmpset_acq_ptr(word, unowned, (uintptr_t)curthread);
}
static bool take_shared(word_t *word)
{
	uintptr_t v = *word;
	while (v & SHARED) {
		if (atomic_fcmpset_acq_ptr(word, &v, v + READER))
			return true;
	}
	return false;
}
/* Sleep until the word is freed, unless it can be had. */
static void await(word_t *word, uintptr_t unowned, bool shared)
{
	for (int n = 0; n < 200; n++) {
		uintptr_t v = *word;
		if (v == unowned || (shared && (v & SHARED)))
			return;
		ak_relax();
	}
	const void *channel = (const void *)word;
	sleepq_lock(channel);
	uintptr_t v = *word;
	do {
		if (v == unowned || (shared && (v & SHARED))) {
			sleepq_release(channel);
			return;
		}
	} while (!atomic_fcmpset_ptr(word, &v, v | SLEEPERS));
	sleepq_add(channel, NULL, "lock", 0, 0);
	sleepq_wait(channel, 0);
}
static void free_word(word_t *word, uintptr_t unowned)
{
	const void *channel = (const void *)word;
	sleepq_lock(channel);
	atomic_store_rel_ptr(word, unowned);
	wake(channel, true);
	sleepq_release(channel);
}
static bool owned(word_t *word, uintptr_t unowned)
{
	return *word != unowned && (*word & ~31ul) == (uintptr_t)curthread && (*word & SHARED) == 0;
}
static void lock_exclusive(word_t *word, uintptr_t unowned, struct lock_object *lo)
{
	if (owned(word, unowned)) {
		lo->lo_data++;
		return;
	}
	while (!take_exclusive(word, unowned))
		await(word, unowned, false);
}
static void unlock_exclusive(word_t *word, uintptr_t unowned, struct lock_object *lo)
{
	if (!owned(word, unowned))
		panic("%s is not held by %s", lo->lo_name, curthread->td_name);
	if (lo->lo_data > 0) {
		lo->lo_data--;
		return;
	}
	if (!atomic_cmpset_rel_ptr(word, (uintptr_t)curthread, unowned))
		free_word(word, unowned);
}
static void lock_shared(word_t *word)
{
	while (!take_shared(word))
		await(word, SHARED, true);
}
static void unlock_shared(word_t *word)
{
	uintptr_t v = *word;
	for (;;) {
		if (v < READER || (v & SHARED) == 0)
			panic("shared lock %p is not held", (void *)(uintptr_t)word);
		if (v - READER != (SHARED | SLEEPERS)) {
			if (atomic_fcmpset_rel_ptr(word, &v, v - READER))
				return;
			continue;
		}
		/* The last reader. Hold the word exclusively while waking. */
		if (atomic_fcmpset_rel_ptr(word, &v, (uintptr_t)curthread)) {
			free_word(word, SHARED);
			return;
		}
	}
}

static struct lock_object *mutex_object(word_t *word)
{
	return &__containerof(word, struct mtx, mtx_lock)->lock_object;
}
static struct lock_object *shared_object(word_t *word)
{
	return &__containerof(word, struct rwlock, rw_lock)->lock_object;
}

/* Ways to unlock and lock again for sleeping, 1 means exclusive. */
static uintptr_t mutex_leave(struct lock_object *lo)
{
	mtx_unlock((struct mtx *)lo);
	return 1;
}
static void mutex_enter(struct lock_object *lo, uintptr_t how) { mtx_lock((struct mtx *)lo); }
static word_t *shared_word(struct lock_object *lo)
{
	CTASSERT(offsetof(struct sx, sx_lock) == offsetof(struct rwlock, rw_lock));
	return &((struct sx *)lo)->sx_lock;
}
static uintptr_t shared_leave(struct lock_object *lo)
{
	word_t *word = shared_word(lo);
	if (*word & SHARED) {
		unlock_shared(word);
		return 0;
	}
	unlock_exclusive(word, SHARED, lo);
	return 1;
}
static void shared_enter(struct lock_object *lo, uintptr_t how)
{
	if (how)
		lock_exclusive(shared_word(lo), SHARED, lo);
	else
		lock_shared(shared_word(lo));
}
struct lock_class lock_class_mtx_sleep = { .lc_name = "mutex", .lc_flags = LC_SLEEPLOCK | LC_SLEEPABLE,
	.lc_lock = mutex_enter, .lc_unlock = mutex_leave };
struct lock_class lock_class_sx = { .lc_name = "shared", .lc_flags = LC_SLEEPLOCK | LC_SLEEPABLE,
	.lc_lock = shared_enter, .lc_unlock = shared_leave };
struct lock_class *lock_classes[LOCK_CLASS_MAX + 1] = { &lock_class_mtx_sleep, &lock_class_sx };

static void init_object(struct lock_object *lo, const char *name, unsigned class)
{
	*lo = (struct lock_object){ .lo_name = name, .lo_flags = class << LO_CLASSSHIFT | LO_INITIALIZED };
}

void _mtx_init(word_t *word, const char *name, const char *type, int opts)
{
	init_object(mutex_object(word), name, 0);
	*word = MTX_UNOWNED;
}
void _mtx_destroy(word_t *word) {}
void mtx_sysinit(const void *arg)
{
	const struct mtx_args *a = arg;
	mtx_init((struct mtx *)a->ma_mtx, a->ma_desc, NULL, a->ma_opts);
}
void __mtx_lock_flags(word_t *word, int opts, const char *file, int line)
{
	lock_exclusive(word, MTX_UNOWNED, mutex_object(word));
}
void __mtx_unlock_flags(word_t *word, int opts, const char *file, int line)
{
	unlock_exclusive(word, MTX_UNOWNED, mutex_object(word));
}
void __mtx_lock_spin_flags(word_t *word, int opts, const char *file, int line)
{
	__mtx_lock_flags(word, opts, file, line);
}
void __mtx_unlock_spin_flags(word_t *word, int opts, const char *file, int line)
{
	__mtx_unlock_flags(word, opts, file, line);
}
int _mtx_trylock_flags_(word_t *word, int opts, const char *file, int line)
{
	return take_exclusive(word, MTX_UNOWNED);
}

void _rw_init_flags(word_t *word, const char *name, int opts)
{
	init_object(shared_object(word), name, 1);
	*word = SHARED;
}
void _rw_destroy(word_t *word) {}
void _rw_wlock_cookie(word_t *word, const char *file, int line)
{
	lock_exclusive(word, SHARED, shared_object(word));
}
void _rw_wunlock_cookie(word_t *word, const char *file, int line)
{
	unlock_exclusive(word, SHARED, shared_object(word));
}
void __rw_rlock(word_t *word, const char *file, int line) { lock_shared(word); }
void _rw_runlock_cookie(word_t *word, const char *file, int line) { unlock_shared(word); }

void sx_init_flags(struct sx *sx, const char *name, int opts)
{
	init_object(&sx->lock_object, name, 1);
	sx->sx_lock = SHARED;
}
void sx_destroy(struct sx *sx) {}
void sx_sysinit(const void *arg)
{
	const struct sx_args *a = arg;
	sx_init_flags(a->sa_sx, a->sa_desc, a->sa_flags);
}
int _sx_xlock(struct sx *sx, int opts, const char *file, int line)
{
	lock_exclusive(&sx->sx_lock, SHARED, &sx->lock_object);
	return 0;
}
void _sx_xunlock(struct sx *sx, const char *file, int line)
{
	unlock_exclusive(&sx->sx_lock, SHARED, &sx->lock_object);
}
int _sx_slock(struct sx *sx, int opts, const char *file, int line)
{
	lock_shared(&sx->sx_lock);
	return 0;
}
void _sx_sunlock(struct sx *sx, const char *file, int line) { unlock_shared(&sx->sx_lock); }
int sx_try_xlock_(struct sx *sx, const char *file, int line) { return take_exclusive(&sx->sx_lock, SHARED); }
int sx_try_slock_(struct sx *sx, const char *file, int line) { return take_shared(&sx->sx_lock); }
void sx_downgrade_(struct sx *sx, const char *file, int line)
{
	if (!atomic_cmpset_rel_ptr(&sx->sx_lock, (uintptr_t)curthread, SHARED | READER))
		free_word(&sx->sx_lock, SHARED | READER);
}

/* ---- Linux tasks ---- */

static struct mm_struct kernel_mm = { .mm_count = ATOMIC_INIT(1), .mm_users = ATOMIC_INIT(1) };

static int new_task(struct thread *td, int flags)
{
	struct task_struct *task = malloc(sizeof(*task), M_TEMP, M_WAITOK | M_ZERO);
	task->task_thread = td;
	task->comm = td->td_name;
	task->pid = td->td_tid;
	task->tgid = td->td_proc->p_pid;
	task->group_leader = task;
	task->mm = &kernel_mm;
	atomic_inc(&kernel_mm.mm_users);
	atomic_set(&task->usage, 1);
	atomic_set(&task->state, TASK_RUNNING);
	td->td_lkpi_task = task;
	return 0;
}
int (*lkpi_alloc_current)(struct thread *, int) = new_task;
void linux_free_current(struct task_struct *task)
{
	mmput(task->mm);
	free(task, M_TEMP);
}
void linux_mm_dtor(struct mm_struct *mm) {}
struct mm_struct *linux_get_task_mm(struct task_struct *task)
{
	atomic_inc(&task->mm->mm_users);
	return task->mm;
}
struct task_struct *linux_pid_task(pid_t pid) { return NULL; }
struct task_struct *linux_get_pid_task(pid_t pid) { return NULL; }
bool linux_task_exiting(struct task_struct *task) { return false; }
void tdsignal(struct thread *td, int sig) {}
bool linux_signal_pending(struct task_struct *task)
{
	return task->task_thread == curthread && ak_interrupted() != 0;
}
bool linux_fatal_signal_pending(struct task_struct *task)
{
	return task->task_thread == curthread && ak_interrupted() == AK_KILLED;
}
bool linux_signal_pending_state(long state, struct task_struct *task)
{
	return (state & TASK_INTERRUPTIBLE) != 0 && linux_signal_pending(task);
}

/* ---- read-copy-update ----
 * Readers count themselves in one of two halves. A writer turns new readers
 * to the other half and waits until the first is empty, twice, because a
 * reader may have chosen its half just before the turn. */

static struct domain {
	atomic_t readers[2];
	volatile unsigned half;
	struct sx writers;
	struct llist_head calls;
	struct task task;
} domains[RCU_TYPE_MAX];

struct call {
	struct llist_node node;
	rcu_callback_t func;
};
_Static_assert(sizeof(struct call) == sizeof(struct rcu_head), "rcu_head");

static struct task_struct *task_now(void) { return __lkpi_current(); }

void linux_rcu_read_lock(unsigned type)
{
	struct task_struct *task = task_now();
	if (task->rcu_recurse[type]++ == 0) {
		task->rcu_section[type] = domains[type].half;
		atomic_inc(&domains[type].readers[task->rcu_section[type]]);
	}
}
void linux_rcu_read_unlock(unsigned type)
{
	struct task_struct *task = task_now();
	if (--task->rcu_recurse[type] == 0)
		atomic_dec(&domains[type].readers[task->rcu_section[type]]);
}
bool linux_rcu_read_lock_held(unsigned type) { return true; }
void linux_synchronize_rcu(unsigned type)
{
	struct domain *d = &domains[type];
	sx_xlock(&d->writers);
	for (int turn = 0; turn < 2; turn++) {
		unsigned old = d->half;
		atomic_thread_fence_seq_cst();
		d->half = old ^ 1;
		atomic_thread_fence_seq_cst();
		for (unsigned n = 0; atomic_read(&d->readers[old]) != 0; n++) {
			if (n < 100)
				ak_relax();
			else
				ak_sleep_us(n < 200 ? 0 : 500);
		}
	}
	sx_xunlock(&d->writers);
}
static void run_calls(void *context, int pending)
{
	struct domain *d = context;
	struct llist_node *list = llist_del_all(&d->calls), *first = NULL;
	if (list == NULL)
		return;
	linux_synchronize_rcu(d - domains);
	while (list != NULL) { /* oldest first */
		struct llist_node *next = list->next;
		list->next = first;
		first = list;
		list = next;
	}
	while (first != NULL) {
		struct call *call = (struct call *)first;
		first = first->next;
		uintptr_t offset = (uintptr_t)call->func;
		if (offset < LINUX_KFREE_RCU_OFFSET_MAX)
			kfree((char *)call - offset);
		else
			call->func((struct rcu_head *)call);
	}
}
void linux_call_rcu(unsigned type, struct rcu_head *head, rcu_callback_t func)
{
	struct call *call = (struct call *)head;
	call->func = func;
	llist_add(&call->node, &domains[type].calls);
	taskqueue_enqueue(linux_irq_work_tq, &domains[type].task);
}
void linux_rcu_barrier(unsigned type) { taskqueue_drain(linux_irq_work_tq, &domains[type].task); }

int init_srcu_struct(struct srcu_struct *s) { return 0; }
void cleanup_srcu_struct(struct srcu_struct *s) {}
int srcu_read_lock(struct srcu_struct *s)
{
	linux_rcu_read_lock(RCU_TYPE_SLEEPABLE);
	return 0;
}
void srcu_read_unlock(struct srcu_struct *s, int key) { linux_rcu_read_unlock(RCU_TYPE_SLEEPABLE); }
void synchronize_srcu(struct srcu_struct *s) { linux_synchronize_rcu(RCU_TYPE_SLEEPABLE); }
void srcu_barrier(struct srcu_struct *s) { linux_rcu_barrier(RCU_TYPE_SLEEPABLE); }

/* ---- start ---- */

void sync_start(void)
{
	mp_ncpus = mp_ncores = ak_cpus();
	mp_maxid = mp_ncpus - 1;
	size_t bytes = DPCPU_BYTES;
	for (int i = 0; i < mp_ncpus; i++) {
		CPU_SET(i, &all_cpus);
		char *own = (char *)roundup2((uintptr_t)ak_alloc(bytes + 64), 64);
		memcpy(own, (void *)DPCPU_START, bytes);
		dpcpu_off[i] = (uintptr_t)own - DPCPU_START;
		processors[i] = ak_alloc(sizeof(struct pcpu));
		processors[i]->pc_cpuid = i;
		processors[i]->pc_dynamic = dpcpu_off[i];
	}
	for (int i = 0; i < BUCKETS; i++)
		TAILQ_INIT(&buckets[i].queue);
	kernel_process.p_pid = 1;
	strlcpy(kernel_process.p_comm, "kernel", sizeof(kernel_process.p_comm));
	kernel_process.p_sysent = &linux_programs;
	mtx_init(&kernel_process.p_mtx, "process", NULL, MTX_DEF);
	mtx_init(&Giant, "Giant", NULL, MTX_DEF);
	init_rwsem(&kernel_mm.mmap_sem);
	mtx_init(curthread->td_lock, "threads", NULL, MTX_DEF);
	for (int i = 0; i < RCU_TYPE_MAX; i++) {
		sx_init(&domains[i].writers, "rcu");
		TASK_INIT(&domains[i].task, 0, run_calls, &domains[i]);
	}
}
