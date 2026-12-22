// SPDX-License-Identifier: MIT
// Native freestanding i386 exercise of the PE32 implementation.
// clang -m32 -std=c11 -ffreestanding -fshort-wchar -fno-stack-protector -fno-builtin \
//  -Os -ffunction-sections -fdata-sections -Wl,--gc-sections -nostdlib -static \
//  tests/compat/windows_safearray.c libs/libwxecore/win32/automation.c -o /tmp/arrays
#include "../../libs/libwxecore/win32/automation.h"

#define CHECK(expr) do { if (!(expr)) return __LINE__; } while (0)
static u32 arena[16384], used;
static int allocations, fail_after = -1;
void *malloc(size_t size) {
    if (!fail_after || size > sizeof arena - used * 4 - 8) return 0;
    if (fail_after > 0) --fail_after;
    ++allocations;
    arena[used++] = 1;
    u32 *p = arena + used;
    used += (size + 3) / 4;
    return p;
}
void free(void *p) {
    if (!p) return;
    if (((u32 *)p)[-1] != 1) __builtin_trap();
    ((u32 *)p)[-1] = 0;
    --allocations;
}
void *memset(void *dst, int c, size_t n) {
    for (size_t i = 0; i < n; ++i) ((uint8_t *)dst)[i] = c;
    return dst;
}
void *memcpy(void *dst, const void *src, size_t n) {
    for (size_t i = 0; i < n; ++i) ((uint8_t *)dst)[i] = ((const uint8_t *)src)[i];
    return dst;
}

static int bounds(void) {
    const SafeBound dims[] = {{2,-2},{3,8}};
    const SafeBound huge[] = {{65536,0},{65536,0}};
    CHECK(!SafeArrayCreate(VT_EMPTY, 2, dims));
    CHECK(!SafeArrayCreate(VT_ARRAY | VT_I2, 1, dims));
    CHECK(!SafeArrayCreate(VT_BYREF | VT_I4, 1, dims));
    CHECK(!SafeArrayCreate(VT_UI1, 2, huge));
    CHECK(!SafeArrayCreate(VT_I4, 1, &(SafeBound){2,INT32_MAX}));
    CHECK(!SafeArrayCreate(VT_I4, 0, dims));
    CHECK(!SafeArrayCreate(VT_I4, 1, NULL));
    SafeArray *a = SafeArrayCreate(VT_I4, 2, dims), *b = a;
    CHECK(a && SafeArrayGetDim(a) == 2 && a->bounds[0].lower == 8);
    CHECK(!SafeArrayCopy(NULL, &b) && !b);
    int32_t x, idx[2] = {-1,9};
    CHECK(!SafeArrayGetLBound(a,1,&x) && x == -2);
    CHECK(!SafeArrayGetUBound(a,2,&x) && x == 10);
    CHECK(SafeArrayGetUBound(a,0,&x) == 0x8002000b);
    CHECK(SafeArrayGetElement(a,NULL,&x) == 0x80070057);
    CHECK(SafeArrayPutElement(a,idx,NULL) == 0x80070057);
    CHECK(!SafeArrayPutElement(a,idx,&x) && ((int32_t *)a->data)[3] == x);
    CHECK(!SafeArrayCopy(a,&b) && !SafeArrayDestroy(a));
    CHECK(!SafeArrayGetElement(b,idx,&x) && x == 10);
    idx[0] = INT32_MAX;
    CHECK(SafeArrayGetElement(b,idx,&x) == 0x8002000b);
    CHECK(!SafeArrayDestroy(b));
    return 0;
}

static int ownership(void) {
    SafeBound dim = {2,0};
    int32_t at = 0;
    SafeArray *a = SafeArrayCreate(VT_VARIANT,1,&dim);
    Variant original = {.type=VT_BSTR, .string=SysAllocStringByteLen("a\0b",3)};
    CHECK(a && original.string);
    CHECK(!SafeArrayPutElement(a,&at,&original));
    at = 1;
    CHECK(!SafeArrayPutElement(a,&at,&original));
    Variant parent = {.type=VT_ARRAY | VT_VARIANT, .object=a};
    Variant copy = {.type=VT_I4, .number=421};
    int before = allocations;
    fail_after = 2; // The descriptor and first BSTR succeed, the second fails.
    CHECK(VariantCopy(&copy,&parent) == 0x8007000e);
    CHECK(copy.type == VT_I4 && copy.number == 421 && allocations == before && !a->locks);
    CHECK(SafeArrayPutElement(a,&at,&original) == 0x8007000e);
    fail_after = -1;
    CHECK(!VariantCopy(&copy,&parent) && copy.object != a);
    ++a->locks;
    CHECK(VariantClear(&parent) == 0x8002000d && parent.object == a);
    --a->locks;
    CHECK(!VariantClear(&parent));
    Variant out;
    CHECK(!SafeArrayGetElement(copy.object,&at,&out));
    CHECK(out.type == VT_BSTR && out.string != original.string);
    CHECK(SysStringByteLen(out.string) == 3 && ((char *)out.string)[2] == 'b');
    CHECK(!VariantClear(&out) && !VariantClear(&copy) && !VariantClear(&original));
    a = SafeArrayCreate(VT_BSTR,1,&dim);
    CHECK(a && !SafeArrayPutElement(a,&at,NULL));
    u16 *s = SysAllocStringByteLen("X\0Y",3);
    CHECK(!SafeArrayPutElement(a,&at,s));
    CHECK(!SafeArrayPutElement(a,&at,((u16 **)a->data)[1]));
    SysFreeString(s);
    CHECK(!SafeArrayGetElement(a,&at,&s) && !SafeArrayDestroy(a));
    CHECK(SysStringByteLen(s)==3 && ((char *)s)[2]=='Y');
    SysFreeString(s);
    return 0;
}

static int nesting(void) {
    Variant value = {.type=VT_I4, .number=81};
    int32_t at = 0;
    for (unsigned depth = 1; depth <= 33; ++depth) {
        SafeArray *a = SafeArrayCreate(VT_VARIANT,1,&(SafeBound){1,0});
        CHECK(a);
        u32 hr = SafeArrayPutElement(a,&at,&value);
        if (depth == 33) {
            CHECK(hr == 0x80070057 && !a->locks);
            CHECK(((Variant *)a->data)->type == VT_EMPTY);
            CHECK(!SafeArrayDestroy(a));
            break;
        }
        CHECK(!hr && !VariantClear(&value));
        value = (Variant){.type=VT_ARRAY | VT_VARIANT, .object=a};
    }
    SafeArray *top = value.object;
    SafeArray *child = ((Variant *)top->data)->object;
    ++child->locks;
    CHECK(VariantClear(&value) == 0x8002000d && value.object == top);
    --child->locks;
    CHECK(!VariantClear(&value));
    return 0;
}

static u32 refs = 1;
static u32 __stdcall add(void *obj) { (void)obj; return ++refs; }
static u32 __stdcall drop(void *obj) { (void)obj; return --refs; }
static int interfaces(void) {
    void *vt[] = {NULL,add,drop};
    void **obj = vt;
    SafeArray *a = SafeArrayCreate(VT_UNKNOWN,1,&(SafeBound){1,1}), *b;
    int32_t at = 1;
    CHECK(a && !SafeArrayPutElement(a,&at,&obj) && refs == 2);
    CHECK(!SafeArrayCopy(a,&b) && refs == 3);
    CHECK(!SafeArrayPutElement(a,&at,NULL) && refs == 2);
    void *got;
    CHECK(!SafeArrayGetElement(b,&at,&got) && got == &obj && refs == 3);
    CHECK(!SafeArrayDestroy(b) && !SafeArrayDestroy(a) && refs == 2);
    CHECK(drop(got) == 1);
    return 0;
}
__attribute__((force_align_arg_pointer, noreturn)) void _start(void) {
    int rc = bounds();
    if (!rc) rc = ownership();
    if (!rc) rc = interfaces();
    if (!rc) rc = nesting();
    if (!rc && allocations) rc = 250;
    __asm__ volatile ("int $0x80" :: "a"(1), "b"(rc) : "memory");
    __builtin_unreachable();
}
