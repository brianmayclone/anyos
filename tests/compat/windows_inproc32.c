// SPDX-License-Identifier: MIT
// One PE32 client and one independent in-process COM server. The client
// never calls LoadLibrary and has no static import from the test server.
#include <stdint.h>
typedef uint32_t U;
typedef uint16_t W;
typedef struct Object Object;
typedef struct {
    U (__stdcall *query)(Object *, const U *, Object **);
    U (__stdcall *add)(Object *);
    U (__stdcall *release)(Object *);
    U (__stdcall *create)(Object *, Object *, const U *, Object **);
    U (__stdcall *lock)(Object *, int);
} Methods;
struct Object { const Methods *v; U refs; };

static const U unknown[] = {0, 0, 0xc0, 0x46000000};
static const U factory[] = {1, 0, 0xc0, 0x46000000};
static const U ids[][4] = {
    {0x6bbbe091, 0x40b0762a, 0x3421e58e, 0x47452f42},
    {0x6bbbe092, 0x40b0762a, 0x3421e58e, 0x47452f42}
};

#ifdef SERVER
static U locks;
static Object provider, instances[4];
static int equal(const U *a, const U *b) {
    for (U i = 0; i < 4; ++i)
        if (a[i] != b[i]) return 0;
    return 1;
}
static U __stdcall add(Object *o) { return ++o->refs; }
static U __stdcall release(Object *o) { return --o->refs; }
static U __stdcall query(Object *o, const U *iid, Object **out) {
    *out = 0;
    if (!equal(iid, unknown) && !(o == &provider && equal(iid, factory)))
        return 0x80004002;
    add(o);
    *out = o;
    return 0;
}
static U __stdcall create(Object *o, Object *outer, const U *iid, Object **out) {
    (void)o;
    *out = 0;
    if (outer) return 0x80040110;
    static const Methods methods = {query, add, release, 0, 0};
    for (U i = 0; i < 4; ++i) {
        if (instances[i].refs) continue;
        instances[i].v = &methods;
        return query(&instances[i], iid, out);
    }
    return 0x8007000e;
}
static U __stdcall lock(Object *o, int hold) {
    (void)o;
    if (hold) ++locks;
    else if (locks) --locks;
    else return 0x8000ffff;
    return 0;
}

int __stdcall DllMain(U instance, U why, void *reserved) {
    (void)instance;
    (void)why;
    (void)reserved;
    return 1;
}
U __stdcall DllGetClassObject(const U *cls, const U *iid, Object **out) {
    static const Methods methods = {query, add, release, create, lock};
    *out = 0;
    if (!equal(cls, ids[0]) && !equal(cls, ids[1])) return 0x80040111;
    provider.v = &methods;
    return query(&provider, iid, out);
}
U __stdcall DllCanUnloadNow(void) {
    if (provider.refs || locks) return 1;
    for (U i = 0; i < 4; ++i)
        if (instances[i].refs) return 1;
    return 0;
}
#else
#define API __declspec(dllimport) __stdcall
API __declspec(noreturn) void ExitProcess(U);
API U GetModuleHandleW(const W *);
API void *GetProcAddress(U, const char *);
API int SetEnvironmentVariableW(const W *, const W *);
API U RegCreateKeyExW(U, const W *, U, W *, U, U, void *, U *, U *);
API U RegSetValueExW(U, const W *, U, U, const void *, U);
API U RegCloseKey(U);
API U RegDeleteTreeW(U, const W *);
API U CoInitializeEx(void *, U);
API void CoUninitialize(void);
API U CoGetClassObject(const U *, U, void *, const U *, Object **);
API U CoCreateInstance(const U *, Object *, U, const U *, Object **);

#define ROOT 0x80000000u
static const W *const paths[] = {
    L"CLSID\\{6BBBE091-762A-40B0-8EE5-2134422F4547}",
    L"CLSID\\{6BBBE092-762A-40B0-8EE5-2134422F4547}"
};
static const W dll[] = L"iprobe.dll";
static const W absolute[] = L"C:\\game\\iprobe.dll";
static const W expanded[] = L"%WXE_PROBE_DIR%\\iprobe.dll";
static U check(U index, U key) {
    const U *cls = ids[index];
    Object *f = (Object *)1, *a = (Object *)1, *b = 0, *tmp = 0;
    if (RegSetValueExW(key, L"ThreadingModel", 0, 1, L"Both", sizeof L"Both")) return 1;
    if (!index) {
        // Even a DLL next to the executable must not be resolved by search.
        if (RegSetValueExW(key, 0, 0, 1, dll, sizeof dll)) return 2;
        if (!(CoGetClassObject(cls, 1, 0, factory, &f) >> 31) || f ||
            !(CoCreateInstance(cls, 0, 1, unknown, &a) >> 31) || a ||
            GetModuleHandleW(dll)) return 3;
    }
    if (RegSetValueExW(key, 0, 0, index ? 2 : 1, index ? expanded : absolute,
                       index ? sizeof expanded : sizeof absolute)) return 4;
    if (CoGetClassObject(cls, 1, 0, factory, &f) || !f) return 5;
    U module = GetModuleHandleW(dll);
    if (!module) return 6;
    U (__stdcall *can_unload)(void) = GetProcAddress(module, "DllCanUnloadNow");
    if (!can_unload || can_unload() != 1) return 7;
    if (f->v->create(f, 0, unknown, &a) || !a) return 8;
    f->v->release(f);
    if (GetModuleHandleW(dll) != module || can_unload() != 1) return 9;
    if (CoCreateInstance(cls, 0, 1, unknown, &b) || !b || b == a) return 10;
    if (b->v->query(b, unknown, &tmp) || tmp != b || tmp->v->release(tmp) != 1) return 11;
    if (a->v->release(a) || can_unload() != 1) return 12;
    if (b->v->release(b) || can_unload()) return 13;
    if (CoCreateInstance(cls, 0, 1, factory, &tmp) != 0x80004002 || tmp || can_unload()) return 14;
    if (CoCreateInstance(cls, 0, 1, unknown, &a) || !a || a->v->release(a) || can_unload()) return 15;
    return 0;
}

static U probe(U index) {
    U root, key, disposition;
    if (RegCreateKeyExW(ROOT, paths[index], 0, 0, 0, 0x2001f, 0, &root, &disposition)) return 16;
    if (disposition != 1) {
        RegCloseKey(root);
        return 17; // Do not modify a pre-existing registration.
    }
    U status = 18;
    if (!RegCreateKeyExW(root, L"InprocServer32", 0, 0, 0, 3, 0, &key, 0)) {
        status = check(index, key);
        RegCloseKey(key);
    }
    RegCloseKey(root);
    if (RegDeleteTreeW(ROOT, paths[index]) && !status) return 19;
    return status;
}

void mainCRTStartup(void) {
    if (!SetEnvironmentVariableW(L"WXE_PROBE_DIR", L"C:\\game")) ExitProcess(90);
    if (CoInitializeEx(0, 2) >> 31) ExitProcess(91);
    U status = probe(0);
    if (!status && (status = probe(1))) status += 20;
    CoUninitialize();
    ExitProcess(status);
}
#endif
