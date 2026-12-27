// SPDX-License-Identifier: MIT
#pragma once
#include <stdint.h>
// Window procedure of msctls_statusbar32, for both widths.
uintptr_t __stdcall wxe_status_bar_proc(uintptr_t h, uint32_t message, uintptr_t w, uintptr_t l);
