// SPDX-License-Identifier: MIT
// PE32 SafeArrayRedim, ordinal 40. Can also link against native i386 Automation.
#include <stddef.h>
#include <stdint.h>
#include "../../libs/libwxecore/win32/automation.h"

u32 __stdcall SafeArrayRedim(SafeArray *, const SafeBound *);
#define CHECK(condition, code) do { if (!(condition)) return code; } while (0)
#define INVALID 0x80070057u
#define LOCKED 0x8002000du
#define OOM 0x8007000eu

static int dimensions(void) {
    SafeBound dims[] = {{2,-2}, {2,5}};
    SafeArray *a = SafeArrayCreate(VT_I4, 2, dims);
    int32_t at[] = {-1,6}, n = 123;
    CHECK(a && !SafeArrayPutElement(a, at, &n), 10);
    SafeBound next = {3,-10};
    CHECK(SafeArrayRedim(NULL, &next) == INVALID && SafeArrayRedim(a, NULL) == INVALID, 11);
    ++a->locks;
    CHECK(SafeArrayRedim(a, &next) == LOCKED && a->locks == 1, 12);
    --a->locks;
    a->flags |= 0x10; // FADF_FIXEDSIZE
    CHECK(SafeArrayRedim(a, &next) == INVALID, 13);
    a->flags &= ~0x10;
    CHECK(SafeArrayRedim(a, &(SafeBound){2, INT32_MAX}) == INVALID, 14);
    CHECK(SafeArrayRedim(a, &(SafeBound){0x40000000, 0}) == OOM, 15);
    CHECK(!SafeArrayGetElement(a, at, &n) && n == 123 && !a->locks, 16);
    CHECK(!SafeArrayRedim(a, &next), 17);
    CHECK(!SafeArrayGetLBound(a, 1, &n) && n == -2 &&
          !SafeArrayGetLBound(a, 2, &n) && n == -10 &&
          !SafeArrayGetUBound(a, 2, &n) && n == -8, 18);
    at[1] = -9;
    CHECK(!SafeArrayGetElement(a, at, &n) && n == 123, 19);
    at[1] = -8;
    CHECK(!SafeArrayGetElement(a, at, &n) && !n, 20);
    CHECK(!SafeArrayRedim(a, &(SafeBound){1,0}) && !SafeArrayRedim(a, &next), 21);
    at[1] = -9;
    CHECK(!SafeArrayGetElement(a, at, &n) && !n, 22);
    CHECK(!SafeArrayRedim(a, &(SafeBound){0,1}) && !SafeArrayGetUBound(a, 2, &n) &&
          !n && !SafeArrayRedim(a, &next) && !SafeArrayDestroy(a), 23);
    return 0;
}

static u32 refs = 1;
static u32 __stdcall retain(void *obj) { (void)obj; return ++refs; }
static u32 __stdcall release(void *obj) { (void)obj; return --refs; }
static int ownership(void) {
    SafeBound two = {2,0}, three = {3,0}, one = {1,0};
    int32_t i = 0, j = 1;
    void *vt[] = {NULL, retain, release};
    void **obj = vt;
    SafeArray *a = SafeArrayCreate(VT_UNKNOWN, 1, &two);
    CHECK(a && !SafeArrayPutElement(a, &i, &obj) && !SafeArrayPutElement(a, &j, &obj), 30);
    CHECK(refs == 3 && !SafeArrayRedim(a, &three) && refs == 3, 31);
    CHECK(!SafeArrayRedim(a, &one) && refs == 2 && !SafeArrayDestroy(a) && refs == 1, 32);

    a = SafeArrayCreate(VT_BSTR, 1, &two);
    u16 *s = SysAllocStringLen(L"x\0y", 3);
    CHECK(a && s && !SafeArrayPutElement(a, &i, s) && !SafeArrayPutElement(a, &j, s), 33);
    SysFreeString(s);
    CHECK(!SafeArrayRedim(a, &three) && !SafeArrayRedim(a, &one) && !SafeArrayRedim(a, &two), 34);
    CHECK(!SafeArrayGetElement(a, &i, &s) && s && SysStringLen(s) == 3 && s[2] == 'y', 35);
    SysFreeString(s);
    s = (u16 *)1;
    CHECK(!SafeArrayGetElement(a, &j, &s) && !s && !SafeArrayDestroy(a), 36);

    a = SafeArrayCreate(VT_VARIANT, 1, &two);
    SafeArray *child = SafeArrayCreate(VT_I4, 1, &one);
    CHECK(a && child, 37);
    Variant *values = a->data;
    values[1] = (Variant){.type = VT_ARRAY | VT_I4, .object = child};
    ++child->locks;
    CHECK(SafeArrayRedim(a, &one) == LOCKED && a->bounds[0].count == 2 &&
          !a->locks && values[1].object == child, 38);
    --child->locks;
    CHECK(!SafeArrayRedim(a, &one) && !SafeArrayDestroy(a), 39);
    return 0;
}

static int run(void) {
    int rc = dimensions();
    return rc ? rc : ownership();
}
#ifdef _WIN32
__declspec(dllimport) __declspec(noreturn) void __stdcall ExitProcess(u32);
void mainCRTStartup(void) { ExitProcess(run()); }
#endif
