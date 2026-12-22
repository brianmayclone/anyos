// SPDX-License-Identifier: MIT
// OLEAUT32 PE32 probe. Static imports are ordinal-only, checked by the builder.
#include <stdint.h>
typedef uint32_t U;
typedef uint16_t W;
typedef struct {
    W type, reserved[3];
    union { int32_t number; W *string; void *ref; uint64_t bits; };
} Variant;
typedef struct {
    Variant *args;
    int32_t *ids;
    U count, named;
} Params;
_Static_assert(sizeof(Variant) == 16 && sizeof(Params) == 16, "PE32 Automation ABI");
#define API __declspec(dllimport) __stdcall
API __declspec(noreturn) void ExitProcess(U);
API uintptr_t LoadLibraryA(const char *);
API void *GetProcAddress(uintptr_t, const char *);
API int FreeLibrary(uintptr_t);
API W *SysAllocStringLen(const W *, U);
API void SysFreeString(W *);
API U SysStringLen(const W *);
API U VariantClear(Variant *);
API U VariantCopyInd(Variant *, const Variant *);
API U DispGetParam(Params *, U, W, Variant *, U *);

enum { I2 = 2, I4 = 3, BSTR = 8, VARIANT = 12, BYREF = 0x4000 };
#define PARAM_NOT_FOUND 0x80020004u
#define TYPE_MISMATCH 0x80020005u
#define BAD_VARTYPE 0x80020008u
#define OVERFLOW 0x8002000au

static void indirect(void) {
    int32_t number = -1234;
    Variant arg = {.type = I4 | BYREF, .ref = &number};
    Variant copy = {0};
    if (VariantCopyInd(&copy, &arg) || copy.type != I4 || copy.number != -1234) ExitProcess(10);
    number = 987;
    if (copy.number != -1234 || arg.ref != &number || arg.type != (I4 | BYREF)) ExitProcess(11);
    if (VariantCopyInd(&arg, &arg) || arg.type != I4 || arg.number != 987) ExitProcess(12);
    W *s = SysAllocStringLen(L"x\0y", 3);
    if (!s) ExitProcess(13);
    Variant text = {.type = BSTR | BYREF, .ref = &s};
    if (VariantCopyInd(&copy, &text) || copy.type != BSTR || !copy.string ||
        copy.string == s || SysStringLen(copy.string) != 3) ExitProcess(14);
    if (VariantClear(&text) || SysStringLen(s) != 3 || s[2] != 'y') ExitProcess(15);
    SysFreeString(s);
    if (copy.string[0] != 'x' || copy.string[1] || copy.string[2] != 'y' || copy.string[3])
        ExitProcess(16);
    Variant wrapped = {.type = VARIANT | BYREF, .ref = &copy};
    if (VariantCopyInd(&arg, &wrapped) || arg.type != BSTR || !arg.string ||
        arg.string == copy.string || SysStringLen(arg.string) != 3 || arg.string[2] != 'y')
        ExitProcess(17);
    if (VariantClear(&copy) || VariantClear(&arg)) ExitProcess(18);
    Variant invalid = {.type = 15};
    if (VariantCopyInd(&copy, &invalid) != BAD_VARTYPE) ExitProcess(19);
}

static void parameters(void) {
    // Named arguments occupy the front. Position zero is the final array item.
    int32_t ids[] = {-3, 42}; // DISPID_PROPERTYPUT and an ordinary named argument
    int32_t number = 70000;
    W *s = SysAllocStringLen(L"123", 3);
    W *bad = SysAllocStringLen(L"abc", 3);
    if (!s || !bad) ExitProcess(20);
    Variant args[] = {
        {.type = I4, .number = 72},
        {.type = BSTR | BYREF, .ref = &s},
        {.type = BSTR, .string = bad},
        {.type = I4 | BYREF, .ref = &number},
    };
    Params p = {args, ids, 4, 2};
    Params only_named = {args, ids, 1, 1};
    Variant out = {0};
    U error = 0xffffffffu;
    if (DispGetParam(&only_named, 0, I4, &out, 0) || out.type != I4 || out.number != 72) ExitProcess(31);
    if (DispGetParam(&p, 0, I4, &out, 0) || out.type != I4 || out.number != number) ExitProcess(21);
    if (DispGetParam(&p, (U)-3, I2, &out, &error) || out.type != I2 || (W)out.number != 72)
        ExitProcess(22);
    if (DispGetParam(&p, 42, BSTR, &out, 0) || out.type != BSTR || !out.string ||
        out.string == s || SysStringLen(out.string) != 3 || out.string[2] != '3') ExitProcess(23);
    if (DispGetParam(&p, 42, I4, &out, 0) || out.type != I4 || out.number != 123) ExitProcess(24);
    if (DispGetParam(&p, 43, I4, &out, 0) != PARAM_NOT_FOUND) ExitProcess(25);
    if (DispGetParam(&p, 0, I2, &out, 0) != OVERFLOW) ExitProcess(26);
    error = 0xffffffffu;
    if (DispGetParam(&p, 1, I4, &out, &error) != TYPE_MISMATCH || error != 2) ExitProcess(27);
    if (DispGetParam(&p, 1, I4, &out, 0) != TYPE_MISMATCH) ExitProcess(28);
    if (DispGetParam(&p, 0, 15, &out, &error) != BAD_VARTYPE) ExitProcess(29);
    if (VariantClear(&out) || VariantClear(&args[2]) || VariantClear(&args[1]) ||
        SysStringLen(s) != 3 || s[0] != '1' || number != 70000) ExitProcess(30);
    SysFreeString(s);
}

void mainCRTStartup(void) {
    uintptr_t dll = LoadLibraryA("oleaut32.dll");
    if (!dll || GetProcAddress(dll, (const char *)11) != VariantCopyInd ||
        GetProcAddress(dll, "VariantCopyInd") != VariantCopyInd) ExitProcess(1);
    if (GetProcAddress(dll, (const char *)28) != DispGetParam ||
        GetProcAddress(dll, "DispGetParam") != DispGetParam || !FreeLibrary(dll)) ExitProcess(2);
    indirect();
    parameters();
    ExitProcess(0);
}
