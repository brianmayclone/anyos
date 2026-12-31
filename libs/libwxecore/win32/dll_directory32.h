// SPDX-License-Identifier: MIT
// The directories a PE32 program adds to the library search.
#pragma once
#include "runtime.h"
enum { ADDED_DIRECTORIES = 16 };
// Copies a directory with a closing backslash: 0 is the one of SetDllDirectory,
// from 1 on those of AddDllDirectory. Returns 0 without one or without room.
u32 wxe_dll_directory(u32 which, u16 *out, u32 cap);
