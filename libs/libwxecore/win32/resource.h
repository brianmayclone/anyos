// SPDX-License-Identifier: MIT
#pragma once
#include "dispatcher.h"

// Each HRSRC belongs to one mapped PE. Its data pointer remains valid for
// that module's lifetime. Never interpret caller-provided handles as RVAs.
typedef struct {
    uintptr_t module, address;
    u32 length;
} Resource;
typedef Resource *ResourceHandle;
ResourceHandle __stdcall FindResourceW(uintptr_t, const u16 *, const u16 *);
