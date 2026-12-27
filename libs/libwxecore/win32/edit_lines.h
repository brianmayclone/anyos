// SPDX-License-Identifier: MIT
#pragma once
#include <stdint.h>
// EM_GETLINECOUNT, EM_LINELENGTH and EM_GETLINE of a native edit control.
// Returns 0 for any other message.
int wxe_edit_line_message(uintptr_t h, uint32_t m, uintptr_t w, uintptr_t l, int wide, uintptr_t *result);
