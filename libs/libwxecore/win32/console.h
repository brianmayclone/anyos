// SPDX-License-Identifier: MIT
// What the files of the console share.
#pragma once
#include <stdint.h>
// Whether AllocConsole has opened a window for this program.
int wxe_own_console(void);
#ifdef _M_IX86
// Whether a handle is the input of a terminal, and a wait for its events.
int wxe_console_input(uint32_t handle);
uint32_t wxe_wait_console(uint32_t ms);
#endif
