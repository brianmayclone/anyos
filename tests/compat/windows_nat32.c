// SPDX-License-Identifier: MIT
// PE32 probe of the DirectPlay PAST in-process server via its exported ABI.
#include <stdint.h>
typedef uint32_t U;
typedef uint16_t W;
typedef struct {
    void **vt;
} Object;
#define API __declspec(dllimport) __stdcall
API __declspec(noreturn) void ExitProcess(U);
API U LoadLibraryW(const W *);
API void *GetProcAddress(U, const char *);
API int FreeLibrary(U);
typedef U(__stdcall *CanUnload)(void);
typedef U(__stdcall *GetClass)(const U *, const U *, Object **);
#define METHOD(o, n, ...) ((U(__stdcall *)(Object *, ##__VA_ARGS__))((o)->vt[n]))
#define DROP(o) METHOD(o, 2)(o)
#define QI(o, iid, out) METHOD(o, 0, const U *, Object **)(o, iid, out)
#define CREATE(o, outer, iid, out) METHOD(o, 3, Object *, const U *, Object **)(o, outer, iid, out)
static const U past[] = {0x963ab779, 0x477c16a1, 0x5ecb6da3, 0xf7381971};
static const U upnp[] = {0xb9c2e9c4, 0x4d4268c1, 0x6ae7a1a7, 0xd62a9826};
static const U helper[] = {0x154940b6, 0x4a2f2278, 0xa99b0191, 0x03f631f4};
static const U factory[] = {1, 0, 0xc0, 0x46000000};
static const U unknown[] = {0, 0, 0xc0, 0x46000000};
void mainCRTStartup(void) {
    U dll = LoadLibraryW(L"dpnhpast.dll");
    if (!dll)
        ExitProcess(1);
    CanUnload can_unload = GetProcAddress(dll, "DllCanUnloadNow");
    GetClass get_class = GetProcAddress(dll, "DllGetClassObject");
    if (!can_unload || !get_class)
        ExitProcess(2);
    if (can_unload() != 0)
        ExitProcess(3);
    Object *f = (Object *)1, *obj = (Object *)1, *other = 0;
    if (get_class(upnp, factory, &f) != 0x80040111 || f)
        ExitProcess(4);
    f = (Object *)1;
    if (get_class(past, helper, &f) != 0x80004002 || f)
        ExitProcess(5);
    if (get_class(past, factory, &f) || !f || can_unload() != 1)
        ExitProcess(6);
    if (QI(f, unknown, &other) || other != f)
        ExitProcess(7);
    DROP(other);
    if (CREATE(f, f, helper, &obj) != 0x80040110 || obj)
        ExitProcess(8);
    obj = (Object *)1;
    if (CREATE(f, 0, factory, &obj) != 0x80004002 || obj)
        ExitProcess(9);
    if (CREATE(f, 0, helper, &obj) || !obj)
        ExitProcess(10);
    DROP(f);
    if (can_unload() != 1 || QI(obj, unknown, &other) || other != obj)
        ExitProcess(11);
    DROP(other);
    if (QI(obj, factory, &other) != 0x80004002 || other)
        ExitProcess(12);
    U caps[5] = {20, 1, 1, 1, 0};
    if (METHOD(obj, 3, U)(obj, 1) || METHOD(obj, 5, U *, U)(obj, caps, 0) || caps[1] || caps[2] ||
        METHOD(obj, 4, U)(obj, 0) || METHOD(obj, 5, U *, U)(obj, caps, 0) != 0x8015f070)
        ExitProcess(18);
    if (DROP(obj) || can_unload() != 0)
        ExitProcess(13);
    if (get_class(past, factory, &f) || METHOD(f, 4, U)(f, 1))
        ExitProcess(14);
    DROP(f);
    if (can_unload() != 1 || get_class(past, factory, &f) || METHOD(f, 4, U)(f, 0))
        ExitProcess(15);
    DROP(f);
    if (can_unload() || !FreeLibrary(dll))
        ExitProcess(16);
    dll = LoadLibraryW(L"dpnhpast.dll");
    if (!dll || !FreeLibrary(dll))
        ExitProcess(17);
    ExitProcess(0);
}
