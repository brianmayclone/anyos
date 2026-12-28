// SPDX-License-Identifier: MIT
#include "package_manager.h"

// A program for a newer Windows takes the interface of a method for granted
// and does not test the pointer. So every interface exists. Searches are
// answered from the packages of the user. There is no engine behind this class
// that stages or provisions packages, and those methods say so.
enum { NO_INTERFACE = 0x80004002, NOT_IMPL = 0x80004001, POINTER = 0x80004003, NOMEM = 0x8007000e };
enum { INTERFACES = 10 };
// PackageTypes. Zero selects the main packages as well.
enum { TYPE_MAIN = 1 };
// Methods of IPackageManager, counted from QueryInterface.
enum { FIND_ALL = 11, FIND_BY_USER = 12, FIND_BY_FAMILY = 19, FIND_BY_USER_FAMILY = 20 };

typedef struct {
    void *const *table;
    u32 refs;
    const u8 *iid;
    void *manager;
} Part;

static const u8 identifiers[INTERFACES][16] = {
    {0x8d, 0xd0, 0xaa, 0xf7, 0x40, 0x08, 0xf2, 0x46, 0xb5, 0xd8, 0xca, 0xd4, 0x76, 0x93, 0xa0, 0x95},
    {0x48, 0x99, 0xad, 0xda, 0xf1, 0x36, 0xa7, 0x41, 0x91, 0x88, 0xbc, 0x26, 0x3e, 0x0d, 0xcb, 0x72},
    {0x63, 0x99, 0x71, 0x3c, 0xb6, 0xba, 0xbf, 0x46, 0x8f, 0xf7, 0xda, 0x47, 0x19, 0x23, 0x0a, 0xe6},
    {0x17, 0x31, 0x1f, 0x71, 0xfd, 0x1a, 0x13, 0x43, 0x97, 0x8c, 0x9b, 0xb6, 0xe1, 0xb8, 0x64, 0xa7},
    {0x09, 0xe9, 0x47, 0x08, 0xcd, 0x53, 0x4f, 0x4e, 0x83, 0x2e, 0x57, 0xd1, 0x80, 0xf6, 0xe4, 0x47},
    {0xf4, 0x54, 0x86, 0xf2, 0xa7, 0x2b, 0x80, 0x4b, 0x88, 0xd6, 0xbe, 0x15, 0xf9, 0xa2, 0x3f, 0xba},
    {0x30, 0x53, 0x57, 0xb8, 0x98, 0x12, 0xe2, 0x4e, 0x80, 0xee, 0x7f, 0x65, 0x9c, 0x5d, 0x27, 0x82},
    {0x35, 0x90, 0xa7, 0x1a, 0x71, 0xcc, 0x2e, 0x4b, 0x80, 0xa6, 0xc7, 0x04, 0x1d, 0x85, 0x79, 0xa7},
    {0x7e, 0xd0, 0xd7, 0xa7, 0x66, 0x2e, 0x93, 0x40, 0xae, 0xd5, 0xe0, 0x93, 0xed, 0x87, 0xb3, 0xbb},
    {0x24, 0x0b, 0x95, 0x12, 0x7e, 0xc7, 0xa7, 0x4e, 0x88, 0x59, 0x32, 0x53, 0x18, 0x07, 0x4e, 0x15},
};

static int same(const void *which, const u8 *iid) {
    const u8 *bytes = which;
    for (u32 i = 0; i < 16; i++)
        if (bytes[i] != iid[i]) return 0;
    return 1;
}
static u32 __stdcall retain(Part *p) { return __atomic_add_fetch(&p->refs, 1, __ATOMIC_RELAXED); }
static u32 __stdcall release(Part *p) {
    u32 refs = __atomic_sub_fetch(&p->refs, 1, __ATOMIC_ACQ_REL);
    if (!refs) {
        (*(u32(__stdcall ***)(void *))p->manager)[2](p->manager);
        free(p);
    }
    return refs;
}
static u32 __stdcall query(Part *p, const void *which, void **out) {
    if (!which || !out) return POINTER;
    if (same(which, p->iid)) {
        retain(p);
        *out = p;
        return 0;
    }
    return (*(u32(__stdcall ***)(void *, const void *, void **))p->manager)[0](p->manager, which, out);
}
static u32 __stdcall interfaces(Part *p, u32 *count, void **out) {
    return (*(u32(__stdcall ***)(void *, u32 *, void **))p->manager)[3](p->manager, count, out);
}
static u32 __stdcall classname(Part *p, void **out) {
    return (*(u32(__stdcall ***)(void *, void **))p->manager)[4](p->manager, out);
}
static u32 __stdcall trust(Part *p, u32 *out) {
    return (*(u32(__stdcall ***)(void *, u32 *))p->manager)[5](p->manager, out);
}

// Unsupported methods, by the number of their arguments: a 32-bit method takes
// them from the stack itself. The last one receives the result.
typedef void *A;
static u32 nothing(void **out) {
    if (!out) return POINTER;
    *out = NULL;
    return NOT_IMPL;
}
#define UNUSED __attribute__((unused))
static u32 __stdcall none1(UNUSED Part *p, void **out) { return nothing(out); }
static u32 __stdcall none2(UNUSED Part *p, UNUSED A a, void **out) { return nothing(out); }
static u32 __stdcall none3(UNUSED Part *p, UNUSED A a, UNUSED A b, void **out) { return nothing(out); }
static u32 __stdcall none4(UNUSED Part *p, UNUSED A a, UNUSED A b, UNUSED A c, void **out) { return nothing(out); }
static u32 __stdcall none5(UNUSED Part *p, UNUSED A a, UNUSED A b, UNUSED A c, UNUSED A d, void **out) { return nothing(out); }
static u32 __stdcall none6(UNUSED Part *p, UNUSED A a, UNUSED A b, UNUSED A c, UNUSED A d, UNUSED A e, void **out) { return nothing(out); }
static u32 __stdcall none7(UNUSED Part *p, UNUSED A a, UNUSED A b, UNUSED A c, UNUSED A d, UNUSED A e, UNUSED A f, void **out) { return nothing(out); }
static u32 __stdcall none8(UNUSED Part *p, UNUSED A a, UNUSED A b, UNUSED A c, UNUSED A d, UNUSED A e, UNUSED A f, UNUSED A g, void **out) { return nothing(out); }
// Methods without a result.
static u32 __stdcall refuse1(UNUSED Part *p, UNUSED A a) { return NOT_IMPL; }
static u32 __stdcall refuse2(UNUSED Part *p, UNUSED A a, UNUSED u32 b) { return NOT_IMPL; }

static u32 __stdcall stub_preference(UNUSED Part *p, UNUSED A family, u32 *out) {
    if (!out) return POINTER;
    *out = 0;
    return NOT_IMPL;
}

// The inventory holds main packages and does not know other types.
static u32 __stdcall find_all(Part *p, u32 types, void **out) {
    if (!out) return POINTER;
    *out = NULL;
    if (types && !(types & TYPE_MAIN)) return NOT_IMPL;
    return (*(u32(__stdcall ***)(void *, void **))p->manager)[FIND_ALL](p->manager, out);
}
static u32 __stdcall find_by_user(Part *p, void *user, u32 types, void **out) {
    if (!out) return POINTER;
    *out = NULL;
    if (types && !(types & TYPE_MAIN)) return NOT_IMPL;
    return (*(u32(__stdcall ***)(void *, void *, void **))p->manager)[FIND_BY_USER](p->manager, user, out);
}
static u32 __stdcall find_by_family(Part *p, void *family, u32 types, void **out) {
    if (!out) return POINTER;
    *out = NULL;
    if (types && !(types & TYPE_MAIN)) return NOT_IMPL;
    return (*(u32(__stdcall ***)(void *, void *, void **))p->manager)[FIND_BY_FAMILY](p->manager, family, out);
}
static u32 __stdcall find_by_user_family(Part *p, void *user, void *family, u32 types, void **out) {
    if (!out) return POINTER;
    *out = NULL;
    if (types && !(types & TYPE_MAIN)) return NOT_IMPL;
    return (*(u32(__stdcall ***)(void *, void *, void *, void **))p->manager)[FIND_BY_USER_FAMILY](p->manager, user, family, out);
}

// In the order of the Windows metadata.
#define BASE query, retain, release, interfaces, classname, trust
static void *const part2[] = {BASE, none3, none4, none4, find_all, find_by_user,
                              none4, none5, find_by_family, find_by_user_family, none2};
static void *const part3[] = {BASE, none2, none5, refuse2, none5, none2, none1, none1, none4,
                              none2, refuse1, refuse2, none2, none2, none5, none3};
static void *const part4[] = {BASE, none1};
static void *const part5[] = {BASE, none7, none7, none6, none1};
static void *const part6[] = {BASE, none2, none4, none4, none8, none8, none7};
static void *const part7[] = {BASE, none8};
static void *const part8[] = {BASE, none2};
static void *const part9[] = {BASE, none1, none3, none3, none3, none3, refuse2, stub_preference};
static void *const part10[] = {BASE, none3};
static void *const part11[] = {BASE, none3};
static void *const *const tables[INTERFACES] = {part2, part3, part4, part5, part6,
                                                part7, part8, part9, part10, part11};

u32 package_manager_part(void *manager, const void *which, void **out) {
    *out = NULL;
    for (u32 i = 0; i < INTERFACES; i++) {
        if (!same(which, identifiers[i])) continue;
        Part *p = CoTaskMemAlloc(sizeof *p);
        if (!p) return NOMEM;
        *p = (Part){tables[i], 1, identifiers[i], manager};
        (*(u32(__stdcall ***)(void *))manager)[1](manager);
        *out = p;
        return 0;
    }
    return NO_INTERFACE;
}
