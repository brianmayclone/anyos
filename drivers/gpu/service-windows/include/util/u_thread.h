/* SPDX-License-Identifier: MIT
 * In place of Mesa's file, which needs pthread and signals. */
#ifndef U_THREAD_H_
#define U_THREAD_H_
#include <stdbool.h>
#include <stdint.h>
#include "c11/threads.h"
#define UTIL_MAX_CPUS 1024
#define UTIL_MAX_L3_CACHES UTIL_MAX_CPUS
#define U_CPU_INVALID_L3 0xffff
static inline void u_thread_setname(const char *name) { (void)name; }
static inline int u_thread_create(thrd_t *thread, int (*routine)(void *), void *data) { return thrd_create(thread, routine, data); }
/* Threads run where the system puts them. */
static inline bool util_set_current_thread_affinity(const uint32_t *mask, uint32_t *old, unsigned bits) { (void)mask, (void)old, (void)bits; return false; }
/* Only good for a comparison, which asks for the number of the thread. */
static inline thrd_t anyos_thread(void) { return GetCurrentThread(); }
#define thrd_current anyos_thread
#endif
