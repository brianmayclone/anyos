// SPDX-License-Identifier: MIT
// RoGetAgileReference: an interface is fetched again and again, also from
// another apartment, until the reference goes. Exit 0 or the failing line.
#include <stdint.h>
#define API(type) __declspec(dllimport) type __stdcall
typedef uint32_t U;
typedef struct { uint8_t b[16]; } Guid;
API(U) CoInitializeEx(void *, U);
API(void) CoUninitialize(void);
API(U) RoGetAgileReference(U, const Guid *, void *, void **);
API(uintptr_t) CreateThread(void *, uintptr_t, U(__stdcall *)(void *), void *, U, U *);
API(U) WaitForSingleObject(uintptr_t, U);
API(int) GetExitCodeThread(uintptr_t, U *);
API(void) ExitProcess(unsigned);
#define CHECK(x) if (!(x)) ExitProcess(__LINE__)
static const Guid unknown = {{[8] = 0xc0, [15] = 0x46}}, stranger = {{1, 2, 3}},
    agile = {{0x94, 0x2b, 0xea, 0x94, 0xcc, 0xe9, 0xe0, 0x49, 0xc0, 0xff, 0xee, 0x64, 0xca, 0x8f, 0x5b, 0x90}},
    no_marshal = {{0x1b, 0x69, 0xc8, 0xec, 0xdb, 0xc1, 0xc0, 0x4d, 0x85, 0x5e, 0x65, 0xf6, 0xc5, 0x51, 0xaf, 0x49}};
#define VT(o) (*(void ***)(o))
#define QUERY(o, iid, out) ((U(__stdcall *)(void *, const Guid *, void **))VT(o)[0])(o, iid, out)
#define RELEASE(o) ((U(__stdcall *)(void *))VT(o)[2])(o)
#define RESOLVE(o, iid, out) ((U(__stdcall *)(void *, const Guid *, void **))VT(o)[3])(o, iid, out)
typedef struct { const void *const *vt; U refs; int stays; } Object;
static int same(const Guid *a, const Guid *b) {
    for (int i = 0; i < 16; ++i) if (a->b[i] != b->b[i]) return 0;
    return 1;
}
static U __stdcall add(Object *o) { return __atomic_add_fetch(&o->refs, 1, __ATOMIC_SEQ_CST); }
static U __stdcall release(Object *o) { return __atomic_sub_fetch(&o->refs, 1, __ATOMIC_SEQ_CST); }
static U __stdcall query(Object *o, const Guid *iid, void **out) {
    *out = 0;
    if (!same(iid, &unknown) && !same(iid, o->stays ? &no_marshal : &agile)) return 0x80004002;
    add(o);
    *out = o;
    return 0;
}
static const void *const methods[] = {query, add, release};
static Object free_object = {methods, 1, 0}, bound = {methods, 1, 1};

static U __stdcall elsewhere(void *reference) {
    void *got = 0;
    if (CoInitializeEx(0, 2)) return 1;
    if (RESOLVE(reference, &unknown, &got) || got != &free_object) return 2;
    RELEASE(got);
    CoUninitialize();
    return 0;
}
void mainCRTStartup(void) {
    void *reference = (void *)1, *got = (void *)1;
    U code = 9;
    CHECK(RoGetAgileReference(0, &unknown, &free_object, &reference) == 0x800401f0 && !reference); // CO_E_NOTINITIALIZED
    CHECK(!CoInitializeEx(0, 2));
    CHECK(RoGetAgileReference(2, &unknown, &free_object, &reference) == 0x80070057 && !reference);
    CHECK(RoGetAgileReference(0, &stranger, &free_object, &reference) == 0x80004002 && !reference);
    CHECK(RoGetAgileReference(0, &unknown, &bound, &reference) == 0x80004021 && !reference && bound.refs == 1);
    CHECK(!RoGetAgileReference(0, &unknown, &free_object, &reference) && reference && free_object.refs == 2);
    CHECK(RESOLVE(reference, &stranger, &got) == 0x80004002 && !got);
    for (int i = 0; i < 3; ++i) {
        CHECK(!RESOLVE(reference, &unknown, &got) && got == &free_object);
        RELEASE(got);
    }
    CHECK(!QUERY(reference, &agile, &got) && got == reference && RELEASE(got) == 1);
    uintptr_t thread = CreateThread(0, 0, elsewhere, reference, 0, 0);
    CHECK(thread && !WaitForSingleObject(thread, 10000) && GetExitCodeThread(thread, &code) && !code);
    CHECK(free_object.refs == 2 && !RELEASE(reference) && free_object.refs == 1);
    ExitProcess(0);
}
