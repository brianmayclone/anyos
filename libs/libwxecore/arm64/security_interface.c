// SPDX-License-Identifier: MIT
// SSPI discovery for applications with optional authentication. No packages
// are available on ARM64 yet. Every attempted security operation fails.
#include "../secur32.c"
typedef unsigned U;
#define UNSUPPORTED 0x80090302u
#define NO_PACKAGE 0x80090305u
#define BAD_HANDLE 0x80090301u
#include "sspi_table.h"

static U enumerate(U *count, void **out) {
    if (!count || !out) return BAD_HANDLE;
    *count = 0;
    *out = NULL;
    return 0;
}
static U query(const void *name, void **out) {
    if (!name || !out) return BAD_HANDLE;
    *out = NULL;
    return NO_PACKAGE;
}
static const struct function_table api = {
    1, enumerate, unsupported, unsupported, unsupported, NULL,
    unsupported, unsupported, unsupported, unsupported, unsupported, unsupported,
    unsupported, unsupported, unsupported, unsupported, unsupported, query,
    NULL, NULL, unsupported, unsupported, unsupported, NULL, unsupported,
    unsupported, unsupported, unsupported, unsupported, unsupported, NULL,
    unsupported, unsupported
};
EXPORT const struct function_table *InitSecurityInterfaceA(void) { return &api; }
EXPORT const struct function_table *InitSecurityInterfaceW(void) { return &api; }
EXPORT U EnumerateSecurityPackagesA(U *n, void **p) { return enumerate(n, p); }
EXPORT U EnumerateSecurityPackagesW(U *n, void **p) { return enumerate(n, p); }
EXPORT U QuerySecurityPackageInfoW(const void *name, void **p) { return query(name, p); }
EXPORT U QuerySecurityPackageInfoA(const void *name, void **p) { return query(name, p); }
