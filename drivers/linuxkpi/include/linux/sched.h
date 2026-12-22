/* SPDX-License-Identifier: MIT
 * FreeBSD answers with the time of day. Here that stands still while the first
 * processor takes no interrupts, and drivers wait with a lock held. */
#ifndef ANYOS_LINUX_SCHED_H
#define ANYOS_LINUX_SCHED_H
#include_next <linux/sched.h>
uint64_t anyos_local_clock(void);
#define local_clock() anyos_local_clock()
#endif
