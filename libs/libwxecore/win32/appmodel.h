// SPDX-License-Identifier: MIT
// The flat AppModel functions that the WinRT classes use as well.
#pragma once
#include "package_inventory.h"

#ifdef _M_IX86
#define APPMODEL int __stdcall
#else
#define APPMODEL __declspec(dllexport) int
#endif
APPMODEL GetCurrentPackageFamilyName(u32 *len, u16 *name);
APPMODEL GetCurrentApplicationUserModelId(u32 *len, u16 *name);
#undef APPMODEL
