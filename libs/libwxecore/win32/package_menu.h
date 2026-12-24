// SPDX-License-Identifier: MIT
// Start menu entries of the applications in a package. Windows lists packaged
// applications in the menu by themselves; here each gets a shortcut, as other
// programs have one, with the identity of the application in it.
#pragma once
#include "package_identity.h"

// Replaces the entries of the package. MANIFEST is its AppxManifest.xml.
u32 package_menu_add(const PackageIdentity *package, const u8 *manifest, u32 bytes);
void package_menu_remove(const PackageIdentity *package);
