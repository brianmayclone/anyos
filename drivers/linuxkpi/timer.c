/* SPDX-License-Identifier: MIT
 * Clocks and callouts. One thread runs all callouts, one after the other. */
#include "glue.h"
#include <sys/taskqueue.h>
#include <sys/callout.h>
#include <sys/time.h>
#undef jiffies

int hz = 1000;
sbintime_t tick_sbt = SBT_1S / 1000;
volatile int ticks; /* only read by code for hung user accesses */
int cold;

unsigned long anyos_jiffies(void) { return ak_time_ns() / 1000000; }
uint64_t anyos_local_clock(void) { return ak_time_ns(); }
static sbintime_t now(void) { return nstosbt(ak_time_ns()); }

void nanouptime(struct timespec *ts)
{
	uint64_t ns = ak_time_ns();
	*ts = (struct timespec){ ns / 1000000000, ns % 1000000000 };
}
void getnanouptime(struct timespec *ts) { nanouptime(ts); }
void binuptime(struct bintime *bt)
{
	struct timespec ts;
	nanouptime(&ts);
	timespec2bintime(&ts, bt);
}
void microtime(struct timeval *tv)
{
	uint64_t us = ak_calendar_us();
	*tv = (struct timeval){ us / 1000000, us % 1000000 };
}
void nanotime(struct timespec *ts)
{
	uint64_t us = ak_calendar_us();
	*ts = (struct timespec){ us / 1000000, us % 1000000 * 1000 };
}
void timevaladd(struct timeval *a, const struct timeval *b)
{
	a->tv_sec += b->tv_sec;
	a->tv_usec += b->tv_usec;
	if (a->tv_usec >= 1000000) {
		a->tv_sec++;
		a->tv_usec -= 1000000;
	}
}
/* True at most `most` times per second and `last`. */
int eventratecheck(struct timeval *last, int *count, int most)
{
	time_t second = ak_time_ns() / 1000000000;
	if (last->tv_sec != second) {
		last->tv_sec = second;
		*count = 0;
	}
	return most < 0 || (*count)++ < most;
}

/* ---- callouts ---- */

static struct raw_lock lock;
static TAILQ_HEAD(, callout) queue = TAILQ_HEAD_INITIALIZER(queue); /* by time */
static struct ak_semaphore *changed;
static struct callout *volatile running;
static bool skip, started; /* the running one waits for its lock until started */
static struct thread *runner;

static bool dequeue(struct callout *c)
{
	if ((c->c_iflags & CALLOUT_PENDING) == 0)
		return false;
	TAILQ_REMOVE(&queue, c, c_links.tqe);
	c->c_iflags &= ~CALLOUT_PENDING;
	c->c_flags &= ~CALLOUT_ACTIVE;
	return true;
}
void callout_init(struct callout *c, int mpsafe)
{
	*c = (struct callout){ .c_iflags = CALLOUT_RETURNUNLOCKED };
}
void _callout_init_lock(struct callout *c, struct lock_object *lo, int flags)
{
	*c = (struct callout){ .c_lock = lo, .c_iflags = flags & CALLOUT_RETURNUNLOCKED };
}
/* With the callout's lock held a call that waits for this lock is stopped too. */
static bool holds_lock(struct callout *c)
{
	return c->c_lock != NULL && LOCK_CLASS(c->c_lock)->lc_name[0] == 'm' &&
	    mtx_owned((struct mtx *)c->c_lock);
}
int callout_reset_sbt_on(struct callout *c, sbintime_t sbt, sbintime_t precision,
    void (*func)(void *), void *arg, int cpu, int flags)
{
	raw_lock(&lock);
	int stopped = dequeue(c);
	if (running == c && !started && !skip && holds_lock(c))
		stopped = skip = true;
	c->c_func = func;
	c->c_arg = arg;
	c->c_time = flags & C_ABSOLUTE ? sbt : now() + MAX(sbt, 0);
	c->c_iflags |= CALLOUT_PENDING;
	c->c_flags |= CALLOUT_ACTIVE;
	struct callout *later;
	TAILQ_FOREACH(later, &queue, c_links.tqe) {
		if (later->c_time > c->c_time)
			break;
	}
	if (later != NULL)
		TAILQ_INSERT_BEFORE(later, c, c_links.tqe);
	else
		TAILQ_INSERT_TAIL(&queue, c, c_links.tqe);
	bool first = TAILQ_FIRST(&queue) == c;
	raw_unlock(&lock);
	if (first)
		ak_up(changed);
	return stopped;
}
int callout_schedule(struct callout *c, int to_ticks)
{
	return callout_reset(c, to_ticks, c->c_func, c->c_arg);
}
/* 1 when a call was prevented, 0 when it runs, -1 when none was due. */
int _callout_stop_safe(struct callout *c, int flags)
{
	raw_lock(&lock);
	int result = dequeue(c) ? 1 : -1;
	if (running == c) {
		if (!started && !skip && holds_lock(c)) {
			skip = true;
			result = 1;
		} else if (result < 0 && !skip) {
			result = 0;
		}
	}
	bool wait = (flags & CS_DRAIN) && running == c && curthread != runner;
	raw_unlock(&lock);
	for (unsigned n = 0; wait && running == c; n++)
		ak_sleep_us(n < 20 ? 0 : 200);
	return result;
}
static void run(void *arg)
{
	runner = curthread;
	for (;;) {
		raw_lock(&lock);
		struct callout *c = TAILQ_FIRST(&queue);
		sbintime_t left = c != NULL ? c->c_time - now() : 0;
		if (c == NULL || left > 0) {
			raw_unlock(&lock);
			ak_down(changed, c == NULL ? AK_FOREVER : (uint64_t)sbttous(left) + 1);
			continue;
		}
		dequeue(c);
		running = c;
		skip = started = false;
		/* The callout may be freed once it runs. */
		void (*func)(void *) = c->c_func;
		void *context = c->c_arg;
		struct lock_object *lo = c->c_lock;
		bool unlock = (c->c_iflags & CALLOUT_RETURNUNLOCKED) == 0;
		raw_unlock(&lock);
		if (lo != NULL)
			LOCK_CLASS(lo)->lc_lock(lo, 1);
		raw_lock(&lock);
		bool cancelled = skip;
		started = !cancelled; /* too late to stop it from here on */
		raw_unlock(&lock);
		if (!cancelled)
			func(context);
		if (lo != NULL && (unlock || cancelled))
			LOCK_CLASS(lo)->lc_unlock(lo);
		running = NULL;
	}
}
void timer_start(void)
{
	changed = ak_semaphore_new(0);
	struct thread *td = thread_new("timer");
	if (td == NULL || !thread_start(td, run, NULL))
		panic("no thread for timers");
}

/* ---- work queues ----
 * Linux starts workers when there is work, up to hundreds for one queue. Here
 * all of them start with the queue, further work waits for a free one. */
int start_workers(struct taskqueue **queue, int count, int priority, const char *format, const char *name)
{
	return taskqueue_start_threads(queue, MIN(count, 8), priority, format, name);
}
