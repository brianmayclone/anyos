// SPDX-License-Identifier: MIT
// Single OLEAUT32 conversions, the library version and descriptors without a
// type. The exit code names the first check that failed.
typedef unsigned U;
typedef unsigned short W;
#define API __declspec(dllimport)
typedef struct { W dims, flags; U width, locks; void *data; struct { U count; int lower; } bounds[2]; } Array;
API U OaBuildVersion(void);
API U LHashValOfNameSys(int, U, const W *);
API U LHashValOfNameSysA(int, U, const char *);
API U VarI2FromStr(const W *, U, U, short *);
API U VarI4FromStr(const W *, U, U, int *);
API U VarI8FromStr(const W *, U, U, long long *);
API U VarCyFromStr(const W *, U, U, long long *);
API U VarR4FromStr(const W *, U, U, float *);
API U VarI4FromR8(double, int *);
API U VarBstrFromI2(short, U, U, W **);
API U VarBstrFromI8(long long, U, U, W **);
API U VarBstrFromCy(long long, U, U, W **);
API U SysStringLen(const W *);
API void SysFreeString(W *);
API W *SysAllocString(const W *);
API U SafeArrayAllocDescriptor(U, Array **);
API U SafeArrayAllocData(Array *);
API U SafeArrayPutElement(Array *, const int *, void *);
API U SafeArrayGetElement(Array *, const int *, void *);
API U SafeArrayDestroyDescriptor(Array *);
API U SafeArrayDestroy(Array *);
API _Noreturn void ExitProcess(U);
int _fltused;

static int same(W *text, const W *want) {
    U i = 0;
    if (!text) return 0;
    while (want[i] && text[i] == want[i]) ++i;
    int equal = !want[i] && !text[i] && SysStringLen(text) == i;
    SysFreeString(text);
    return equal;
}
#define CHECK(n, what) do { if (!(what)) ExitProcess(n); } while (0)
enum { US = 0x409, GERMAN = 0x407 };
#define MISMATCH 0x80020005u
#define OVERFLOWED 0x8002000au

void mainCRTStartup(void) {
    short s = 7;
    int i = 7;
    long long l = 7;
    float f = 7;
    W *text = 0;
    CHECK(1, OaBuildVersion() >> 16 >= 30);
    CHECK(2, LHashValOfNameSysA(3, US, "Count") == LHashValOfNameSys(3, US, L"Count") && LHashValOfNameSysA(3, US, "Count"));
    CHECK(3, !VarI2FromStr(L" -1,234 ", US, 0, &s) && s == -1234);
    CHECK(4, VarI2FromStr(L"32768", US, 0, &s) == OVERFLOWED && s == -1234);
    CHECK(5, VarI2FromStr(L"12a", US, 0, &s) == MISMATCH && VarI2FromStr(0, US, 0, &s) == MISMATCH);
    CHECK(6, !VarI4FromStr(L"-2147483648", US, 0, &i) && i == -2147483647 - 1);
    CHECK(7, !VarI4FromStr(L"1.5e2", US, 0, &i) && i == 150);
    CHECK(8, !VarI4FromStr(L"2.5", US, 0, &i) && i == 2); // half to even
    CHECK(9, !VarI8FromStr(L"9223372036854775807", US, 0, &l) && l == 9223372036854775807ll);
    CHECK(10, VarI8FromStr(L"9223372036854775808", US, 0, &l) == OVERFLOWED);
    CHECK(11, !VarCyFromStr(L"1234567890123.4567", US, 0, &l) && l == 12345678901234567ll);
    CHECK(12, !VarCyFromStr(L"1.234,5", GERMAN, 0, &l) && l == 12345000);
    CHECK(13, !VarR4FromStr(L"0.25", US, 0, &f) && f == 0.25f);
    CHECK(14, !VarI4FromR8(3.5, &i) && i == 4 && VarI4FromR8(3e9, &i) == OVERFLOWED);
    CHECK(15, !VarBstrFromI2(-32768, US, 0, &text) && same(text, L"-32768"));
    CHECK(16, !VarBstrFromI8(-9223372036854775807ll - 1, US, 0, &text) && same(text, L"-9223372036854775808"));
    CHECK(17, !VarBstrFromCy(-12345000, GERMAN, 0, &text) && same(text, L"-1234,5"));

    Array *a = 0;
    int at[2] = {2, 1};
    CHECK(20, !SafeArrayAllocDescriptor(2, &a) && a && a->dims == 2 && !a->data && !a->width);
    CHECK(21, SafeArrayAllocData(a)); // no width yet
    CHECK(22, !SafeArrayDestroyDescriptor(a));
    CHECK(23, !SafeArrayAllocDescriptor(2, &a));
    a->width = 4;
    a->bounds[0].count = 3, a->bounds[1].count = 4;
    CHECK(24, !SafeArrayAllocData(a) && a->data);
    i = 4711;
    CHECK(25, !SafeArrayPutElement(a, at, &i));
    i = 0;
    CHECK(26, !SafeArrayGetElement(a, at, &i) && i == 4711);
    CHECK(27, !SafeArrayDestroy(a));
    CHECK(28, !SafeArrayAllocDescriptor(1, &a));
    a->flags = 0x100; // strings
    a->width = sizeof(void *);
    a->bounds[0].count = 2;
    CHECK(29, !SafeArrayAllocData(a));
    at[0] = 1;
    text = SysAllocString(L"Zelle");
    CHECK(30, !SafeArrayPutElement(a, at, text));
    SysFreeString(text);
    CHECK(31, !SafeArrayGetElement(a, at, &text) && same(text, L"Zelle"));
    CHECK(32, !SafeArrayDestroy(a));
    ExitProcess(0);
}
