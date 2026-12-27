// SPDX-License-Identifier: MIT
#pragma once
#include <stdint.h>
// Window procedure of ComboBoxEx32, for both widths.
uintptr_t __stdcall wxe_combo_ex_proc(uintptr_t h, uint32_t message, uintptr_t w, uintptr_t l);
