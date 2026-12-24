// SPDX-License-Identifier: MIT
// The pixels of a window as gdi.c keeps them. A frame is written between
// wxe_begin_present and wxe_end_present.
#pragma once
#include <stdint.h>

__declspec(dllimport) uintptr_t WxeGetSurface(uintptr_t);
uint32_t *wxe_dc_pixels(uintptr_t, int *, int *, int *);
void *wxe_begin_present(uintptr_t);
void wxe_end_present(void *);
void wxe_dc_dirty(uintptr_t);
void wxe_dc_fit(uintptr_t);
int wxe_dc_present(uintptr_t);
