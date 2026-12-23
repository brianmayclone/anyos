// SPDX-License-Identifier: MIT
// RoGetParameterizedTypeInstanceIID against interface ids that the public
// Windows SDK headers declare. PE32 and PE32+.
#include <stdint.h>
typedef uint32_t U;
typedef uint16_t W;
typedef struct { U a; W b, c; uint8_t d[8]; } Guid;
#define API __declspec(dllimport) __stdcall
API void ExitProcess(U);
typedef struct Builder Builder;
typedef struct Locator Locator;
struct Builder {
    const struct {
        U (__stdcall *interface_)(Builder *, Guid);
        U (__stdcall *delegate)(Builder *, Guid);
        U (__stdcall *group)(Builder *, const W *, const W *, const Guid *);
        U (__stdcall *group_parameterized)(Builder *, const W *, U, const W *const *);
        U (__stdcall *class_)(Builder *, const W *, const W *, const Guid *);
        U (__stdcall *class_parameterized)(Builder *, const W *, U, const W *const *);
        U (__stdcall *struct_)(Builder *, const W *, U, const W *const *);
        U (__stdcall *enum_)(Builder *, const W *, const W *);
        U (__stdcall *parameterized)(Builder *, Guid, U);
        U (__stdcall *parameterized_delegate)(Builder *, Guid, U);
    } *table;
};
struct Locator { const struct { U (__stdcall *locate)(const Locator *, const W *, Builder *); } *table; };
API U RoGetParameterizedTypeInstanceIID(U, const W *const *, const Locator *, Guid *, void **);
API const char *RoParameterizedTypeExtraGetTypeSignature(void *);
API int RoFreeParameterizedTypeExtra(void *);

static const Guid vector = {0x913337e9, 0x11a1, 0x4345, {0xa3, 0xa2, 0x4e, 0x7f, 0x95, 0x6e, 0x22, 0x2d}};
static const Guid map = {0x3c2925fe, 0x8519, 0x45c1, {0xaa, 0x79, 0x19, 0x7b, 0x67, 0x18, 0xc1, 0xc1}};
static const Guid reference = {0x61c17706, 0x2d65, 0x11e0, {0x9a, 0xe8, 0xd4, 0x85, 0x64, 0x01, 0x54, 0x72}};
static int same(const W *a, const W *b) {
    while (*a && *a == *b) ++a, ++b;
    return *a == *b;
}
static int text(const char *a, const char *b) {
    while (*a && *a == *b) ++a, ++b;
    return *a == *b;
}
static int equal(const Guid *a, const Guid *b) {
    for (U i = 0; i < 16; ++i)
        if (((const uint8_t *)a)[i] != ((const uint8_t *)b)[i]) return 0;
    return 1;
}
static U __stdcall locate(const Locator *self, const W *name, Builder *b) {
    (void)self;
    if (same(name, L"IVector`1")) return b->table->parameterized(b, vector, 1);
    if (same(name, L"IMap`2")) return b->table->parameterized(b, map, 2);
    if (same(name, L"IReference`1")) return b->table->parameterized(b, reference, 1);
    if (same(name, L"N.Kind")) return b->table->enum_(b, name, L"Int32");
    if (same(name, L"N.Point")) return b->table->struct_(b, name, 2, (const W *[]){L"Single", L"N.Kind"});
    if (same(name, L"N.Class")) return b->table->class_(b, name, L"N.IClass", &reference);
    if (same(name, L"N.List")) return b->table->class_parameterized(b, name, 2, (const W *[]){L"IVector`1", L"String"});
    if (same(name, L"N.Silent")) return 0;
    return 0x80070002;
}
#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)
static U get(U count, const W *const *names, Guid *iid, void **extra) {
    static const __typeof__(*((Locator *)0)->table) table = {locate};
    static const Locator locator = {&table};
    return RoGetParameterizedTypeInstanceIID(count, names, &locator, iid, extra);
}
void mainCRTStartup(void) {
    static const Guid vector_string = {0x98b9acc1, 0x4b56, 0x532e, {0xac, 0x73, 0x03, 0xd5, 0x29, 0x1c, 0xca, 0x90}};
    static const Guid map_object = {0x1b0d3570, 0x0877, 0x5ec2, {0x8a, 0x2c, 0x3b, 0x95, 0x39, 0x50, 0x6a, 0xca}};
    static const Guid reference_int = {0x548cefbd, 0xbc8a, 0x5fa0, {0x8d, 0xf2, 0x95, 0x74, 0x40, 0xfc, 0x8b, 0xf4}};
    Guid iid;
    void *extra;
    CHECK(!get(2, (const W *[]){L"IVector`1", L"String"}, &iid, 0) && equal(&iid, &vector_string));
    CHECK(!get(3, (const W *[]){L"IMap`2", L"String", L"Object"}, &iid, 0) && equal(&iid, &map_object));
    CHECK(!get(2, (const W *[]){L"IReference`1", L"Int32"}, &iid, &extra) && equal(&iid, &reference_int));
    CHECK(text(RoParameterizedTypeExtraGetTypeSignature(extra), "pinterface({61c17706-2d65-11e0-9ae8-d48564015472};i4)"));
    RoFreeParameterizedTypeExtra(extra);
    CHECK(!get(4, (const W *[]){L"IMap`2", L"N.Point", L"IVector`1", L"N.List"}, &iid, &extra));
    CHECK(text(RoParameterizedTypeExtraGetTypeSignature(extra),
               "pinterface({3c2925fe-8519-45c1-aa79-197b6718c1c1};struct(N.Point;f4;enum(N.Kind;i4));"
               "pinterface({913337e9-11a1-4345-a3a2-4e7f956e222d};rc(N.List;"
               "pinterface({913337e9-11a1-4345-a3a2-4e7f956e222d};string))))"));
    RoFreeParameterizedTypeExtra(extra);
    CHECK(!get(2, (const W *[]){L"IVector`1", L"N.Class"}, &iid, &extra));
    CHECK(text(RoParameterizedTypeExtraGetTypeSignature(extra),
               "pinterface({913337e9-11a1-4345-a3a2-4e7f956e222d};rc(N.Class;{61c17706-2d65-11e0-9ae8-d48564015472}))"));
    RoFreeParameterizedTypeExtra(extra);
    CHECK(get(1, (const W *[]){L"IVector`1"}, &iid, &extra) >> 31 && !extra);             // Argument missing
    CHECK(get(3, (const W *[]){L"IVector`1", L"String", L"String"}, &iid, 0) >> 31);      // One too many
    CHECK(get(2, (const W *[]){L"IVector`1", L"N.Unknown"}, &iid, 0) == 0x80070002);      // The locator's own error
    CHECK(get(2, (const W *[]){L"IVector`1", L"N.Silent"}, &iid, 0) >> 31);               // Nothing described
    ExitProcess(0);
}
