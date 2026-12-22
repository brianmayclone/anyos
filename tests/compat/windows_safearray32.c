// SPDX-License-Identifier: MIT
// PE32 guest probe. OLEAUT32 imports are by ordinal only.
#include <stdint.h>

typedef uint32_t U;
typedef int32_t I;
typedef uint16_t W;
typedef struct { U count; I lower; } Bound;
typedef struct {
    W dims, features;
    U element_size, locks;
    void *data;
    Bound bounds[1];
} Array;
_Static_assert(sizeof(Array) == 24, "PE32 SAFEARRAY layout");
#define API __declspec(dllimport) __stdcall
API __declspec(noreturn) void ExitProcess(U);
API uintptr_t LoadLibraryA(const char *);
API uintptr_t GetModuleHandleW(const W *);
API void *GetProcAddress(uintptr_t, const char *);
API int FreeLibrary(uintptr_t);
API U GetLastError(void);
API int SysReAllocStringLen(W **, const W *, U);
API void SysFreeString(W *);
API U SysStringLen(const W *);
API Array *SafeArrayCreate(W, U, const Bound *);
API U SafeArrayDestroy(Array *);
API U SafeArrayGetDim(Array *);
API U SafeArrayGetUBound(Array *, U, I *);
API U SafeArrayGetLBound(Array *, U, I *);
API U SafeArrayGetElement(Array *, const I *, void *);
API U SafeArrayPutElement(Array *, const I *, const void *);
API U SafeArrayCopy(Array *, Array **);

enum { VT_I4 = 3, VT_BSTR = 8 };
#define BAD_INDEX 0x8002000bu
#define ARRAY_LOCKED 0x8002000du

static void dynamic_exports(void) {
    uintptr_t ole = LoadLibraryA("OLEAUT32.dll"), cab = LoadLibraryA("cabinet.dll");
    uintptr_t shell = LoadLibraryA("shlwapi.dll"), msi = LoadLibraryA("msi.dll");
    if (!ole || !cab || !shell || !msi || ole == cab || ole == shell ||
        GetModuleHandleW(L"oleaut32.dll") != ole)
        ExitProcess(40);
    static const struct { U ordinal; const char *name; } entries[] = {
        {2, "SysAllocString"}, {4, "SysAllocStringLen"}, {5, "SysReAllocStringLen"},
        {6, "SysFreeString"}, {7, "SysStringLen"}, {8, "VariantInit"},
        {9, "VariantClear"}, {10, "VariantCopy"}, {12, "VariantChangeType"},
        {15, "SafeArrayCreate"}, {16, "SafeArrayDestroy"}, {17, "SafeArrayGetDim"},
        {19, "SafeArrayGetUBound"}, {20, "SafeArrayGetLBound"}, {25, "SafeArrayGetElement"},
        {26, "SafeArrayPutElement"}, {27, "SafeArrayCopy"}, {147, "VariantChangeTypeEx"},
        {149, "SysStringByteLen"}, {150, "SysAllocStringByteLen"},
        {200, "GetErrorInfo"}, {201, "SetErrorInfo"}
    };
    for (U i = 0; i < sizeof entries / sizeof *entries; ++i) {
        void *fn = GetProcAddress(ole, entries[i].name);
        if (!fn || fn != GetProcAddress(ole, (const char *)entries[i].ordinal))
            ExitProcess(50 + i);
    }
    if (GetProcAddress(ole, (const char *)5) != SysReAllocStringLen ||
        GetProcAddress(ole, (const char *)20) != SafeArrayGetLBound)
        ExitProcess(41);
    void *fdi = GetProcAddress(cab, (const char *)20);
    if (!fdi || fdi != GetProcAddress(cab, "FDICreate") || fdi == SafeArrayGetLBound)
        ExitProcess(42);
    void *stream = GetProcAddress(shell, (const char *)12);
    if (!stream || stream != GetProcAddress(shell, "SHCreateMemStream") ||
        stream == GetProcAddress(ole, (const char *)12))
        ExitProcess(43);
    void *ui = GetProcAddress(msi, (const char *)136);
    if (!ui || ui != GetProcAddress(msi, "MsiSetExternalUIA"))
        ExitProcess(44);
    if (GetProcAddress(ole, (const char *)136) || GetLastError() != 127 ||
        GetProcAddress(ole, (const char *)219) || GetLastError() != 127)
        ExitProcess(45);
    if (!FreeLibrary(msi) || !FreeLibrary(shell) || !FreeLibrary(cab) || !FreeLibrary(ole))
        ExitProcess(46);
}

static void integers(void) {
    Bound bounds[] = {{3, -2}, {2, 7}};
    Array *a = SafeArrayCreate(VT_I4, 2, bounds), *copy = 0;
    if (!a || SafeArrayGetDim(a) != 2 || a->element_size != 4 || a->locks)
        ExitProcess(10);
    I lower, upper;
    for (U d = 1; d <= 2; ++d) {
        if (SafeArrayGetLBound(a, d, &lower) || SafeArrayGetUBound(a, d, &upper) ||
            lower != bounds[d-1].lower || upper != lower + (I)bounds[d-1].count - 1)
            ExitProcess(11);
    }
    if (SafeArrayGetLBound(a, 0, &lower) != BAD_INDEX ||
        SafeArrayGetUBound(a, 3, &upper) != BAD_INDEX)
        ExitProcess(12);
    I at[2] = {-2, 7}, value = 0;
    for (at[1] = 7; at[1] <= 8; ++at[1])
        for (at[0] = -2; at[0] <= 0; ++at[0]) {
            value = 10 * at[1] + at[0];
            if (SafeArrayPutElement(a, at, &value))
                ExitProcess(13);
        }
    at[0] = -3; at[1] = 7;
    if (SafeArrayPutElement(a, at, &value) != BAD_INDEX)
        ExitProcess(14);
    at[0] = 0; at[1] = 9;
    if (SafeArrayGetElement(a, at, &value) != BAD_INDEX || a->locks)
        ExitProcess(15);
    if (SafeArrayCopy(a, &copy) || !copy || copy == a || copy->data == a->data)
        ExitProcess(16);
    ++a->locks;
    if (SafeArrayDestroy(a) != ARRAY_LOCKED)
        ExitProcess(17);
    --a->locks;
    if (SafeArrayDestroy(a))
        ExitProcess(18);
    for (at[1] = 7; at[1] <= 8; ++at[1])
        for (at[0] = -2; at[0] <= 0; ++at[0])
            if (SafeArrayGetElement(copy, at, &value) || value != 10 * at[1] + at[0])
                ExitProcess(19);
    if (SafeArrayDestroy(copy))
        ExitProcess(20);
}

static int matches(const W *s) {
    return s && SysStringLen(s) == 3 && s[0] == 'A' && !s[1] && s[2] == 'B' && !s[3];
}

static void strings(void) {
    Bound bounds = {1, 5};
    I at = 5;
    Array *a = SafeArrayCreate(VT_BSTR, 1, &bounds), *copy = 0;
    if (!a || SafeArrayGetDim(a) != 1 || a->element_size != sizeof(W *))
        ExitProcess(30);
    W *s = 0, *out = 0;
    if (!SysReAllocStringLen(&s, L"old", 3) || !SysReAllocStringLen(&s, L"A\0B", 3) ||
        !matches(s))
        ExitProcess(31);
    // Put takes a BSTR directly. Get writes a separately owned BSTR.
    if (SafeArrayPutElement(a, &at, s))
        ExitProcess(32);
    s[0] = 'Z';
    if (SafeArrayGetElement(a, &at, &out) || !matches(out) || out == s)
        ExitProcess(33);
    out[2] = 'Y';
    if (SafeArrayCopy(a, &copy) || !copy || copy == a ||
        SafeArrayPutElement(a, &at, s) || SafeArrayDestroy(a))
        ExitProcess(34);
    SysFreeString(s);
    SysFreeString(out);
    out = 0;
    if (SafeArrayGetElement(copy, &at, &out) || SafeArrayDestroy(copy) || !matches(out))
        ExitProcess(35);
    SysFreeString(out);
}

void mainCRTStartup(void) {
    dynamic_exports();
    integers();
    strings();
    ExitProcess(0);
}
