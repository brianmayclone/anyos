// SPDX-License-Identifier: MIT
// The text caret of each thread, see caret64.c.
#pragma once
#include <stdint.h>

// Forget the caret of a queue slot when its window ends. Under the window lock.
void wxe_caret_release(unsigned slot, uintptr_t h);
