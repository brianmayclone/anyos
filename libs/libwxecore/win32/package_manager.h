// SPDX-License-Identifier: MIT
// The later interfaces of Windows.Management.Deployment.PackageManager.
#pragma once
#include "winrt.h"

// IPackageManager2 to IPackageManager11 of MANAGER, an object that implements
// IPackageManager. E_NOINTERFACE for every other identifier.
u32 package_manager_part(void *manager, const void *which, void **out);
