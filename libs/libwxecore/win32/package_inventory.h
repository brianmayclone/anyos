// SPDX-License-Identifier: MIT
// The packages that the current user has registered, and the parts of their
// names: Name_Version_Architecture_ResourceId_PublisherId.
#pragma once
#include "winrt.h"

enum { PACKAGE_NAME = 128, PACKAGE_FAMILY = 65, PACKAGE_PUBLISHER_ID = 14 }; // with the terminator

typedef struct PackageEntry {
    struct PackageEntry *next;
    u32 length, split; // units with the terminator, units of the first part
    u16 name[];
} PackageEntry;
// Without FAMILY and FULL every package matches. SPLIT is the length of the
// name in FAMILY, or of the whole FULL.
typedef struct {
    const u16 *family;
    u32 split, count, units;
    PackageEntry *head;
    const u16 *full;
} PackageSearch;

// Below HKEY_CURRENT_USER. Each package has a key with the values PackageID
// and PackageRootFolder.
extern const u16 package_repository[];

int package_name_char(u16 c);
int package_same(const u16 *a, const u16 *b, u32 units); // ignores the case
u32 package_length(const u16 *text);
u32 package_family_split(const u16 *family);              // 0 if it is not valid
u32 package_match(const PackageSearch *search, const u16 *full, u32 units);
// Win32 error codes. The caller frees HEAD also after an error.
int package_find(PackageSearch *search);
void package_free(PackageEntry *head);
// A string value of a registered package. UNITS includes the terminator.
int package_value(const u16 *full, const u16 *value, u16 *out, u32 units);
int package_register(const u16 *full, const u16 *root);
int package_unregister(const u16 *full);
