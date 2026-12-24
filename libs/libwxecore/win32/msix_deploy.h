// SPDX-License-Identifier: MIT
// Installs signed MSIX packages below C:\Program Files\WindowsApps and
// registers them for the current user.
#pragma once
#include "package_inventory.h"
// Called with 0 to 100.
typedef void (*MsixProgress)(void *context, u32 percent);
// Verifies signature, publisher and block map, expands the files and
// registers the package. FULL receives its name. Returns an HRESULT.
u32 msix_add(const u16 *path, MsixProgress progress, void *context, u16 full[PACKAGE_NAME]);
// Takes the registration back and deletes the files.
u32 msix_remove(const u16 *full);
