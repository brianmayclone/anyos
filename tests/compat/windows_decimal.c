// SPDX-License-Identifier: MIT
// The decimal functions of OLE Automation, by name and by number, as compilers
// use them for constants. Exit 0 or the failing line.
#include <stdint.h>
#define API(type) __declspec(dllimport) type __stdcall
__declspec(noreturn) API(void) ExitProcess(uint32_t);
API(uintptr_t) LoadLibraryW(const uint16_t *);
API(void *) GetProcAddress(uintptr_t, const char *);
#define CHECK(x) if (!(x)) ExitProcess(__LINE__)
typedef struct { uint16_t reserved; uint8_t scale, sign; uint32_t high; uint64_t low; } Decimal;
typedef uint32_t (__stdcall *Two)(const Decimal *, const Decimal *, Decimal *);
int _fltused;

void mainCRTStartup(void) {
    uintptr_t dll = LoadLibraryW(L"oleaut32.dll");
    uint32_t (__stdcall *integer)(int32_t, Decimal *) = GetProcAddress(dll, (const char *)192);
    uint32_t (__stdcall *wide)(int64_t, Decimal *) = GetProcAddress(dll, "VarDecFromI8");
    uint32_t (__stdcall *real)(double, Decimal *) = GetProcAddress(dll, (const char *)194);
    uint32_t (__stdcall *compare)(const Decimal *, const Decimal *) = GetProcAddress(dll, "VarDecCmp");
    uint32_t (__stdcall *to_real)(const Decimal *, double *) = GetProcAddress(dll, "VarR8FromDec");
    uint32_t (__stdcall *to_integer)(const Decimal *, int64_t *) = GetProcAddress(dll, "VarI8FromDec");
    Two add = GetProcAddress(dll, "VarDecAdd"), multiply = GetProcAddress(dll, "VarDecMul"), divide = GetProcAddress(dll, "VarDecDiv");
    CHECK(dll && integer && wide && real && compare && to_real && to_integer && add && multiply && divide);
    CHECK((void *)integer == GetProcAddress(dll, "VarDecFromI4"));
    Decimal a = {0}, b = {0}, c = {0}, three = {0};
    CHECK(!integer(-3000000, &a) && a.sign == 0x80 && !a.scale && !a.high && a.low == 3000000);
    CHECK(!real(2.25, &b) && b.scale == 2 && !b.sign && b.low == 225);
    CHECK(!add(&a, &b, &c) && c.sign == 0x80 && c.scale == 2 && c.low == 299999775);
    CHECK(!wide(INT64_C(-9000000000000000000), &a) && multiply(&a, &a, &c) == 0x8002000a);
    CHECK(!integer(3, &three) && !integer(1, &a) && !divide(&a, &three, &c) && c.scale == 28);
    CHECK(c.high == 180700362u && c.low == UINT64_C(1492662673464448341));
    CHECK(compare(&c, &a) == 0 && compare(&a, &c) == 2 && compare(&a, &a) == 1);
    double d = 0;
    int64_t n = 0;
    CHECK(!to_real(&b, &d) && d == 2.25 && !to_integer(&b, &n) && n == 2);
    ExitProcess(0);
}
