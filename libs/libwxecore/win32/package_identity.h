// SPDX-License-Identifier: MIT
// What the manifest of a package says about it and its applications.
#pragma once
#include "package_inventory.h"

typedef struct {
    u32 architecture; // PROCESSOR_ARCHITECTURE_*
    uint64_t version;
    u16 name[51], resource[31], publisher_id[PACKAGE_PUBLISHER_ID];
    u16 family[PACKAGE_FAMILY], full[PACKAGE_NAME];
    u16 application[PACKAGE_FAMILY + 65]; // empty if no application has this program
    u16 root[260];
    u16 *publisher; // follows in the same allocation
} PackageIdentity;

// Reads AppxManifest.xml in ROOT. PROGRAM is the path of an executable below
// it and may be NULL. Win32 error codes, free() the result.
int package_read(const u16 *root, const u16 *program, PackageIdentity **out);
// From the text of a manifest.
int package_parse(const u8 *manifest, u32 bytes, const u16 *program, PackageIdentity **out);
// The registered package whose folder holds the program PATH of LENGTH units, or
// NULL. free() the result.
PackageIdentity *package_of(const u16 *path, u32 length);
// The package of this process, or NULL. The result stays valid. A process
// belongs to a package if its program lies in the folder of a registered one.
// Never use this for access control or code integrity.
const PackageIdentity *package_current(void);
