/* SPDX-License-Identifier: MIT
 * Shared by the files that put FreeBSD's kernel functions on the services of
 * drivers/module/include/anyos_module.h. */
#pragma once
#include <sys/param.h>
#include <sys/systm.h>
#include <sys/kernel.h>
#include <sys/lock.h>
#include <sys/malloc.h>
#include <sys/mutex.h>
#include <sys/proc.h>
#include <sys/queue.h>

#include <anyos_module.h>

/* A short lock for the bottom of the layer. Its holder never sleeps. */
struct raw_lock { volatile int taken; };
static inline void raw_lock(struct raw_lock *l)
{
	for (unsigned n = 0; __sync_lock_test_and_set(&l->taken, 1); n++) {
		/* The holder may have lost its processor. */
		if (n % 256 == 255)
			ak_sleep_us(0);
		else
			ak_relax();
	}
}
static inline void raw_unlock(struct raw_lock *l) { __sync_lock_release(&l->taken); }

/* sync.c */
void sync_start(void);
struct thread *thread_new(const char *name);
/* The card behind a device, NULL for others. */
const struct ak_pci *pci_function(void *device);
/* Every call from a program lies between these two. Calls may nest. */
struct thread *program_enter(void);
void program_leave(struct thread *own);
int thread_start(struct thread *, void (*entry)(void *), void *arg);

/* files.c: a program has used a node, or may not have, and none is open now */
bool programs_done(bool unused_too);

/* timer.c */
void timer_start(void);

/* memory.c */
void memory_start(void);

/* bus.c */
void bus_start(void);
void bus_probe(void);
void bus_remove(void);
