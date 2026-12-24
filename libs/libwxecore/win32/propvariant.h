// SPDX-License-Identifier: MIT
// PROPVARIANT: the values of document properties.
#pragma once
#include "automation.h"

enum {
    VT_LPSTR = 30, VT_LPWSTR = 31, VT_FILETIME = 64, VT_BLOB = 65, VT_STREAM = 66, VT_STORAGE = 67,
    VT_STREAMED_OBJECT = 68, VT_STORED_OBJECT = 69, VT_BLOB_OBJECT = 70, VT_CF = 71, VT_CLSID = 72,
    VT_VERSIONED_STREAM = 73, VT_VECTOR = 0x1000
};
// Same size as a VARIANT. A list is a BLOB with its bytes, or a vector.
typedef struct {
    u16 type, reserved[3];
    union {
        uint64_t bits;
        void *data;
        struct { u32 count; void *items; } list;
    };
} PropVariant;
_Static_assert(sizeof(PropVariant) == sizeof(Variant), "PROPVARIANT layout");
