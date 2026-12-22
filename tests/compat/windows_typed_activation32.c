// SPDX-License-Identifier: MIT
// Run C:\game\typed.exe or typedm.exe in a disposable WXE guest. The server starts a
// separate PE32 client with a temporary per-user Automation registration.
#include <stdint.h>
#include <stddef.h>

typedef uint32_t U;
typedef uint16_t W;
typedef struct Obj Obj;
typedef struct {
    U (__stdcall *query)(Obj *, const U *, Obj **);
    U (__stdcall *add)(Obj *);
    U (__stdcall *release)(Obj *);
} Unknown;
typedef struct {
    Unknown base;
    U (__stdcall *create)(Obj *, Obj *, const U *, Obj **);
    U (__stdcall *lock)(Obj *, U);
} Factory;
typedef struct {
    Unknown base;
    void *dispatch[4];
    U (__stdcall *read)(Obj *, U, U *);
} Typed;
struct Obj { const Unknown *v; U refs; };

#define API __declspec(dllimport) __stdcall
API __declspec(noreturn) void ExitProcess(U);
API U CoInitializeEx(void *, U);
API void CoUninitialize(void);
API U CoRegisterClassObject(const U *, Obj *, U, U, U *);
API U CoRevokeClassObject(U);
API U CoCreateInstance(const U *, Obj *, U, const U *, Obj **);
API const W *GetCommandLineW(void);
API U GetCurrentThreadId(void);
API U GetTickCount(void);
API int CreateProcessW(const W *, W *, void *, void *, int, U, void *, const W *, void *, void *);
API U WaitForSingleObject(U, U);
API int GetExitCodeProcess(U, U *);
API int CloseHandle(U);
API int PeekMessageW(void *, U, U, U, U);
API int TranslateMessage(void *);
API U DispatchMessageW(void *);
API U RegCreateKeyExW(U, const W *, U, W *, U, U, void *, U *, U *);
API U RegSetValueExW(U, const W *, U, U, const void *, U);
API U RegCloseKey(U);
API U RegDeleteTreeW(U, const W *);

#ifdef MULTI
#define PATH L"C:\\game\\typedm.exe"
enum { CONTEXT = 0x14, MODE = 1, COUNT = 2 };
#else
#define PATH L"C:\\game\\typed.exe"
enum { CONTEXT = 4, MODE = 0, COUNT = 1 };
#endif
#define LIBID L"{45585774-0000-0000-C000-000000000046}"
#define IKEY L"Software\\Classes\\Interface\\{45585773-0000-0000-C000-000000000046}"
#define LKEY L"Software\\Classes\\TypeLib\\" LIBID
#define USER 0x80000001u
static const U cls[] = {0x45585772, 0, 0xc0, 0x46000000};
static const U typed[] = {0x45585773, 0, 0xc0, 0x46000000};
static const U unknown[] = {0, 0, 0xc0, 0x46000000};
static const U factory[] = {1, 0, 0xc0, 0x46000000};
static Obj server, instance;
static U owner, creates, reads;

static int same(const U *a, const U *b) {
    for (U i = 0; i < 4; ++i) if (a[i] != b[i]) return 0;
    return 1;
}
static U __stdcall add(Obj *o) {
    if (GetCurrentThreadId() != owner) ExitProcess(10);
    return ++o->refs;
}
static U __stdcall release(Obj *o) {
    if (GetCurrentThreadId() != owner || o->refs <= 1) ExitProcess(11);
    return --o->refs;
}
static U __stdcall query(Obj *o, const U *id, Obj **out) {
    *out = NULL;
    if (!same(id, unknown) && !same(id, o == &server ? factory : typed)) return 0x80004002;
    add(o);
    *out = o;
    return 0;
}
static U __stdcall create(Obj *o, Obj *outer, const U *id, Obj **out) {
    if (GetCurrentThreadId() != owner || o != &server || outer) ExitProcess(12);
    ++creates;
    return query(&instance, id, out);
}
static U __stdcall lock(Obj *o, U enabled) {
    (void)o; (void)enabled;
    return 0;
}
static U __stdcall read_value(Obj *o, U input, U *out) {
    if (GetCurrentThreadId() != owner || o != &instance || !out || input != 731)
        ExitProcess(13);
    ++reads;
    *out = input + 19;
    return 0;
}
static const Factory server_vt = {{query, add, release}, create, lock};
static const Typed object_vt = {{query, add, release}, {NULL}, read_value};
static Obj server = {&server_vt.base, 1}, instance = {&object_vt.base, 1};

static int reg(const W *path, const W *name, const W *value) {
    U key, disposition;
    if (RegCreateKeyExW(USER, path, 0, NULL, 0, 0x202, NULL, &key, &disposition)) return 0;
    U ok = disposition == 1;
    if (value) {
        U n = 0;
        while (value[n]) ++n;
        ok = !RegSetValueExW(key, name, 0, 1, value, (n + 1) * 2);
    }
    RegCloseKey(key);
    return ok;
}
static U activate(void) {
    Obj *p = NULL, *id = NULL, *again = NULL;
    U hr = CoCreateInstance(cls, NULL, 4, typed, &p);
    if (hr || !p) return hr ? hr : 31;
    U result = 0, code = 0;
    if (((const Typed *)p->v)->read(p, 731, &result) || result != 750) code = 32;
    else if (p->v->query(p, unknown, &id) || !id) code = 33;
    else if (id->v->query(id, typed, &again) || !again) code = 34;
    if (again) again->v->release(again);
    if (id) id->v->release(id);
    p->v->release(p);
    return code;
}
static U check_activations(void) {
    for (U i = 0; i < COUNT; ++i) {
        U code = activate();
        if (code) return code;
    }
#ifndef MULTI
    Obj *p = NULL;
    if (!CoCreateInstance(cls, NULL, 4, typed, &p) || p) return 35;
#endif
    return 0;
}
static U client(void) {
    // Refuse to alter an existing registration. Remove only newly created trees.
    if (!reg(IKEY, NULL, NULL)) return 20;
    U code = 21;
    if (reg(LKEY, NULL, NULL)) {
        code = 22;
        if (reg(IKEY L"\\ProxyStubClsid32", NULL, L"{00020424-0000-0000-C000-000000000046}") &&
            reg(IKEY L"\\TypeLib", NULL, LIBID) &&
            reg(IKEY L"\\TypeLib", L"Version", L"1.0") &&
            reg(LKEY L"\\1.0\\0\\win32", NULL, PATH))
            code = check_activations();
        if (RegDeleteTreeW(USER, LKEY) && !code) code = 23;
    }
    if (RegDeleteTreeW(USER, IKEY) && !code) code = 24;
    return code;
}
static void pump(void) {
    U msg[8];
    for (U i = 0; i < 64 && PeekMessageW(msg, 0, 0, 0, 1); ++i) {
        TranslateMessage(msg);
        DispatchMessageW(msg);
    }
}
static U run(void) {
    owner = GetCurrentThreadId();
    // Before publishing the test registry data, activate from the registering
    // STA. A direct factory call needs no type library or message pump.
    U cookie = 0;
    if (CoRegisterClassObject(cls, &server, CONTEXT, MODE, &cookie) || !cookie) return 50;
    Obj *p = NULL;
    if (CoCreateInstance(cls, NULL, 1, typed, &p) != 0x80040154 || p) return 51;
    U local = check_activations();
    if (local) return local;
    if (creates != COUNT || reads != COUNT || instance.refs != 1) return 52;
    if (CoRevokeClassObject(cookie) || server.refs != 1) return 53;
    creates = reads = cookie = 0;
    if (CoRegisterClassObject(cls, &server, CONTEXT, MODE, &cookie) || !cookie) return 40;
    static W line[] = PATH L" /client";
    static U startup[17] = {68};
    U pi[4], code = 41;
    if (CreateProcessW(PATH, line, NULL, NULL, 0, 0, NULL, NULL, startup, pi)) {
        CloseHandle(pi[1]);
        code = 42;
        U start = GetTickCount();
        while (GetTickCount() - start < 30000) {
            pump();
            U wait = WaitForSingleObject(pi[0], 5);
            if (wait == 258) continue;
            if (wait || !GetExitCodeProcess(pi[0], &code)) code = 43;
            break;
        }
        CloseHandle(pi[0]);
        start = GetTickCount();
        while (!code && instance.refs != 1 && GetTickCount() - start < 1000) pump();
        if (!code && (creates != COUNT || reads != COUNT || instance.refs != 1)) code = 44;
    }
    if ((CoRevokeClassObject(cookie) || server.refs != 1) && !code) code = 45;
    return code;
}
void mainCRTStartup(void) {
    if (CoInitializeEx(NULL, 2) > 1) ExitProcess(1);
    const W *line = GetCommandLineW();
    U n = 0;
    while (line[n]) ++n;
    const W *suffix = L"/client";
    U i = 0;
    while (n >= 7 && suffix[i] && line[n - 7 + i] == suffix[i]) ++i;
    U code = suffix[i] ? run() : client();
    CoUninitialize();
    ExitProcess(code);
}
