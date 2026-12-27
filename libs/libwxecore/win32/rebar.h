// SPDX-License-Identifier: MIT
#pragma once
#include <stdint.h>
// Window procedure of ReBarWindow32, for both widths.
uintptr_t __stdcall wxe_rebar_proc(uintptr_t h, uint32_t message, uintptr_t w, uintptr_t l);
