// SPDX-License-Identifier: MIT
// STATIC without a parent, drawn in the process, see static_box.c.
#pragma once
#include <stdint.h>
uintptr_t __stdcall wxe_static_proc(uintptr_t h, uint32_t message, uintptr_t w, uintptr_t l);
