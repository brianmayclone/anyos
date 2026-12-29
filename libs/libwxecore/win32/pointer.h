// SPDX-License-Identifier: MIT
// The virtual pointer of a program, see pointer.c.
#pragma once
#include <stdint.h>

// Native mouse events: apply the clip rectangle, or turn relative motion into
// the position that the program expects and report whether it was relative.
// The clip returns what it took away, packed like the position itself.
uint32_t wxe_confine_mouse(uint64_t *event);
// After an absolute move: ask for relative motion if the program needs it.
void wxe_capture_clipped(const uint64_t *event);
int wxe_relative_mouse(uint64_t *event, int *motion);
// Under the window lock.
int wxe_pointer_limited(void);
// Whether the program reads the mouse as raw input.
int wxe_raw_mouse(void);
#ifdef _M_X64
void wxe_reset_raw_request(void);
int wxe_raw_mouse_for(uintptr_t window);
void wxe_pointer_recenter(void);
void wxe_resume_pointer(uintptr_t window);
void wxe_pointer_blur(uintptr_t window);
// Call without the window lock. Zero while the cursor is visible.
uint32_t wxe_hidden_epoch(void);
uintptr_t wxe_raw_request(void);
void wxe_sync_hidden(uintptr_t window, uint32_t epoch);
void wxe_translate_hidden(uintptr_t target, int *point);
#endif
