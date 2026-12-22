// SPDX-License-Identifier: MIT
// PE32 local-server smoke test. Put both programs at C:\ and run localtest.exe.
// No registry entries, ROT, surrogate or in-process fallback.
#include <stddef.h>
#include <stdint.h>
typedef uint32_t U;
#define CALL __stdcall
#define API __declspec(dllimport) CALL
typedef struct {
    U a;
    uint16_t b, c;
    uint8_t d[8];
} GUID;
typedef struct Obj Obj;
typedef struct {
    U(CALL *query)(Obj *, const GUID *, Obj **);
    U(CALL *add)(Obj *);
    U(CALL *release)(Obj *);
    U(CALL *create)(Obj *, Obj *, const GUID *, Obj **);
    U(CALL *lock)(Obj *, U);
} Vtbl;
struct Obj {
    const Vtbl *v;
    U refs;
};
static const GUID cls = {
    0x407d2230, 0x432d, 0x48cb, {0xac, 0x1e, 0x65, 0x74, 0x7a, 0x18, 0xed, 0x4c}};
static const GUID unknown = {0, 0, 0, {0xc0, 0, 0, 0, 0, 0, 0, 0x46}};
static const GUID factory = {1, 0, 0, {0xc0, 0, 0, 0, 0, 0, 0, 0x46}};
enum { CLSCTX_LOCAL_SERVER = 4, REGCLS_SINGLEUSE = 0, COINIT_APARTMENTTHREADED = 2 };
// Exercise pure local, INPROC_SERVER | LOCAL_SERVER, CLSCTX_SERVER and CLSCTX_ALL.
enum { COUNT = 4 };
API __declspec(noreturn) void ExitProcess(U);
API U CoInitializeEx(void *, U);
API void CoUninitialize(void);
API U CoGetClassObject(const GUID *, U, void *, const GUID *, Obj **);
#ifdef CLIENT
static const U contexts[COUNT] = {CLSCTX_LOCAL_SERVER, 5, 0x15, 0x17};
static U activate(const GUID *idClass, U context) {
    Obj *f = NULL, *o = NULL, *id = NULL, *again = NULL;
    // An in-process-only lookup must not consume the local registration.
    U hr = CoGetClassObject(idClass, 1, NULL, &factory, &f);
    if (hr != 0x80040154 || f)
        return 20;
    hr = CoGetClassObject(idClass, context, NULL, &factory, &f);
    if (hr || !f)
        return hr ? hr : 21;
    hr = f->v->create(f, NULL, &unknown, &o);
    f->v->release(f);
    if (hr || !o)
        return hr ? hr : 22;
    hr = o->v->query(o, &unknown, &id);
    if (hr || !id)
        return hr ? hr : 23;
    U equal = id == o;
    id->v->release(id);
    o->v->release(o);
    if (!equal)
        return 24;
    hr = CoGetClassObject(idClass, CLSCTX_LOCAL_SERVER, NULL, &factory, &again);
    if (again)
        again->v->release(again);
    if (!hr || again)
        return 25;
    return 0;
}
static U run(void) {
    GUID id = cls;
    for (U i = 0; i < COUNT; ++i, ++id.a) {
        U hr = activate(&id, contexts[i]);
        if (hr)
            return hr;
    }
    return 0;
}
#else
API U CoRegisterClassObject(const GUID *, Obj *, U, U, U *);
API U CoRevokeClassObject(U);
API U PeekMessageW(void *, U, U, U, U);
API U TranslateMessage(const void *);
API U DispatchMessageW(const void *);
API U CreateProcessA(const char *, char *, void *, void *, U, U, void *, const char *, void *, U *);
API U GetCurrentThreadId(void);
API U GetTickCount(void);
API U WaitForSingleObject(U, U);
API U GetExitCodeProcess(U, U *);
API U CloseHandle(U);
static U owner;
static volatile U created;
static Obj server, object;
static U CALL add(Obj *o) { return ++o->refs; }
static U CALL release(Obj *o) { return --o->refs; }
static int same(const GUID *x, const GUID *y) {
    for (U i = 0; i < sizeof *x; i++)
        if (((const uint8_t *)x)[i] != ((const uint8_t *)y)[i])
            return 0;
    return 1;
}
static U CALL query(Obj *o, const GUID *id, Obj **out) {
    if (!out)
        return 0x80004003;
    *out = NULL;
    if (!same(id, &unknown) && !(o == &server && same(id, &factory)))
        return 0x80004002;
    *out = o;
    add(o);
    return 0;
}
static U CALL create(Obj *o, Obj *outer, const GUID *id, Obj **out) {
    if (!out)
        return 0x80004003;
    *out = NULL;
    if (outer)
        return 0x80040110;
    if (GetCurrentThreadId() != owner || o != &server)
        return 0x8001010e;
    ++created;
    return query(&object, id, out);
}
static U CALL lock(Obj *o, U enabled) {
    (void)o;
    (void)enabled;
    return 0;
}
static const Vtbl fv = {query, add, release, create, lock}, uv = {query, add, release, NULL, NULL};
static Obj server = {&fv, 1}, object = {&uv, 1};
static U pump(void) {
    static U si[17] = {68};
    static char line[] = "C:\\localclient.exe";
    U pi[4], msg[8], result = 13;
    if (!CreateProcessA(line, line, NULL, NULL, 0, 0, NULL, NULL, si, pi))
        return 12;
    CloseHandle(pi[1]);
    U start = GetTickCount();
    while (GetTickCount() - start < 20000) {
        for (U i = 0; i < 64 && PeekMessageW(msg, 0, 0, 0, 1); ++i) {
            TranslateMessage(msg);
            DispatchMessageW(msg);
        }
        U wait = WaitForSingleObject(pi[0], 5);
        if (wait == 258)
            continue;
        if (wait || !GetExitCodeProcess(pi[0], &result))
            result = 14;
        else if (!result && created != COUNT)
            result = 15;
        break;
    }
    CloseHandle(pi[0]);
    return result;
}
static U run(void) {
    U cookies[COUNT];
    GUID id = cls;
    owner = GetCurrentThreadId();
    for (U i = 0; i < COUNT; ++i, ++id.a) {
        U hr = CoRegisterClassObject(&id, &server, CLSCTX_LOCAL_SERVER, REGCLS_SINGLEUSE, &cookies[i]);
        if (hr || !cookies[i])
            return hr ? hr : 11;
    }
    U r = pump();
    for (U i = 0; i < COUNT; ++i)
        if (CoRevokeClassObject(cookies[i]))
            return 16;
    if (server.refs != 1 || object.refs != 1)
        return 16;
    return r;
}
#endif
void mainCRTStartup(void) {
    U hr = CoInitializeEx(NULL, COINIT_APARTMENTTHREADED);
    if (hr > 1)
        ExitProcess(hr);
    U rc = run();
    CoUninitialize();
    ExitProcess(rc);
}
