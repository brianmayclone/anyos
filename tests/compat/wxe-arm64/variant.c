// SPDX-License-Identifier: MIT
// OLE Automation ownership, by-reference copies and coercion on Windows ARM64.
#include <stdint.h>
#include <stddef.h>

typedef uint16_t W;
typedef unsigned HR;
typedef struct {
    W type, reserved[3];
    union {
        uint64_t bits;
        int32_t number;
        W *text;
        void *object;
        void *record[2];
    };
} Variant;
_Static_assert(sizeof(Variant) == 24 && offsetof(Variant, bits) == 8, "VARIANT");
enum { I4 = 3, R8 = 5, BSTR = 8, ARRAY = 0x2000, BYREF = 0x4000 };
#define I __declspec(dllimport)
I W *SysAllocString(const W *);
I W *SysAllocStringLen(const W *, unsigned);
I W *SysAllocStringByteLen(const char *, unsigned);
I int SysReAllocStringLen(W **, const W *, unsigned);
I unsigned SysStringLen(const W *);
I unsigned SysStringByteLen(const W *);
I void SysFreeString(W *);
I void VariantInit(Variant *);
I HR VariantClear(Variant *);
I HR VariantCopy(Variant *, const Variant *);
I HR VariantCopyInd(Variant *, const Variant *);
I HR VariantChangeType(Variant *, const Variant *, W, W);
I HR VariantChangeTypeEx(Variant *, const Variant *, unsigned, W, W);
I void *SafeArrayCreateVector(W, int, unsigned);
I HR SafeArrayPutElement(void *, const int *, void *);
I HR SafeArrayGetElement(void *, const int *, void *);
I HR SafeArrayLock(void *);
I HR SafeArrayUnlock(void *);
I __declspec(noreturn) void ExitProcess(unsigned);
#define CHECK(code, cond) do { if (!(cond)) ExitProcess(code); } while (0)

void mainCRTStartup(void) {
    W *s = SysAllocStringLen(L"x\0yz", 4);
    CHECK(10, s && SysStringLen(s) == 4 && SysStringByteLen(s) == 8 && s[3] == 'z' && !s[4]);
    CHECK(11, SysReAllocStringLen(&s, s + 2, 2) && s[0] == 'y' && s[1] == 'z' && !s[2]);
    SysFreeString(s);
    Variant a, b;
    VariantInit(&a);
    VariantInit(&b);
    CHECK(12, !a.type && !b.type);
    a.type = BSTR;
    a.text = SysAllocStringByteLen("A\0B", 3);
    CHECK(13, a.text && !VariantCopy(&b, &a) && b.type == BSTR && b.text != a.text);
    CHECK(14, !VariantClear(&a) && !a.type && SysStringByteLen(b.text) == 3 &&
              b.text[0] == 'A' && b.text[1] == 'B' && !b.text[2]);
    int32_t n = -271;
    a.type = BYREF | I4;
    a.object = &n;
    CHECK(15, !VariantCopyInd(&b, &a) && !VariantClear(&a));
    n = 0;
    CHECK(16, b.type == I4 && b.number == -271);
    CHECK(17, !VariantChangeType(&b, &b, 0, BSTR) && b.type == BSTR &&
              SysStringLen(b.text) == 4 && b.text[0] == '-' && b.text[3] == '1');
    CHECK(18, !VariantChangeType(&b, &b, 0, I4) && b.number == -271 && b.type == I4);
    a.type = BSTR;
    a.text = SysAllocString(L"17.5");
    CHECK(19, a.text && !VariantChangeTypeEx(&b, &a, 0x409, 0, R8) &&
              b.type == R8 && b.bits == UINT64_C(0x4031800000000000));
    CHECK(20, !VariantClear(&b));
    b.type = ARRAY | BSTR;
    b.object = SafeArrayCreateVector(BSTR, -2, 3);
    int index = -1;
    CHECK(21, b.object && !SafeArrayPutElement(b.object, &index, a.text));
    CHECK(22, !VariantCopy(&a, &b) && a.object != b.object && !VariantClear(&b));
    s = NULL;
    CHECK(23, !SafeArrayGetElement(a.object, &index, &s) && SysStringLen(s) == 4 && s[2] == '.');
    SysFreeString(s);
    CHECK(24, !SafeArrayLock(a.object) && VariantClear(&a) == 0x8002000du);
    CHECK(25, !SafeArrayUnlock(a.object) && !VariantClear(&a));
    a.type = BSTR;
    a.text = SysAllocString(L"invalid");
    CHECK(26, a.text && VariantChangeType(&b, &a, 0, I4) == 0x80020005u && !b.type);
    CHECK(27, !VariantClear(&a));
    ExitProcess(42);
}
