// SPDX-License-Identifier: MIT
// What the exception dispatcher needs to know about a debugger.
#pragma once
#include <stdint.h>

// 1 if a debugger is attached to this process
int wxe_debugged(void);
// Report an exception with the registers at `context` and wait. The debugger
// may change them. Returns 1 if it has dealt with the exception.
int wxe_debug_exception(const void *record, void *context, int first_chance);
// Attach the calling thread to a new process before that runs.
int wxe_debug_child(uintptr_t process);
