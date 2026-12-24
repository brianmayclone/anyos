// SPDX-License-Identifier: MIT
// Installs signed MSIX packages below C:\Program Files\WindowsApps and
// registers them for the current user.
#pragma once
#include "package_inventory.h"
// Called with 0 to 100.
typedef void (*MsixProgress)(void *context, u32 percent);
enum { MSIX_TEXT = 200 };
typedef struct {
    u16 name[MSIX_TEXT], publisher[MSIX_TEXT];
    uint64_t version;
    u32 installed; // this very version
} MsixSummary;
// Verifies the package like msix_add without installing it.
u32 msix_describe(const u16 *path, MsixSummary *out);
// Verifies signature, publisher and block map, expands the files and
// registers the package. FULL receives its name. Returns an HRESULT.
u32 msix_add(const u16 *path, MsixProgress progress, void *context, u16 full[PACKAGE_NAME]);
// Takes the registration back and deletes the files.
u32 msix_remove(const u16 *full);
