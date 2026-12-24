// SPDX-License-Identifier: MIT
// Direct calls through a type library opened by a Win32 program. See
// typelib_own.h.
#include "automation.h"

typedef struct { Variant *args; int32_t *ids; u32 count, named; } Params;
enum {
    VT_R4 = 4, VT_ERROR = 10, BAD_ARG = 0x80070057u, NO_MEMORY = 0x8007000eu, MISMATCH = 0x80020005u,
    NOT_IMPLEMENTED = 0x80004001u
};
extern void *malloc(size_t);
extern void free(void *);
#define WxeVariantChangeType VariantChangeType
#include "typelib_own.h"

u32 wxe_library_type_info(const void *data, u32 bytes, const void *library, const void *iid, void **out) {
    return own_type_info((TypeSource){.data = data, .bytes = bytes}, library, iid, (TypeObject **)out);
}
