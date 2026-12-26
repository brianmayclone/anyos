// SPDX-License-Identifier: MIT
// Classes of a DLL in the apartment that their threading model asks for. The
// caller of another apartment gets a proxy, and the methods run where the
// object lives. With SERVER this is the DLL.
#include <stdint.h>
#define API(type) __declspec(dllimport) type __stdcall
typedef uint32_t U;
typedef uint16_t W;
typedef struct { U a; uint16_t b, c; uint8_t d[8]; } Guid;
typedef struct Object Object;
typedef struct {
    U(__stdcall *query)(Object *, const Guid *, void **);
    U(__stdcall *add)(Object *);
    U(__stdcall *release)(Object *);
    U(__stdcall *third)(); // CreateInstance, GetTypeInfoCount or GetClassID
    U(__stdcall *fourth)();
} Methods;
struct Object { const Methods *v; U refs; };
API(U) GetCurrentThreadId(void);
API(U) CoGetApartmentType(int *, int *);
// IPersist has a proxy in the system. The class ID that it returns tells the
// thread of the call and of the constructor, and the kind of apartment.
static const Guid unknown = {0, 0, 0, {0xc0, [7] = 0x46}}, factory = {1, 0, 0, {0xc0, [7] = 0x46}},
                  persist = {0x10c, 0, 0, {0xc0, [7] = 0x46}},
                  agile = {0x94ea2b94, 0xe9cc, 0x49e0, {0xc0, 0xff, 0xee, 0x64, 0xca, 0x8f, 0x5b, 0x90}};
static int same(const Guid *x, const Guid *y) {
    const U *a = (const U *)x, *b = (const U *)y;
    return a[0] == b[0] && a[1] == b[1] && a[2] == b[2] && a[3] == b[3];
}

#ifdef SERVER
typedef struct { Object base; U home, free; } Thing;
static Thing things[64];
static U used;
static U __stdcall add(Object *o) { return __atomic_add_fetch(&o->refs, 1, __ATOMIC_SEQ_CST); }
static U __stdcall release(Object *o) { return __atomic_sub_fetch(&o->refs, 1, __ATOMIC_SEQ_CST); }
static U __stdcall query(Object *o, const Guid *iid, void **out) {
    const int known = same(iid, &unknown) || same(iid, &persist) || (((Thing *)o)->free && same(iid, &agile));
    *out = known ? o : 0;
    return known ? (add(o), 0) : 0x80004002;
}
static U __stdcall class_id(Object *o, Guid *out) {
    int type = -1, qualifier;
    CoGetApartmentType(&type, &qualifier);
    *out = (Guid){GetCurrentThreadId(), (uint16_t)type, 0, {0}};
    *(U *)out->d = ((Thing *)o)->home;
    return 0;
}
static const Methods thing_methods = {query, add, release, (void *)class_id, 0};
static U __stdcall factory_query(Object *o, const Guid *iid, void **out) {
    const int known = same(iid, &unknown) || same(iid, &factory);
    *out = known ? o : 0;
    return known ? (add(o), 0) : 0x80004002;
}
static U __stdcall create(Object *o, void *outer, const Guid *iid, void **out);
static U __stdcall lock(Object *o, int hold) { (void)o, (void)hold; return 0; }
static const Methods factory_methods = {factory_query, add, release, (void *)create, (void *)lock};
static Object plain = {&factory_methods, 0}, any = {&factory_methods, 0};
static U __stdcall create(Object *o, void *outer, const Guid *iid, void **out) {
    *out = 0;
    U i = __atomic_fetch_add(&used, 1, __ATOMIC_SEQ_CST);
    if (outer || i >= 64) return 0x80040110;
    things[i] = (Thing){{&thing_methods, 0}, GetCurrentThreadId(), o == &any};
    return query(&things[i].base, iid, out);
}
int __stdcall DllMain(void *instance, U why, void *reserved) { (void)instance, (void)why, (void)reserved; return 1; }
U __stdcall DllGetClassObject(const Guid *class, const Guid *iid, void **out) {
    return factory_query(class->b == 5 ? &any : &plain, iid, out);
}
#else
typedef struct { uintptr_t h; U msg; uintptr_t w, l; U time; int x, y; U extra; } Msg;
API(U) CoInitializeEx(void *, U);
API(void) CoUninitialize(void);
API(U) CoGetClassObject(const Guid *, U, void *, const Guid *, void **);
API(U) CoCreateInstance(const Guid *, void *, U, const Guid *, void **);
API(U) CoWaitForMultipleHandles(U, U, U, const uintptr_t *, U *);
API(int) PeekMessageW(Msg *, uintptr_t, U, U, U);
API(void) Sleep(U);
API(uintptr_t) CreateThread(void *, uintptr_t, U(__stdcall *)(void *), void *, U, U *);
API(U) WaitForSingleObject(uintptr_t, U);
API(int) GetExitCodeThread(uintptr_t, U *);
API(void) ExitProcess(unsigned);
API(U) GetModuleFileNameW(void *, W *, U);
API(int) RegCreateKeyExW(uintptr_t, const W *, U, W *, U, U, void *, uintptr_t *, U *);
API(int) RegSetValueExW(uintptr_t, const W *, U, U, const void *, U);
API(int) RegCloseKey(uintptr_t);
API(int) RegDeleteTreeW(uintptr_t, const W *);
enum { NONE = 1, APARTMENT, FREE, BOTH, FREE_AGILE, STA = 0, MTA = 1, MAIN = 3 };
static Guid class_of(U model) { return (Guid){0x6bbbe0a0, (uint16_t)model, 0x40b0, {0x8e, 0xe5, 0x21, 0x34, 0x42, 0x2f, 0x45, 0x47}}; }
static const uintptr_t users = (uintptr_t)(intptr_t)(int)0x80000001;
static W key_text[] = L"Software\\Classes\\CLSID\\{6BBBE0A0-0000-40B0-8EE5-2134422F4547}";
static int enroll(U model, const W *text, U bytes) {
    static W path[300], name[] = L"class-apartment-server64.dll";
    uintptr_t key, server;
    U n = GetModuleFileNameW(0, path, 260);
    while (n && path[n - 1] != '\\') --n;
    if (sizeof(void *) == 4) name[22] = '3', name[23] = '2';
    for (U i = 0; i < sizeof name / 2; ++i) path[n + i] = name[i];
    key_text[36] = (W)('0' + model);
    if (RegCreateKeyExW(users, key_text, 0, 0, 0, 0x2001f, 0, &key, 0)) return 0;
    int bad = RegCreateKeyExW(key, L"InprocServer32", 0, 0, 0, 0x2001f, 0, &server, 0);
    if (!bad) bad = RegSetValueExW(server, 0, 0, 1, path, (n + sizeof name / 2) * 2);
    if (!bad && text) bad = RegSetValueExW(server, L"ThreadingModel", 0, 1, text, bytes);
    RegCloseKey(server);
    RegCloseKey(key);
    return !bad;
}
static U main_thread;
static U make(U model, U type, int foreign, U *home) {
    const Guid class = class_of(model);
    Object *made = 0, *maker = 0;
    Guid id = {0};
    U hr = CoCreateInstance(&class, 0, 1, &persist, (void **)&made), own = GetCurrentThreadId();
    if (hr || !made) return 1;
    if (made->v->third(made, &id)) return 2;
    if (id.b != type) return 3;
    if (type != MTA && id.a != *(U *)id.d) return 4; // one thread for constructor and method
    if (foreign ? id.a == own : id.a != own) return 5;
    if (home) *home = id.a;
    void *back = 0;
    if (made->v->query(made, &unknown, &back) || !back) return 6;
    ((Object *)back)->v->release(back);
    made->v->release(made);
    // The class object alone
    if (CoGetClassObject(&class, 1, 0, &factory, (void **)&maker) || !maker) return 7;
    if (maker->v->third(maker, 0, &persist, &made) || made->v->third(made, &id) || id.b != type) return 8;
    made->v->release(made);
    maker->v->release(maker);
    return 0;
}
static U __stdcall in_mta(void *unused) {
    (void)unused;
    U home = 0, again = 0, code;
    if (CoInitializeEx(0, 0)) return 99;
    if ((code = make(FREE, MTA, 0, 0))) return 10 + code;
    if ((code = make(BOTH, MTA, 0, 0))) return 20 + code;
    // COM keeps a thread for classes that need an apartment of their own.
    if ((code = make(APARTMENT, STA, 1, &home))) return 30 + code;
    if ((code = make(APARTMENT, STA, 1, &again)) || home != again || home == main_thread) return 40 + code;
    if ((code = make(NONE, MAIN, 1, &home)) || home != main_thread) return 50 + code;
    CoUninitialize();
    return 0;
}
static U __stdcall in_second(void *unused) {
    (void)unused;
    U home = 0, code;
    if (CoInitializeEx(0, 2)) return 99;
    if ((code = make(APARTMENT, STA, 0, 0))) return 60 + code;
    if ((code = make(NONE, MAIN, 1, &home)) || home != main_thread) return 70 + code;
    CoUninitialize();
    return 0;
}
static U run(U(__stdcall *f)(void *), int wait) {
    uintptr_t thread = CreateThread(0, 0, f, 0, 0, 0);
    Msg m;
    U which = 9;
    // Waiting for a handle through COM serves calls without a message loop.
    if (wait && (CoWaitForMultipleHandles(0, 10000, 1, &thread, &which) || which)) return 97;
    for (int i = 0; i < 2000 && WaitForSingleObject(thread, 0) == 258; ++i) {
        PeekMessageW(&m, 0, 0, 0, 1); // the main apartment serves calls
        Sleep(5);
    }
    U code = 98;
    GetExitCodeThread(thread, &code);
    return code;
}
static U all(void) {
    U code;
    if (!enroll(NONE, 0, 0) || !enroll(APARTMENT, L"Apartment", 20) || !enroll(FREE, L"Free", 10) ||
        !enroll(BOTH, L"Both", 10) || !enroll(FREE_AGILE, L"Free", 10)) return 90;
    main_thread = GetCurrentThreadId();
    if (CoInitializeEx(0, 2)) return 91;
    if ((code = make(NONE, MAIN, 0, 0)) || (code = make(APARTMENT, MAIN, 0, 0)) || (code = make(BOTH, MAIN, 0, 0))) return code;
    if ((code = make(FREE, MTA, 1, 0))) return 80 + code;
    // Any thread may call this object, so there is no proxy.
    const Guid class = class_of(FREE_AGILE);
    Object *made = 0;
    Guid id;
    if (CoCreateInstance(&class, 0, 1, &persist, (void **)&made) || made->v->third(made, &id)) return 88;
    if (id.a != main_thread || *(U *)id.d == main_thread) return 89;
    made->v->release(made);
    if ((code = run(in_mta, 0)) || (code = run(in_second, 0)) ||
        (code = run(in_mta, 1)) || (code = run(in_second, 1))) return code;
    CoUninitialize();
    return 0;
}
void mainCRTStartup(void) {
    U code = all();
    for (U model = NONE; model <= FREE_AGILE; ++model) {
        key_text[36] = (W)('0' + model);
        RegDeleteTreeW(users, key_text);
    }
    ExitProcess(code);
}
#endif
