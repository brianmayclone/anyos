// SPDX-License-Identifier: MIT
#pragma once
#include "runtime.h"

enum {
    VT_EMPTY = 0, VT_NULL = 1, VT_I4 = 3, VT_BSTR = 8, VT_DISPATCH = 9,
    VT_BOOL = 11, VT_UNKNOWN = 13, VT_BYREF = 0x4000
};

typedef struct {
    u16 type, reserved[3];
    union {
        uint64_t bits;
        u16 *string;
        int16_t boolean;
        int32_t number;
        void *object;
    };
} Variant;
_Static_assert(sizeof(Variant) == 16 && offsetof(Variant, bits) == 8, "PE32 VARIANT layout");

u16 *__stdcall SysAllocStringLen(const u16 *, u32);
u16 *__stdcall SysAllocString(const u16 *);
void __stdcall SysFreeString(u16 *);
u32 __stdcall SysStringLen(const u16 *);
u32 __stdcall SysStringByteLen(const u16 *);
void __stdcall VariantInit(Variant *);
u32 __stdcall VariantClear(Variant *);
