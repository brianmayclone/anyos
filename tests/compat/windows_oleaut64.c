// SPDX-License-Identifier: MIT
// PE32+ Automation arrays, coercions, dates and regional formats. OLEAUT32
// is imported by ordinal only. Exit code 0 is success, otherwise the line.
#include <stdint.h>
typedef uint32_t U;
typedef uint16_t W;
typedef struct { W type, pad[3]; union { int64_t i; double d; float f; W *s; int16_t b; int n; void *p; } u; void *more; } Variant;
typedef struct { W dims, flags; U width, locks; void *data; struct { U count; int lower; } bounds[2]; } Array;
typedef struct { U count; int lower; } Bound;
typedef struct { W year, month, weekday, day, hour, minute, second, ms; } Time;
_Static_assert(sizeof(Variant) == 24 && sizeof(Array) == 40, "Win64 layout");
#define API __declspec(dllimport)
API _Noreturn void ExitProcess(U);
API int GetLocaleInfoW(U, U, void *, int), GetDateFormatW(U, U, const Time *, const W *, W *, int);
API int GetTimeFormatW(U, U, const Time *, const W *, W *, int), GetDateFormatEx(const W *, U, const Time *, const W *, W *, int, const W *);
API W *SysAllocString(const W *);
API void SysFreeString(W *);
API U SysStringLen(const W *), VariantClear(Variant *), VariantCopy(Variant *, const Variant *), VariantCopyInd(Variant *, const Variant *);
API U VariantChangeType(Variant *, const Variant *, W, W), VariantChangeTypeEx(Variant *, const Variant *, U, W, W);
API Array *SafeArrayCreate(W, U, const Bound *), *SafeArrayCreateVector(W, int, U);
API U SafeArrayDestroy(Array *), SafeArrayGetElemsize(Array *), SafeArrayGetVartype(Array *, W *), SafeArrayAccessData(Array *, void **);
API U SafeArrayUnaccessData(Array *), SafeArrayUnlock(Array *), SafeArrayPtrOfIndex(Array *, const int *, void **), SafeArrayCopy(Array *, Array **);
API U SafeArrayPutElement(Array *, const int *, void *), SafeArrayGetElement(Array *, const int *, void *);
API U SafeArrayDestroyData(Array *), SafeArrayAllocData(Array *), SafeArrayRedim(Array *, const Bound *);
API U VarR8FromStr(const W *, U, U, double *), VarBstrFromR8(double, U, U, W **), VarBstrFromR4(float, U, U, W **), VarBstrFromDate(double, U, U, W **);
API U VarDateFromStr(const W *, U, U, double *), VarBoolFromStr(const W *, U, U, int16_t *), VarCmp(const Variant *, const Variant *, U, U);
API int SystemTimeToVariantTime(const Time *, double *), VariantTimeToSystemTime(double, Time *);
API U VarBstrCat(const W *, const W *, W **), VarBstrCmp(const W *, const W *, U, U), CreateErrorInfo(void **), LoadTypeLib(const W *, void **);
int _fltused = 1;
#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)
#define US 0x409u
#define DE 0x407u
#define MISMATCH 0x80020005u
#define OVERFLOWED 0x8002000au
#define LOCKED 0x8002000du

static int same(const W *a, const W *b) {
    while (*a && *a == *b) ++a, ++b;
    return *a == *b;
}
static int take(W *s, const W *want) {
    int ok = s && same(s, want);
    SysFreeString(s);
    return ok;
}
static void arrays(void) {
    Bound box[2] = {{3, -1}, {2, 5}};
    Array *a = SafeArrayCreate(8, 2, box), *copy = 0;
    W type = 0;
    CHECK(a && SafeArrayGetElemsize(a) == 8 && ((U *)a)[-1] == 8 && !SafeArrayGetVartype(a, &type) && type == 8);
    int at[2] = {1, 6};
    W *text = SysAllocString(L"cell"), *back = 0, **slot = 0;
    CHECK(!SafeArrayPutElement(a, at, text) && !SafeArrayPtrOfIndex(a, at, (void **)&slot));
    CHECK(slot == (W **)a->data + 5 && same(*slot, L"cell") && *slot != text);
    CHECK(!SafeArrayCopy(a, &copy) && !SafeArrayDestroy(a) && !SafeArrayGetElement(copy, at, &back) && take(back, L"cell"));
    at[1] = 7;
    CHECK(SafeArrayGetElement(copy, at, &back) == 0x8002000bu && !SafeArrayDestroy(copy));
    SysFreeString(text);
    Array *v = SafeArrayCreateVector(12, 0, 4);
    Variant *items;
    CHECK(v && v->dims == 1 && v->width == 24 && !SafeArrayAccessData(v, (void **)&items) && v->locks == 1);
    items[3] = (Variant){.type = 8, .u.s = SysAllocString(L"x")};
    CHECK(SafeArrayDestroy(v) == LOCKED && !SafeArrayUnaccessData(v) && SafeArrayUnlock(v) == 0x8000ffffu);
    Variant holder = {.type = 0x200c, .u.p = v}, other = {0};
    CHECK(!VariantCopy(&other, &holder) && other.u.p != v && !VariantClear(&holder));
    v = other.u.p;
    CHECK(same(((Variant *)v->data)[3].u.s, L"x"));
    CHECK(!SafeArrayRedim(v, &(Bound){2, 1}) && v->bounds[0].count == 2 && v->bounds[0].lower == 1);
    CHECK(!SafeArrayDestroyData(v) && !v->data && !SafeArrayAllocData(v) && v->data && !SafeArrayDestroy(v));
    a = SafeArrayCreateVector(3, 0, 2);
    CHECK(a && !SafeArrayDestroyData(a) && !SafeArrayDestroy(a));
}
static void numbers(void) {
    W *s;
    double d;
    CHECK(!VarBstrFromR8(1234.5, US, 0, &s) && take(s, L"1234.5"));
    CHECK(!VarBstrFromR8(1234.5, DE, 0, &s) && take(s, L"1234,5"));
    CHECK(!VarBstrFromR8(-0.0625, US, 0, &s) && take(s, L"-0.0625"));
    CHECK(!VarBstrFromR8(0.1 + 0.2, US, 0, &s) && take(s, L"0.3"));
    CHECK(!VarBstrFromR8(1e20, US, 0, &s) && take(s, L"1E+20"));
    CHECK(!VarBstrFromR8(1.5e-7, US, 0, &s) && take(s, L"1.5E-07"));
    CHECK(!VarBstrFromR8(100000, US, 0, &s) && take(s, L"100000") && !VarBstrFromR4(0.1f, US, 0, &s) && take(s, L"0.1"));
    CHECK(!VarR8FromStr(L" 1.234,5 ", DE, 0, &d) && d == 1234.5 && !VarR8FromStr(L"-1,234.5e2", US, 0, &d) && d == -123450);
    CHECK(VarR8FromStr(L"12x", US, 0, &d) == MISMATCH && VarR8FromStr(L"", US, 0, &d) == MISMATCH);
    CHECK(VarR8FromStr(L"1e999", US, 0, &d) == OVERFLOWED);
    Variant v = {.type = 5, .u.d = 2.5}, r = {0};
    CHECK(!VariantChangeType(&r, &v, 0, 3) && r.type == 3 && r.u.n == 2); // round half to even
    v.u.d = 3.5;
    CHECK(!VariantChangeType(&r, &v, 0, 3) && r.u.n == 4 && !VariantChangeType(&r, &v, 0, 6) && r.u.i == 35000);
    CHECK(!VariantChangeTypeEx(&r, &r, DE, 0, 8) && r.type == 8 && same(r.u.s, L"3,5"));
    CHECK(!VariantChangeTypeEx(&r, &r, DE, 0, 5) && r.type == 5 && r.u.d == 3.5);
    v.u.d = 1e10;
    CHECK(VariantChangeType(&r, &v, 0, 3) == OVERFLOWED && r.type == 5 && !VariantChangeType(&r, &v, 0, 20) && r.u.i == 10000000000);
    CHECK(!VariantChangeType(&r, &r, 0, 8) && same(r.u.s, L"10000000000") && !VariantClear(&r));
    v.u.d = 12.25;
    CHECK(!VariantChangeType(&r, &v, 0, 14) && !VariantChangeType(&r, &r, 0, 5) && r.u.d == 12.25);
    Variant ref = {.type = 0x4005, .u.p = &v.u.d};
    CHECK(!VariantCopyInd(&r, &ref) && r.type == 5 && r.u.d == 12.25 && VarCmp(&r, &ref, US, 0) == 1);
    r.u.d = 13;
    int16_t b = 5;
    CHECK(VarCmp(&r, &v, US, 0) == 2 && !VarBoolFromStr(L"True", US, 0, &b) && b == -1);
    CHECK(!VarBoolFromStr(L"0", US, 0, &b) && !b && VarBoolFromStr(L"maybe", US, 0, &b) == MISMATCH);
    CHECK(!VarBstrCat(0, 0, &s) && take(s, L""));
    W *x = SysAllocString(L"ab"), *y = SysAllocString(L"AC");
    CHECK(!VarBstrCat(x, y, &s) && SysStringLen(s) == 4 && take(s, L"abAC") && VarBstrCmp(x, y, US, 1) == 0 && VarBstrCmp(x, x, US, 0) == 1);
    SysFreeString(x), SysFreeString(y);
}
static void dates(void) {
    Time t = {2026, 12, 0, 22, 18, 30, 15, 0}, back;
    double d;
    W *s, text[64];
    CHECK(SystemTimeToVariantTime(&t, &d) && (int)d == 46378 && VariantTimeToSystemTime(d, &back));
    CHECK(back.year == 2026 && back.month == 12 && back.day == 22 && back.weekday == 2 && back.hour == 18 && back.minute == 30 && back.second == 15);
    CHECK(VariantTimeToSystemTime(0, &back) && back.year == 1899 && back.month == 12 && back.day == 30 && back.weekday == 6);
    CHECK(VariantTimeToSystemTime(-1.25, &back) && back.day == 29 && back.hour == 6 && !VariantTimeToSystemTime(3e6, &back));
    CHECK(!VarBstrFromDate(d, DE, 0, &s) && take(s, L"22.12.2026 18:30:15") && !VarBstrFromDate(d, US, 0, &s) && take(s, L"12/22/2026 6:30:15 PM"));
    CHECK(!VarBstrFromDate(0.5, DE, 0, &s) && take(s, L"12:00:00"));
    CHECK(!VarDateFromStr(L"22.12.2026 18:30:15", DE, 0, &d) && VariantTimeToSystemTime(d, &back) && back.month == 12 && back.second == 15);
    CHECK(!VarDateFromStr(L"3/4/2026", US, 0, &d) && VariantTimeToSystemTime(d, &back) && back.month == 3 && back.day == 4);
    CHECK(!VarDateFromStr(L"3.4.2026", DE, 0, &d) && VariantTimeToSystemTime(d, &back) && back.month == 4 && back.day == 3);
    CHECK(!VarDateFromStr(L"2026-02-28T07:05:00", US, 0, &d) && VariantTimeToSystemTime(d, &back) && back.day == 28 && back.hour == 7);
    CHECK(!VarDateFromStr(L"1 March 2026 6:05 PM", US, 0, &d) && VariantTimeToSystemTime(d, &back) && back.month == 3 && back.day == 1 && back.hour == 18);
    CHECK(VarDateFromStr(L"30.2.2026", DE, 0, &d) == MISMATCH && VarDateFromStr(L"hello", US, 0, &d) == MISMATCH);
    CHECK(GetDateFormatW(DE, 0, &t, L"dddd, d. MMMM yyyy 'um'", text, 64) == 31 && same(text, L"Dienstag, 22. Dezember 2026 um"));
    CHECK(GetDateFormatW(US, 0, &t, L"ddd MMM dd yy", 0, 0) == 14 && GetDateFormatW(US, 0, &t, L"ddd MMM dd yy", text, 64) == 14 && same(text, L"Tue Dec 22 26"));
    CHECK(GetTimeFormatW(US, 2, &t, 0, text, 64) == 8 && same(text, L"6:30 PM") && GetTimeFormatW(DE, 0, &t, 0, text, 64) == 9 && same(text, L"18:30:15"));
    CHECK(GetDateFormatEx(L"de-DE", 1, &t, 0, text, 64, 0) == 11 && same(text, L"22.12.2026"));
    t.day = 32;
    CHECK(!GetDateFormatW(US, 0, &t, L"d", text, 64));
}
static void regions(void) {
    W text[32];
    U n = 0;
    CHECK(GetLocaleInfoW(DE, 0x0e, text, 32) == 2 && text[0] == ',' && GetLocaleInfoW(US, 0x0e, text, 32) == 2 && text[0] == '.');
    CHECK(GetLocaleInfoW(DE, 0x14, text, 32) == 2 && text[0] == 0x20ac && GetLocaleInfoW(0x809, 0x15, text, 32) == 4 && same(text, L"GBP"));
    CHECK(GetLocaleInfoW(DE, 0x20000021, &n, 2) == 2 && n == 1 && GetLocaleInfoW(DE, 0x20000005, &n, 2) == 2 && n == 49);
    CHECK(!GetLocaleInfoW(DE, 0x2000000e, &n, 2) && !GetLocaleInfoW(DE, 0x20000010, &n, 2));
}
void start(void) {
    arrays();
    numbers();
    dates();
    regions();
    void *info = 0, *library = (void *)1;
    CHECK(!CreateErrorInfo(&info) && info && !((U (*)(void *))(*(void ***)info)[2])(info));
    CHECK(LoadTypeLib(L"C:\\missing.tlb", &library) && !library);
    ExitProcess(0);
}
