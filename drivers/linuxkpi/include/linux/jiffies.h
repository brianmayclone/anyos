/* SPDX-License-Identifier: MIT
 * Nothing counts ticks in the background, the clock is read instead. */
#ifndef ANYOS_LINUX_JIFFIES_H
#define ANYOS_LINUX_JIFFIES_H
#include_next <linux/jiffies.h>
unsigned long anyos_jiffies(void);
#define jiffies anyos_jiffies()
#endif
