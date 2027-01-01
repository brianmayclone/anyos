/* SPDX-License-Identifier: MIT */
#pragma once
#include "base.h"

/* Timers run on the device worker, in the same queue as delayed work. */
struct timer_list {
	struct work_struct work;
	void (*function)(struct timer_list *);
};

static inline void lx_timer_run(struct work_struct *work)
{
	struct timer_list *timer = container_of(work, struct timer_list, work);
	timer->function(timer);
}

#define from_timer(owner, timer, member) container_of(timer, typeof(*(owner)), member)
#define timer_setup(timer, fn, flags) do { \
	_Static_assert((flags) == 0, "unsupported timer flags"); \
	struct timer_list *_timer = (timer); \
	_timer->function = (fn); \
	INIT_WORK(&_timer->work, lx_timer_run); \
} while (0)

static inline int mod_timer(struct timer_list *timer, unsigned long expires)
{
	unsigned long now = jiffies;
	unsigned long delay = time_after(expires, now) ? expires - now : 0;
	/* mod_timer reports whether the timer was pending before this call. */
	return !lx_work_queue(&timer->work, delay * 1000, true);
}

static inline int timer_delete_sync(struct timer_list *timer)
{
	return lx_work_cancel(&timer->work);
}

/* The sole waiter polls the interrupt path through lx_wait_until. A wakeup
 * only asks it to check the condition again. Keep the original deadline. */
typedef struct completion wait_queue_head_t;
#define init_waitqueue_head(q) init_completion(q)
#define wake_up(q) complete(q)
#define wait_event_timeout(queue, condition, timeout) ({ \
	wait_queue_head_t *_wait = &(queue); \
	unsigned long _left = (timeout), _until = jiffies + _left; \
	for (;;) { \
		reinit_completion(_wait); \
		if (condition) { if (!_left) _left = 1; break; } \
		if (!_left) break; \
		lx_wait_until(_wait, (u64)_until * 1000); \
		unsigned long _now = jiffies; \
		_left = time_before(_now, _until) ? _until - _now : 0; \
	} \
	_left; \
})
