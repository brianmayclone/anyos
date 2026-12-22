// SPDX-License-Identifier: MIT
#pragma once
#include <stddef.h>
#include <stdint.h>
typedef uint32_t u32;
typedef uint16_t u16;

enum {
    VT_EMPTY = 0, VT_NULL = 1, VT_I2 = 2, VT_I4 = 3, VT_BSTR = 8, VT_DISPATCH = 9,
    VT_BOOL = 11, VT_VARIANT = 12, VT_UNKNOWN = 13, VT_I1 = 16, VT_UI1 = 17,
    VT_UI2 = 18, VT_UI4 = 19, VT_INT = 22, VT_UINT = 23, VT_BYREF = 0x4000
};

typedef struct {
    u16 type, reserved[3];
    union {
        uint64_t bits;
        u16 *string;
        int16_t boolean;
        int32_t number;
        void *object;
        // The size of the union includes the two pointers of VT_RECORD
        // even though record destruction is not implemented.
        struct { void *record, *info; } record;
    };
} Variant;
_Static_assert(sizeof(Variant) == (sizeof(void *) == 8 ? 24 : 16) &&
               offsetof(Variant, bits) == 8, "VARIANT layout");

u16 *__stdcall SysAllocStringByteLen(const char *, u32);
u16 *__stdcall SysAllocStringLen(const u16 *, u32);
int __stdcall SysReAllocStringLen(u16 **, const u16 *, u32);
u16 *__stdcall SysAllocString(const u16 *);
void __stdcall SysFreeString(u16 *);
u32 __stdcall SysStringLen(const u16 *);
u32 __stdcall SysStringByteLen(const u16 *);
void __stdcall VariantInit(Variant *);
u32 __stdcall VariantClear(Variant *);
u32 __stdcall VariantCopy(Variant *, const Variant *);
u32 __stdcall VariantChangeType(Variant *, const Variant *, u16, u16);
u32 __stdcall VariantChangeTypeEx(Variant *, const Variant *, u32, u16, u16);
