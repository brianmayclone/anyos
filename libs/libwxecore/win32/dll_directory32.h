// SPDX-License-Identifier: MIT
// The directory of SetDllDirectory for the PE32 library search.
#pragma once
#include "runtime.h"
// Copies the directory with a closing backslash. 0 without one or without room.
u32 wxe_dll_directory(u16 *out, u32 cap);
