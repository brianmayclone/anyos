// SPDX-License-Identifier: MIT
// OLE Automation strings carry a byte count independent of embedded NULs.
// The linker exports the public names and the OLEAUT32 import ordinals.
#include "automation.h"

extern void *malloc(size_t);
extern void free(void *);

u16 *__stdcall SysAllocStringLen(const u16 *s, u32 n) {
    if (n > (UINT32_MAX - 6) / 2)
        return NULL;
    u32 *base = malloc(6 + n * 2);
    if (!base)
        return NULL;
    *base = n * 2;
    u16 *text = (u16 *)(base + 1);
    for (u32 i = 0; i < n; ++i)
        text[i] = s ? s[i] : 0;
    text[n] = 0;
    return text;
}

u16 *__stdcall SysAllocString(const u16 *s) {
    if (!s)
        return NULL;
    u32 n = 0;
    while (s[n])
        ++n;
    return SysAllocStringLen(s, n);
}

void __stdcall SysFreeString(u16 *s) {
    if (s)
        free((u32 *)s - 1);
}
u32 __stdcall SysStringByteLen(const u16 *s) { return s ? ((const u32 *)s)[-1] : 0; }
u32 __stdcall SysStringLen(const u16 *s) { return SysStringByteLen(s) / 2; }

void __stdcall VariantInit(Variant *value) {
    if (value)
        *value = (Variant){0};
}

u32 __stdcall VariantClear(Variant *value) {
    if (!value)
        return 0x80070057;
    u16 type = value->type & ~VT_BYREF;
    // Arrays and records require separate destruction protocols. Never
    // erase an unsupported tag and lose the caller's ownership information.
    if (!(type <= 14 || (type >= 16 && type <= 23)) || (type == 12 && !(value->type & VT_BYREF)))
        return 0x80020008; // DISP_E_BADVARTYPE
    if (!(value->type & VT_BYREF)) {
        if (type == VT_BSTR)
            SysFreeString(value->string);
        if ((type == VT_UNKNOWN || type == VT_DISPATCH) && value->object) {
            typedef u32(__stdcall *Release)(void *);
            const Release *vt = *(const Release **)value->object;
            vt[2](value->object);
        }
    }
    VariantInit(value);
    return 0;
}
