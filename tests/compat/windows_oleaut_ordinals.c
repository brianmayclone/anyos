// SPDX-License-Identifier: MIT
// OLEAUT32 by ordinal, as ATL imports it: arrays, text, numbers and dates,
// from the import table and from GetProcAddress. Exit 0, or the line.
typedef unsigned int u32;
typedef unsigned short u16;
#define API(type) __declspec(dllimport) type __stdcall
API(void) ExitProcess(u32);
API(void *) LoadLibraryA(const char *);
API(void *) GetProcAddress(void *, const char *);
API(u16 *) SysAllocString(const u16 *);
API(void) SysFreeString(u16 *);
API(u32) SysStringLen(const u16 *);
API(u32) VarUI4FromStr(const u16 *, u32, u32, u32 *);
API(u32) VarBstrCat(const u16 *, const u16 *, u16 **);
API(u32) VarBstrCmp(const u16 *, const u16 *, u32, u32);
API(void *) SafeArrayCreateVector(u16, int, u32);
API(u32) SafeArrayGetVartype(void *, u16 *);
API(u32) SafeArrayGetElemsize(void *);
API(u32) SafeArrayLock(void *);
API(u32) SafeArrayUnlock(void *);
API(u32) SafeArrayAccessData(void *, void **);
API(u32) SafeArrayUnaccessData(void *);
API(u32) SafeArrayDestroy(void *);
API(int) SystemTimeToVariantTime(const u16 *, double *);
API(int) VariantTimeToSystemTime(double, u16 *);

int _fltused;
#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)
void __stdcall start(void) {
    u32 n = 0;
    CHECK(!VarUI4FromStr(L"4021", 0x400, 0, &n) && n == 4021);
    CHECK(!VarUI4FromStr(L"4294967295", 0x400, 0, &n) && n == ~0u);
    CHECK(VarUI4FromStr(L"entry", 0x400, 0, &n) == 0x80020005u);
    CHECK(VarUI4FromStr(L"4294967296", 0x400, 0, &n) == 0x8002000au);

    u16 *a = SysAllocString(L"Pro"), *b = SysAllocString(L"xy"), *both;
    CHECK(!VarBstrCat(a, b, &both) && SysStringLen(both) == 5 && both[3] == 'x');
    CHECK(VarBstrCmp(a, a, 0x409, 0) == 1 && VarBstrCmp(a, b, 0x409, 0) == 0 && VarBstrCmp(b, a, 0x409, 0) == 2);
    SysFreeString(a), SysFreeString(b), SysFreeString(both);

    u16 type = 0;
    u32 *data;
    void *array = SafeArrayCreateVector(19, 0, 4);
    CHECK(array && !SafeArrayGetVartype(array, &type) && type == 19 && SafeArrayGetElemsize(array) == 4);
    CHECK(!SafeArrayAccessData(array, (void **)&data) && !data[3]);
    CHECK(SafeArrayDestroy(array) == 0x8002000du && !SafeArrayUnaccessData(array)); // DISP_E_ARRAYISLOCKED
    CHECK(!SafeArrayLock(array) && !SafeArrayUnlock(array) && !SafeArrayDestroy(array));

    // 24 December 2026, 18:00, a Thursday
    static const u16 eve[8] = {2026, 12, 0, 24, 18};
    double when = 0;
    u16 back[8];
    CHECK(SystemTimeToVariantTime(eve, &when) && when == 46380.75);
    CHECK(VariantTimeToSystemTime(when, back) && back[0] == 2026 && back[1] == 12 && back[2] == 4 && back[3] == 24 &&
          back[4] == 18 && !back[5]);
    CHECK(VariantTimeToSystemTime(-1.25, back) && back[0] == 1899 && back[1] == 12 && back[3] == 29 && back[4] == 6);

    void *library = LoadLibraryA("oleaut32.dll");
    CHECK(library && GetProcAddress(library, (const char *)277) == GetProcAddress(library, "VarUI4FromStr"));
    CHECK(GetProcAddress(library, (const char *)22) && !GetProcAddress(library, (const char *)999));
    ExitProcess(0);
}
