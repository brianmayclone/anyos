// SPDX-License-Identifier: MIT
// PE32 local-server smoke test. Put both programs at C:\ and run localtest.exe.
// Class activation and item/file moniker lookup. No registry entries or remote machine.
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
static const GUID rejected = {0x452a2071, 0x69ea, 0x42c8, {1,2,3,4,5,6,7,8}};
static const GUID unmarshalable = {0x452a2072, 0x69ea, 0x42c8, {1,2,3,4,5,6,7,8}};
static const GUID factory = {1, 0, 0, {0xc0, 0, 0, 0, 0, 0, 0, 0x46}};
enum { CLSCTX_LOCAL_SERVER = 4, REGCLS_SINGLEUSE = 0, COINIT_APARTMENTTHREADED = 2 };
// Exercise pure local, INPROC_SERVER | LOCAL_SERVER, CLSCTX_SERVER and CLSCTX_ALL.
enum { COUNT = 4 };
API __declspec(noreturn) void ExitProcess(U);
API U CoInitializeEx(void *, U);
API void CoUninitialize(void);
API U CoGetClassObject(const GUID *, U, void *, const GUID *, Obj **);
typedef struct Rot Rot;
struct Rot {
    const struct {
        void *query, *add;
        U (CALL *release)(Rot *);
        U (CALL *publish)(Rot *, U, Obj *, Obj *, U *);
        U (CALL *revoke)(Rot *, U);
        U (CALL *running)(Rot *, Obj *);
        U (CALL *get)(Rot *, Obj *, Obj **);
    } *v;
};
API U GetRunningObjectTable(U, Rot **);
API U CreateFileMoniker(const uint16_t *, Obj **);
API U CreateItemMoniker(const uint16_t *, const uint16_t *, Obj **);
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
static Obj *disconnect_proxy;
static U inspect_item(void) {
    Rot *rot;
    Obj *item, *o = NULL, *identity = NULL;
    if (GetRunningObjectTable(0, &rot) || CreateItemMoniker(NULL, L"WXE-RUNNING", &item))
        return 31;
    // The weak file and strong item share their text but name different objects.
    // Only the item returns E_ACCESSDENIED for the rejected interface.
    Obj *file;
    if (CreateFileMoniker(L"WXE-RUNNING", &file) || rot->v->running(rot, file))
        return 60;
    if (rot->v->get(rot, file, &o) || !o) return 61;
    if (o->v->query(o, &rejected, &identity) != 0x80004002 || identity) return 62;
    o->v->release(o);
    file->v->release(file);
    if (rot->v->running(rot, item)) return 32;
    for (U i = 0; i < 2; ++i) {
        U hr = rot->v->get(rot, item, &o);
        if (hr || !o) return hr ? hr : 33;
        if (o->v->query(o, &unknown, &identity) || o != identity) return 34;
        identity->v->release(identity);
        if (o->v->query(o, &rejected, &identity) != 0x80070005 || identity) return 56;
        if (o->v->query(o, &unmarshalable, &identity) != 0x80004002 || identity) return 57;
        o->v->release(o);
    }
    item->v->release(item);
    if (CreateItemMoniker(L"!", L"wxe-other", &item)) return 35;
    if (rot->v->running(rot, item) != 1 || rot->v->get(rot, item, &o) != 0x800401e3 || o)
        return 36;
    item->v->release(item);
    // A weak publication must survive the first Release if a second
    // external reference is still alive. The final one retires both aliases.
    Obj *a, *b;
    if (CreateItemMoniker(L"!", L"wxe-weak", &item) ||
        rot->v->get(rot, item, &a) || rot->v->get(rot, item, &b)) return 41;
    a->v->release(a);
    if (rot->v->running(rot, item)) return 42;
    b->v->release(b);
    item->v->release(item);
    if (CreateItemMoniker(NULL, L"wxe-disconnect", &item) ||
        rot->v->get(rot, item, &disconnect_proxy) || !disconnect_proxy) return 50;
    item->v->release(item);
    rot->v->release(rot);
    return 0;
}
static U run(void) {
    U status = inspect_item();
    if (status) return status;
    GUID id = cls;
    for (U i = 0; i < COUNT; ++i, ++id.a) {
        U hr = activate(&id, contexts[i]);
        if (hr)
            return hr;
    }
    Obj *test = NULL;
    if (disconnect_proxy->v->query(disconnect_proxy, &unknown, &test) != 0x800401fd || test)
        return 51;
    disconnect_proxy->v->release(disconnect_proxy);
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
API U CoDisconnectObject(Obj *, U);
static Obj server, object, weak, disconnect;
static Rot *registry;
static Obj *alias;
static U reentered, rejected_calls, accepted_calls;
static U CALL add(Obj *o) { return ++o->refs; }
static U CALL release(Obj *o) {
    U n = --o->refs;
    if (o == &weak && n == 1 && alias) {
        if (registry->v->running(registry, alias) != 1) ExitProcess(48);
        ++reentered;
    }
    return n;
}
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
    if (o == &object && same(id, &rejected)) {
        if (GetCurrentThreadId() != owner) return 0x8001010e;
        ++rejected_calls;
        return 0x80070005;
    }
    if (o == &object && same(id, &unmarshalable)) {
        if (GetCurrentThreadId() != owner) return 0x8001010e;
        ++accepted_calls;
    } else if (!same(id, &unknown) && !(o == &server && same(id, &factory)))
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
    if (!created && CoDisconnectObject(&disconnect, 0)) return 0x80004005;
    ++created;
    return query(&object, id, out);
}
static U CALL lock(Obj *o, U enabled) {
    (void)o;
    (void)enabled;
    return 0;
}
static const Vtbl fv = {query, add, release, create, lock}, uv = {query, add, release, NULL, NULL};
static Obj server = {&fv, 1}, object = {&uv, 1}, weak = {&uv, 1}, disconnect = {&uv, 1};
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
    Rot *rot;
    Obj *name;
    U key;
    if (GetRunningObjectTable(0, &rot) || CreateItemMoniker(L"!", L"wxe-running", &name) ||
        rot->v->publish(rot, 1, &object, name, &key)) return 30;
    static Obj document = {&uv, 1};
    Obj *file;
    U file_cookie;
    if (CreateFileMoniker(L"wxe-running", &file) ||
        rot->v->publish(rot, 0, &document, file, &file_cookie) ||
        !file_cookie || document.refs != 2) return 63;
    registry = rot;
    Obj *weak_name;
    U weak_cookie, other;
    if (CreateItemMoniker(L"!", L"wxe-weak", &weak_name) ||
        CreateItemMoniker(L"!", L"wxe-alias", &alias) ||
        rot->v->publish(rot, 0, &weak, weak_name, &weak_cookie) ||
        rot->v->publish(rot, 0, &weak, alias, &other) || weak.refs != 3) return 43;
    Obj *disconnect_name;
    U disconnect_cookie;
    if (CreateItemMoniker(L"!", L"wxe-disconnect", &disconnect_name) ||
        rot->v->publish(rot, 0, &disconnect, disconnect_name, &disconnect_cookie)) return 52;
    U r = pump();
    if (r) return r;
    // The client released the weak file proxy, leaving the item intact.
    if (document.refs != 1 || rot->v->running(rot, file) != 1 ||
        rot->v->running(rot, name)) return 64;
    if (rot->v->publish(rot, 0, &document, file, &file_cookie) ||
        rot->v->revoke(rot, file_cookie) || document.refs != 1) return 65;
    Obj *missing = &document;
    if (rot->v->get(rot, file, &missing) != 0x800401e3 || missing ||
        rot->v->running(rot, name)) return 66;
    file->v->release(file);
    if (accepted_calls != 2 || rejected_calls != 2) return 58;
    if (disconnect.refs != 1 || rot->v->running(rot, disconnect_name) != 1) return 53;
    if (rot->v->publish(rot, 0, &disconnect, disconnect_name, &disconnect_cookie) ||
        disconnect.refs != 2) return 54;
    disconnect_name->v->release(disconnect_name); // registration lives until STA teardown
    if (weak.refs != 1 || reentered != 1 || rot->v->running(rot, weak_name) != 1 ||
        rot->v->running(rot, alias) != 1) return 44;
    if (rot->v->publish(rot, 0, &weak, weak_name, &weak_cookie) ||
        rot->v->revoke(rot, weak_cookie) || weak.refs != 1 || reentered != 2) return 45;
    if (rot->v->publish(rot, 0, &weak, alias, &other) ||
        CoDisconnectObject(&weak, 0) || weak.refs != 1 || reentered != 3) return 46;
    weak_name->v->release(weak_name);
    alias->v->release(alias);
    alias = NULL;
    if (rot->v->revoke(rot, key)) return 37;
    name->v->release(name);
    rot->v->release(rot);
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
#ifndef CLIENT
    if (!rc && disconnect.refs != 1) ExitProcess(55);
#endif
    ExitProcess(rc);
}
