// SPDX-License-Identifier: MIT
// Put both executables in C:\ and launch rot64.exe. The PE64 STA must
// service the PE32 lookup while pumping, then revoke the item externally.
#include <stdint.h>
#include <stddef.h>

typedef uint32_t U;
typedef uint16_t W;
typedef uintptr_t H;
typedef struct Obj Obj;
typedef struct Rot Rot;
#define CALL __stdcall
#define API __declspec(dllimport) CALL
struct Obj {
    const struct VTable {
        U (CALL *query)(Obj *, const uint8_t *, Obj **);
        U (CALL *add)(Obj *);
        U (CALL *release)(Obj *);
    } *v;
};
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
API __declspec(noreturn) void ExitProcess(U);
API U CoInitializeEx(void *, U);
API void CoUninitialize(void);
API U GetRunningObjectTable(U, Rot **);
API U CreateItemMoniker(const W *, const W *, Obj **);
static const uint8_t unknown[16] = {[8] = 0xc0, [15] = 0x46};

#ifndef _WIN64
API const W *GetCommandLineW(void);

static U check(Rot *rot, Obj *item) {
    const W *p = GetCommandLineW();
    if (!p) return 30;
    while (*p && *p != '/') ++p;
    if (*p) {
        const W *suffix = L"/absent";
        while (*p && *p == *suffix) { ++p; ++suffix; }
        if (*p || *suffix) return 31;
        Obj *missing = (Obj *)1;
        if (rot->v->running(rot, item) != 1) return 32;
        if (rot->v->get(rot, item, &missing) != 0x800401e3u || missing) return 33;
        return 0;
    }
    for (U i = 0; i < 2; ++i) {
        Obj *proxy = NULL, *identity = NULL;
        if (rot->v->running(rot, item)) return 34;
        if (rot->v->get(rot, item, &proxy) || !proxy) return 35;
        if (proxy->v->query(proxy, unknown, &identity) || identity != proxy) return 36;
        identity->v->release(identity);
        proxy->v->release(proxy);
    }
    return 0;
}
#else
API U CreateClassMoniker(const uint8_t *, Obj **);
API U PeekMessageW(void *, H, U, U, U);
API U TranslateMessage(void *);
API intptr_t DispatchMessageW(void *);
API int CreateProcessW(const W *, W *, void *, void *, int, U, void *, const W *, void *, void *);
API U GetCurrentThreadId(void);
API U GetTickCount(void);
API U WaitForSingleObject(H, U);
API int GetExitCodeProcess(H, U *);
API int CloseHandle(H);

static U refs = 1, queries, owner;
static U CALL add(Obj *o) {
    (void)o;
    if (GetCurrentThreadId() != owner) ExitProcess(4);
    return ++refs;
}
static U CALL release(Obj *o) {
    (void)o;
    if (!refs || GetCurrentThreadId() != owner) ExitProcess(5);
    return --refs;
}
static U CALL query(Obj *o, const uint8_t *iid, Obj **out) {
    *out = NULL;
    for (unsigned i = 0; i < 16; ++i)
        if (iid[i] != unknown[i]) return 0x80004002;
    ++queries;
    add(o);
    *out = o;
    return 0;
}
static const struct VTable methods = {query, add, release};
static Obj server = {&methods};

static void pump(void) {
    H msg[8];
    for (U n = 0; n < 64 && PeekMessageW(msg, 0, 0, 0, 1); ++n) {
        TranslateMessage(msg);
        DispatchMessageW(msg);
    }
}

static U client(W *line) {
    struct { H process, thread; U pid, tid; } pi;
    H startup[13] = {104}; // sizeof(STARTUPINFOW) on Win64
    if (!CreateProcessW(L"C:\\rot32.exe", line, NULL, NULL, 0, 0, NULL, NULL, startup, &pi))
        return 10;
    CloseHandle(pi.thread);
    U result = 11;
    U start = GetTickCount();
    while (GetTickCount() - start < 20000) {
        pump();
        U wait = WaitForSingleObject(pi.process, 5);
        if (wait == 258) continue;
        if (wait || !GetExitCodeProcess(pi.process, &result)) result = 12;
        break;
    }
    CloseHandle(pi.process);
    return result;
}

// Programs enter their application object with a weak registration of its
// class. It holds until it is revoked.
static U check_class(Rot *rot) {
    static const uint8_t class[16] = {0x57, 0x58, 0x45, 1};
    Obj *name = NULL, *found = NULL;
    U key = 0, before = refs;
    if (CreateClassMoniker(class, &name) || !name) return 17;
    if (rot->v->publish(rot, 0, &server, name, &key) || !key) return 18;
    if (rot->v->running(rot, name) || rot->v->get(rot, name, &found) || found != &server) return 19;
    release(found);
    if (rot->v->revoke(rot, key) || rot->v->running(rot, name) != 1 || refs != before) return 20;
    name->v->release(name);
    return 0;
}

static U check(Rot *rot, Obj *item) {
    static W first[] = L"C:\\rot32.exe";
    static W second[] = L"C:\\rot32.exe /absent";
    owner = GetCurrentThreadId();
    U key = check_class(rot);
    if (key) return key;
    if (rot->v->publish(rot, 1, &server, item, &key) || !key) return 13;
    U initial = queries;
    U status = client(first);
    // Let pending releases drain before checking that only the local and
    // strong ROT references remain, independently of explicit revocation.
    U start = GetTickCount();
    while (refs > 2 && GetTickCount() - start < 1000) pump();
    if (!status && (queries == initial || refs != 2)) status = 14;
    if (rot->v->revoke(rot, key) && !status) status = 15;
    if (!status && (refs != 1 || rot->v->running(rot, item) != 1)) status = 16;
    if (!status) status = client(second);
    return status;
}
#endif

void mainCRTStartup(void) {
    if ((int32_t)CoInitializeEx(NULL, 2) < 0) ExitProcess(1);
    Rot *rot = NULL;
    Obj *item = NULL;
    U status = 2;
    if (!GetRunningObjectTable(0, &rot) && rot) {
        status = 3;
        if (!CreateItemMoniker(L"!", L"WXE.CrossBitness2026", &item) && item) {
            status = check(rot, item);
            item->v->release(item);
        }
        rot->v->release(rot);
    }
    CoUninitialize();
    ExitProcess(status);
}
