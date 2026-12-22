/* SPDX-License-Identifier: MIT
 * Shared helpers between anyOS and the NVIDIA driver cores. */
#pragma once
#include <stdarg.h>
#include "anyos_module.h"

void *memcpy(void *, const void *, size_t);
void *memmove(void *, const void *, size_t);
void *memset(void *, int, size_t);
int memcmp(const void *, const void *, size_t);
size_t strlen(const char *);
int strcmp(const char *, const char *);

int format(char *, size_t, const char *, va_list);
int print(char *, size_t, const char *, ...) __attribute__((format(printf, 3, 4)));
void say(const char *, ...) __attribute__((format(printf, 1, 2)));

/* Spinlock that also keeps interrupts of this processor away. */
struct spin { volatile int held; };
uint64_t spin_lock(struct spin *);
void spin_unlock(struct spin *, uint64_t flags);

/* Whether this context may block. */
int may_sleep(void);
void isr_enter(void);
void isr_leave(void);
int in_isr(void);

/* Readers share, a waiting writer holds back new readers. */
struct rwlock { struct ak_semaphore *turn, *count, *free; int readers; };
int rw_init(struct rwlock *);
void rw_exit(struct rwlock *);
int rw_read(struct rwlock *, int wait);
int rw_write(struct rwlock *, int wait);
void rw_read_done(struct rwlock *);
void rw_write_done(struct rwlock *);

/* One thread that runs items in order. An item is queued at most once and
 * may be freed or queued again by its own function. */
struct item {
	struct item *next;
	void (*run)(void *);
	void *arg;
	int queued;
};
struct queue {
	struct spin lock;
	struct item *first, **last;
	struct ak_semaphore *ready;
};
int queue_init(struct queue *);
void queue_put(struct queue *, struct item *);
void queue_flush(struct queue *);

/* One-shot timers on a common thread. */
struct timer {
	struct timer *next;
	void (*run)(void *);
	void *arg;
	uint64_t due; /* 0 when idle */
};
int timers_init(void);
void timer_start(struct timer *, uint64_t ns);
void timer_stop(struct timer *); /* returns after a running callback */

/* The functions between the two cores. */
int gpu_init(void);
int modeset_init(void);
