// SPDX-License-Identifier: MIT
#pragma once
#include <stdint.h>
#define IS_WXE_TIMER(h) (((uintptr_t)(h) >> 24) == 0x5400)
int close_timer(uintptr_t);
unsigned wait_timer(uintptr_t, unsigned);
unsigned wait_with_timers(unsigned, void *const *, int, unsigned);
