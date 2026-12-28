// SPDX-License-Identifier: MIT
#pragma once
#include <stdint.h>
// Window procedure of ScrollBar controls, for both widths.
uintptr_t __stdcall wxe_scroll_control_proc(uintptr_t h, uint32_t message, uintptr_t w, uintptr_t l);
// While the thumb is dragged, SIF_TRACKPOS tells its place, see scroll_state.c.
void wxe_scroll_track(uintptr_t h, uint32_t bar, int dragged, int position);
