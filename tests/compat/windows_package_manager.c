// SPDX-License-Identifier: MIT
// The later interfaces of Windows.Management.Deployment.PackageManager: each
// one exists, shares its identity with the object, and every method either
// answers or fails with an error code and an empty result. In a 32-bit program
// each method takes exactly its own arguments from the stack.
// The exit code is the number of the failed check, 0 for success.
typedef unsigned U;
typedef unsigned short W;
#define API __declspec(dllimport) U __stdcall
API RoInitialize(U);
API RoActivateInstance(void *, void **);
API WindowsCreateString(const W *, U, void **);
API WindowsDeleteString(void *);
__declspec(dllimport) void __stdcall ExitProcess(U);

#define CHECK(n, ok) do { if (!(ok)) ExitProcess(n); } while (0)
#define CALL(o, slot, type) ((type)(*(void ***)(o))[slot])
typedef U(__stdcall *Query)(void *, const void *, void **);
typedef U(__stdcall *Count)(void *);
typedef void *A;
typedef U(__stdcall *F1)(A, A);
typedef U(__stdcall *F2)(A, A, A);
typedef U(__stdcall *F3)(A, A, A, A);
typedef U(__stdcall *F4)(A, A, A, A, A);
typedef U(__stdcall *F5)(A, A, A, A, A, A);
typedef U(__stdcall *F6)(A, A, A, A, A, A, A);
typedef U(__stdcall *F7)(A, A, A, A, A, A, A, A);
typedef U(__stdcall *F8)(A, A, A, A, A, A, A, A, A);

// The methods in the order of the Windows metadata: a digit is the number of
// arguments of one with a result at the end, a letter (a = 1) of one without.
static const struct { unsigned char iid[16]; const char *methods; } parts[] = {
    {{0x8d, 0xd0, 0xaa, 0xf7, 0x40, 0x08, 0xf2, 0x46, 0xb5, 0xd8, 0xca, 0xd4, 0x76, 0x93, 0xa0, 0x95}, "3442345342"},
    {{0x48, 0x99, 0xad, 0xda, 0xf1, 0x36, 0xa7, 0x41, 0x91, 0x88, 0xbc, 0x26, 0x3e, 0x0d, 0xcb, 0x72}, "25b521142ab2253"},
    {{0x63, 0x99, 0x71, 0x3c, 0xb6, 0xba, 0xbf, 0x46, 0x8f, 0xf7, 0xda, 0x47, 0x19, 0x23, 0x0a, 0xe6}, "1"},
    {{0x17, 0x31, 0x1f, 0x71, 0xfd, 0x1a, 0x13, 0x43, 0x97, 0x8c, 0x9b, 0xb6, 0xe1, 0xb8, 0x64, 0xa7}, "7761"},
    {{0x09, 0xe9, 0x47, 0x08, 0xcd, 0x53, 0x4f, 0x4e, 0x83, 0x2e, 0x57, 0xd1, 0x80, 0xf6, 0xe4, 0x47}, "244887"},
    {{0xf4, 0x54, 0x86, 0xf2, 0xa7, 0x2b, 0x80, 0x4b, 0x88, 0xd6, 0xbe, 0x15, 0xf9, 0xa2, 0x3f, 0xba}, "8"},
    {{0x30, 0x53, 0x57, 0xb8, 0x98, 0x12, 0xe2, 0x4e, 0x80, 0xee, 0x7f, 0x65, 0x9c, 0x5d, 0x27, 0x82}, "2"},
    {{0x35, 0x90, 0xa7, 0x1a, 0x71, 0xcc, 0x2e, 0x4b, 0x80, 0xa6, 0xc7, 0x04, 0x1d, 0x85, 0x79, 0xa7}, "13333b2"},
    {{0x7e, 0xd0, 0xd7, 0xa7, 0x66, 0x2e, 0x93, 0x40, 0xae, 0xd5, 0xe0, 0x93, 0xed, 0x87, 0xb3, 0xbb}, "3"},
    {{0x24, 0x0b, 0x95, 0x12, 0x7e, 0xc7, 0xa7, 0x4e, 0x88, 0x59, 0x32, 0x53, 0x18, 0x07, 0x4e, 0x15}, "3"},
};
static const unsigned char unknown[16] = {0, 0, 0, 0, 0, 0, 0, 0, 0xc0, 0, 0, 0, 0, 0, 0, 0x46};
static const unsigned char manager_iid[16] = {0x65, 0x4b, 0x7d, 0x9a, 0x8f, 0x5e, 0xc7, 0x4f,
                                              0xa2, 0xe5, 0x7f, 0x69, 0x25, 0xcb, 0x8b, 0x53};

static __inline A stack(void) {
    A sp;
#ifdef _M_IX86
    __asm__ volatile("movl %%esp, %0" : "=r"(sp));
#else
    __asm__ volatile("movq %%rsp, %0" : "=r"(sp));
#endif
    return sp;
}
static U call(void *o, U slot, U count, A *out) {
    switch (count) {
    case 1: return CALL(o, slot, F1)(o, out);
    case 2: return CALL(o, slot, F2)(o, 0, out);
    case 3: return CALL(o, slot, F3)(o, 0, 0, out);
    case 4: return CALL(o, slot, F4)(o, 0, 0, 0, out);
    case 5: return CALL(o, slot, F5)(o, 0, 0, 0, 0, out);
    case 6: return CALL(o, slot, F6)(o, 0, 0, 0, 0, 0, out);
    case 7: return CALL(o, slot, F7)(o, 0, 0, 0, 0, 0, 0, out);
    default: return CALL(o, slot, F8)(o, 0, 0, 0, 0, 0, 0, 0, out);
    }
}

void __stdcall mainCRTStartup(void) {
    static const W name[] = L"Windows.Management.Deployment.PackageManager";
    void *id, *manager, *identity, *other, *list;
    CHECK(1, !(RoInitialize(1) & 0x80000000u));
    CHECK(2, !WindowsCreateString(name, sizeof name / 2 - 1, &id) && !RoActivateInstance(id, &manager));
    CHECK(3, !WindowsDeleteString(id) && !CALL(manager, 0, Query)(manager, unknown, &identity));
    for (U i = 0; i < sizeof parts / sizeof *parts; i++) {
        void *part;
        CHECK(10 + i, !CALL(manager, 0, Query)(manager, parts[i].iid, &part) && part);
        CHECK(20 + i, !CALL(part, 0, Query)(part, unknown, &other) && other == identity);
        CALL(other, 2, Count)(other);
        CHECK(30 + i, !CALL(part, 0, Query)(part, manager_iid, &other) && other);
        CALL(other, 2, Count)(other);
        U slot = 6;
        for (const char *m = parts[i].methods; *m; m++, slot++) {
            // The low half too: a stub preference has 32 bits.
            A result = (A)0x5a5a5a5a;
            int gives = *m < 'a';
            U count = (U)(gives ? *m - '0' : *m - 'a' + 1);
            A before = stack();
            U hr = call(part, slot, count, gives ? &result : 0);
            CHECK(40 + i, before == stack());
            CHECK(60 + i, (hr & 0x80000000u) ? !gives || !result : gives && result);
            if (!(hr & 0x80000000u) && result) CALL(result, 2, Count)(result);
        }
        CHECK(80 + i, !CALL(part, 2, Count)(part));
    }
    // Searches with package types: the main packages are in the inventory.
    CHECK(100, !CALL(manager, 0, Query)(manager, parts[0].iid, &other));
    CHECK(101, !CALL(other, 9, F2)(other, (A)1, (A)&list) && list);
    CALL(list, 2, Count)(list);
    CHECK(102, CALL(other, 9, F2)(other, (A)2, (A)&list) == 0x80004001u && !list);
    CALL(other, 2, Count)(other);
    CALL(identity, 2, Count)(identity);
    CHECK(103, !CALL(manager, 2, Count)(manager));
    ExitProcess(0);
}
