// WXE currently has no installed SSPI providers. Expose that capability
// through the documented discovery interface. Fail all context operations
// explicitly, including attempts to negotiate, sign or encrypt messages.
#include <stdint.h>
#include <stddef.h>

#define EXPORT __declspec(dllexport)
#define SEC_E_UNSUPPORTED_FUNCTION 0x80090302u
#define SEC_E_SECPKG_NOT_FOUND 0x80090305u
#define SEC_E_INVALID_HANDLE 0x80090301u

typedef uint32_t (*operation)(void);
typedef uint32_t (*enumerate_fn)(uint32_t *, void **);
typedef uint32_t (*query_fn)(const void *, void **);

static uint32_t unsupported(void) {
    return SEC_E_UNSUPPORTED_FUNCTION;
}

static uint32_t enumerate(uint32_t *count, void **packages) {
    if (!count || !packages) return SEC_E_INVALID_HANDLE;
    *count = 0;
    *packages = NULL;
    return 0;
}

static uint32_t query(const void *name, void **info) {
    (void)name;
    if (info) *info = NULL;
    return SEC_E_SECPKG_NOT_FOUND;
}

// SECURITY_FUNCTION_TABLE, version 1. The ANSI and UTF-16 variants
// have identical layouts and neither needs to interpret a package name.
struct function_table {
    uint32_t version;
    enumerate_fn list;
    operation query_credentials, acquire, release, reserved2;
    operation init, accept, complete, destroy, apply, query_context;
    operation impersonate, revert, sign, verify, free_buffer;
    query_fn query_package;
    operation reserved3, reserved4, export_context, import_context, add_credentials;
    operation reserved8, query_token, encrypt, decrypt, set_context, set_credentials;
    operation change_password, reserved9, query_context_ex, query_credentials_ex;
};

static const struct function_table table = {
    1, enumerate, unsupported, unsupported, unsupported, NULL,
    unsupported, unsupported, unsupported, unsupported, unsupported, unsupported,
    unsupported, unsupported, unsupported, unsupported, unsupported, query,
    NULL, NULL, unsupported, unsupported, unsupported, NULL,
    unsupported, unsupported, unsupported, unsupported, unsupported,
    unsupported, NULL, unsupported, unsupported
};

EXPORT const struct function_table *InitSecurityInterfaceA(void) { return &table; }
EXPORT const struct function_table *InitSecurityInterfaceW(void) { return &table; }
EXPORT uint32_t EnumerateSecurityPackagesA(uint32_t *count, void **packages) { return enumerate(count, packages); }
EXPORT uint32_t EnumerateSecurityPackagesW(uint32_t *count, void **packages) { return enumerate(count, packages); }
EXPORT uint32_t QuerySecurityPackageInfoA(const char *name, void **out) { return query(name, out); }
EXPORT uint32_t QuerySecurityPackageInfoW(const uint16_t *name, void **out) { return query(name, out); }

#include "identity.h"
