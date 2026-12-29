// SPDX-License-Identifier: MIT
// The virtual pointer of a program, see pointer.c.
#pragma once
#include <stdint.h>

// Native mouse events: apply the clip rectangle, or turn relative motion into
// the position that the program expects and report whether it was relative.
void wxe_confine_mouse(uint64_t *event);
int wxe_relative_mouse(uint64_t *event, int *motion);
// Under the window lock.
int wxe_pointer_limited(void);
#ifdef _M_X64
void wxe_pointer_recenter(void);
void wxe_resume_pointer(uintptr_t window);
#endif
