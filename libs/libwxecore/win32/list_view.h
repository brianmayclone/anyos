// SPDX-License-Identifier: MIT
// The window procedure of the SysListView32 class, for both PE formats.
#pragma once
#include <stdint.h>
uintptr_t __stdcall wxe_list_view_proc(uintptr_t h, uint32_t message, uintptr_t w, uintptr_t l);
