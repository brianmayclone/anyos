// SPDX-License-Identifier: MIT
// The class objects of a PE32+ server: contexts, uses, suspension, and
// HKEY_CLASSES_ROOT as the view of the registered classes. Exits with 0.
#include <stdint.h>
#define IMPORT __declspec(dllimport)
typedef uint32_t U;
typedef uint16_t W;
typedef uintptr_t H;
typedef struct { U a; uint16_t b, c; uint8_t d[8]; } Id;
IMPORT U CoInitializeEx(void *, U);
IMPORT void CoUninitialize(void);
IMPORT U CoRegisterClassObject(const Id *, void *, U, U, U *);
IMPORT U CoRevokeClassObject(U);
IMPORT U CoGetClassObject(const Id *, U, void *, const Id *, void **);
IMPORT U CoSuspendClassObjects(void);
IMPORT U CoResumeClassObjects(void);
IMPORT U CoAddRefServerProcess(void);
IMPORT U CoReleaseServerProcess(void);
typedef struct { const Id *iid; void *object; U hr; } Query;
IMPORT U CoCreateInstanceEx(const Id *, void *, U, void *, U, Query *);
IMPORT int RegCreateKeyExW(H, const W *, U, W *, U, U, void *, H *, U *);
IMPORT int RegOpenKeyExW(H, const W *, U, U, H *);
IMPORT int RegSetValueExW(H, const W *, U, U, const void *, U);
IMPORT int RegQueryValueExW(H, const W *, U *, U *, void *, U *);
IMPORT int RegDeleteKeyW(H, const W *);
IMPORT int RegCloseKey(H);
IMPORT __declspec(noreturn) void ExitProcess(U);
#define CHECK(n, x) do { if (!(x)) ExitProcess(n); } while (0)

static const Id unknown = {0, 0, 0, {0xc0, 0, 0, 0, 0, 0, 0, 0x46}},
                factory = {1, 0, 0, {0xc0, 0, 0, 0, 0, 0, 0, 0x46}},
                other = {0x77, 1, 2, {3}}, cls = {0x5a11e0f1, 0x1234, 0x4321, {1, 2, 3, 4, 5, 6, 7, 8}};
static int same(const Id *a, const Id *b) {
    const uint8_t *x = (const void *)a, *y = (const void *)b;
    for (int i = 0; i < 16; ++i) if (x[i] != y[i]) return 0;
    return 1;
}
typedef struct { const void *const *vt; int refs; } Server;
static U query(Server *s, const Id *iid, void **out) {
    *out = 0;
    if (!same(iid, &unknown) && !same(iid, &factory)) return 0x80004002u;
    ++s->refs;
    *out = s;
    return 0;
}
static U add(Server *s) { return (U)++s->refs; }
static U release(Server *s) { return (U)--s->refs; }
static U create(Server *s, void *outer, const Id *iid, void **out) {
    return outer ? 0x80040110u : query(s, iid, out);
}
static U lock(Server *s, int on) { (void)s; (void)on; return 0; }
static const void *const methods[] = {query, add, release, create, lock};
static Server server = {methods, 1};
static U get(U context) {
    void *out;
    U hr = CoGetClassObject(&cls, context, 0, &factory, &out);
    if (!hr) release(out);
    return hr;
}

static void classes(void) {
    enum { INPROC = 1, LOCAL = 4, REMOTE = 16 };
    const U MISSING = 0x80040154u; // REGDB_E_CLASSNOTREG
    U cookie;
    CHECK(1, get(LOCAL) == MISSING && CoRegisterClassObject(&cls, &server, 0, 1, &cookie) == 0x80070057u);
    // Many uses: also inside the process.
    CHECK(2, !CoRegisterClassObject(&cls, &server, LOCAL, 1, &cookie) && server.refs == 2);
    CHECK(3, !get(LOCAL) && !get(INPROC) && !get(LOCAL | REMOTE) && !get(LOCAL));
    CHECK(4, !CoRevokeClassObject(cookie) && server.refs == 1 && get(LOCAL) == MISSING);
    // Separate: only where it was registered.
    CHECK(5, !CoRegisterClassObject(&cls, &server, LOCAL, 2, &cookie) && get(INPROC) == MISSING && !get(LOCAL));
    CHECK(6, !CoRevokeClassObject(cookie));
    // A single use, and the cookie is still there to revoke.
    CHECK(7, !CoRegisterClassObject(&cls, &server, LOCAL, 0, &cookie) && !get(LOCAL) && get(LOCAL) == MISSING);
    CHECK(8, !CoRevokeClassObject(cookie) && server.refs == 1);
    // Suspended until all are resumed, and again without references.
    CHECK(9, !CoRegisterClassObject(&cls, &server, LOCAL, 1 | 4, &cookie) && get(LOCAL) == MISSING);
    CHECK(10, !CoResumeClassObjects() && !get(LOCAL) && !CoSuspendClassObjects() && get(LOCAL) == MISSING);
    CHECK(11, !CoResumeClassObjects() && CoAddRefServerProcess() == 1 && CoAddRefServerProcess() == 2);
    CHECK(12, CoReleaseServerProcess() == 1 && !get(LOCAL) && !CoReleaseServerProcess() && get(LOCAL) == MISSING);
    CHECK(13, !CoResumeClassObjects());
    // Several interfaces of one new object.
    Query q[2] = {{&factory, 0, 0}, {&unknown, 0, 0}};
    CHECK(14, !CoCreateInstanceEx(&cls, 0, LOCAL, 0, 2, q) && q[0].object == &server && q[1].object == &server);
    release(&server), release(&server);
    q[0] = (Query){&other, 0, 0}, q[1].object = 0;
    CHECK(15, CoCreateInstanceEx(&cls, 0, LOCAL, 0, 2, q) == 0x80012u && q[0].hr == 0x80004002u && !q[0].object &&
              !q[1].hr && q[1].object);
    release(&server);
    CHECK(16, CoCreateInstanceEx(&cls, 0, LOCAL, 0, 1, q) == 0x80004002u && server.refs == 2);
    CHECK(17, !CoRevokeClassObject(cookie) && server.refs == 1);
}

static void classes_root(void) {
    const H root = 0x80000000u, machine = 0x80000002u;
    const W *name = L"WXEClassProbe.1\\server", *path = L"Software\\Classes\\WXEClassProbe.1\\server";
    H key, seen;
    U how = 0, value = 7, size = 4;
    CHECK(30, !RegCreateKeyExW(machine, path, 0, 0, 0, 0x2001f, 0, &key, &how) && how == 1);
    CHECK(31, !RegSetValueExW(key, 0, 0, 4, &value, 4) && !RegCloseKey(key));
    // Any access finds it, and creating it opens it.
    static const U access[] = {1, 0x20019, 0x2001f, 0xf003f, 0x2000000};
    for (U i = 0; i < 5; ++i) {
        CHECK(32 + i, !RegOpenKeyExW(root, name, 0, access[i], &seen));
        value = 0, size = 4;
        CHECK(40 + i, !RegQueryValueExW(seen, 0, 0, 0, &value, &size) && value == 7 && !RegCloseKey(seen));
    }
    how = value = 0, size = 4;
    CHECK(50, !RegCreateKeyExW(root, name, 0, 0, 0, 0x2001f, 0, &seen, &how) && how == 2);
    CHECK(51, !RegQueryValueExW(seen, 0, 0, 0, &value, &size) && value == 7);
    value = 8;
    CHECK(52, !RegSetValueExW(seen, 0, 0, 4, &value, 4) && !RegCloseKey(seen));
    CHECK(53, !RegOpenKeyExW(machine, path, 0, 1, &seen));
    CHECK(54, !RegQueryValueExW(seen, 0, 0, 0, &value, &size) && value == 8 && !RegCloseKey(seen));
    CHECK(55, !RegDeleteKeyW(root, name) && RegOpenKeyExW(machine, path, 0, 1, &seen) == 2);
    CHECK(56, !RegDeleteKeyW(machine, L"Software\\Classes\\WXEClassProbe.1"));
    // A class nobody has yet.
    CHECK(57, RegOpenKeyExW(root, name, 0, 0x2001f, &seen) == 2);
    CHECK(58, !RegCreateKeyExW(root, name, 0, 0, 0, 0x2001f, 0, &seen, &how) && how == 1 && !RegCloseKey(seen));
    CHECK(59, !RegDeleteKeyW(root, name) && !RegDeleteKeyW(root, L"WXEClassProbe.1"));
}

void mainCRTStartup(void) {
    CHECK(60, !CoInitializeEx(0, 2));
    classes();
    CoUninitialize();
    classes_root();
    ExitProcess(0);
}
