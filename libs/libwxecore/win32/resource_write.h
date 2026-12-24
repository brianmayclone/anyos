// SPDX-License-Identifier: MIT
#pragma once
#include <stdint.h>
// Old programs write into their resources, such as dialog bitmaps whose
// colours they replace. Resources are read-only pages. Windows makes such a
// page writable in UnhandledExceptionFilter and repeats the instruction.
// Takes the exception code and its two parameters. Nonzero means repeat.
int wxe_make_resource_writable(uint32_t code, uintptr_t kind, uintptr_t address);
