// SPDX-License-Identifier: MIT
// Container helpers of ole32: running state, external locks, advise holders,
// verbs and class information from the registry.
#include <stdint.h>
typedef uint32_t U;
typedef uint16_t W;
typedef uintptr_t H;
typedef struct { W clipboard; void *device; U aspect; int index; U medium; } Format;
typedef struct { Format format; U flags; void *sink; U cookie; } Connection;
typedef struct { int verb; W *name; U flags, attributes; } Verb;
#define API __declspec(dllimport)
API void ExitProcess(U);
API U OleInitialize(void *);
API void OleUninitialize(void);
API void CoTaskMemFree(void *);
API U OleSetContainedObject(void *, int);
API U OleRun(void *);
API int OleIsRunning(void *);
API U OleLockRunning(void *, int, int);
API U CoLockObjectExternal(void *, int, int);
API U OleDraw(void *, U, H, const int *);
API U OleRegGetMiscStatus(const void *, U, U *);
API U OleRegGetUserType(const void *, U, W **);
API U OleRegEnumVerbs(const void *, void **);
API U CoGetTreatAsClass(const void *, void *);
API U CreateOleAdviseHolder(void **);
API U CreateDataAdviseHolder(void **);
API long RegCreateKeyExW(H, const W *, U, W *, U, U, void *, H *, U *);
API long RegSetValueExW(H, const W *, U, U, const void *, U);
API long RegCloseKey(H);
#define CALL(o, slot, ...) ((U (*)(void *, ##__VA_ARGS__))(*(void ***)(o))[slot])

static const U unknown[4] = {0, 0, 0xc0, 0x46000000}, runnable[4] = {0x126, 0, 0xc0, 0x46000000},
               sink_id[4] = {0x10f, 0, 0xc0, 0x46000000};
static int same(const U *a, const U *b) { return a[0] == b[0] && a[1] == b[1] && a[2] == b[2] && a[3] == b[3]; }
static int references = 1, contained = -1, runs, locked, changes, closed, aspect;
static U query(void *, const U *, void **);
static U retain(void *o) { return (void)o, (U)++references; }
static U release(void *o) { return (void)o, (U)--references; }
static U run(void *o, void *context) { return (void)o, (void)context, (U)(runs++, 0); }
static int running(void *o) { return (void)o, runs > 0; }
static U lock(void *o, int on, int close) { return (void)o, (void)close, (U)(locked += on ? 1 : -1, 0); }
static U contain(void *o, int on) { return (void)o, (U)(contained = on, 0); }
static U none(void) { return 0x80004001; }
static U changed(void *o, const Format *f, const U *medium) {
    (void)o;
    ++changes;
    aspect = medium[0] ? -1 : (int)f->aspect;
    return 0;
}
static U close(void *o) { return (void)o, (U)(++closed, 0); }
static void *const object_table[] = {query, retain, release, none, run, running, lock, contain};
static void *const sink_table[] = {query, retain, release, changed, none, none, none, close};
static void *const *object = object_table, *const *sink = sink_table;
static U query(void *o, const U *id, void **out) {
    *out = 0;
    if (!same(id, unknown) && !same(id, o == (void *)&object ? runnable : sink_id)) return 0x80004002;
    ++references;
    *out = o;
    return 0;
}
static void set(const W *path, const W *text) {
    H key;
    U n = 0;
    while (text[n]) ++n;
    if (RegCreateKeyExW(0x80000000u, path, 0, 0, 0, 0xf003f, 0, &key, 0)) ExitProcess(1);
    if (RegSetValueExW(key, 0, 0, 1, text, (n + 1) * 2)) ExitProcess(2);
    RegCloseKey(key);
}
#define CHECK(code, what) do { if (!(what)) ExitProcess(code); } while (0)
#define CLASS L"CLSID\\{5A1E57ED-0001-4000-8000-0123456789AB}"

void mainCRTStartup(void) {
    static const U class_id[4] = {0x5a1e57ed, 0x40000001, 0x23010080, 0xab896745},
                   other[4] = {0x5a1e57ed, 0x40000002, 0x23010080, 0xab896745};
    CHECK(3, !OleInitialize(0));
    CHECK(4, !OleSetContainedObject(&object, 1) && contained == 1);
    CHECK(5, !OleIsRunning(&object) && !OleRun(&object) && runs == 1 && OleIsRunning(&object) == 1);
    CHECK(6, !OleLockRunning(&object, 1, 0) && locked == 1 && !OleLockRunning(&object, 0, 1) && !locked);
    // An object without IRunnableObject counts as running.
    CHECK(7, !OleRun(&sink) && OleIsRunning(&sink) == 1 && !OleSetContainedObject(&sink, 1));
    CHECK(8, OleDraw(&sink, 1, 0, 0) == 0x80040057 && references == 1);
    CHECK(9, !CoLockObjectExternal(&object, 1, 0) && references == 2 && !CoLockObjectExternal(&object, 1, 0) && references == 3);
    CHECK(10, !CoLockObjectExternal(&object, 0, 1) && !CoLockObjectExternal(&object, 0, 1) && references == 1);
    CHECK(11, !CoLockObjectExternal(&object, 0, 1) && references == 1);

    void *holder, *list;
    U cookie = 0, second = 0, n = 0;
    CHECK(20, !CreateOleAdviseHolder(&holder) && !CALL(holder, 3, void *, U *)(holder, &sink, &cookie) && cookie);
    CHECK(21, !CALL(holder, 8)(holder) && closed == 1);
    Connection c;
    CHECK(22, !CALL(holder, 5, void **)(holder, &list) && !CALL(list, 3, U, void *, U *)(list, 1, &c, &n) && n == 1);
    CHECK(23, c.sink == (void *)&sink && c.cookie == cookie);
    release(c.sink);
    CHECK(24, CALL(list, 3, U, void *, U *)(list, 1, &c, &n) == 1 && !n);
    CALL(list, 2)(list);
    CHECK(25, !CALL(holder, 4, U)(holder, cookie) && CALL(holder, 4, U)(holder, cookie) == 0x80040004);
    CHECK(26, !CALL(holder, 2)(holder) && references == 1);

    Format f = {13, 0, 1, -1, 1};
    CHECK(30, !CreateDataAdviseHolder(&holder));
    CHECK(31, !CALL(holder, 3, void *, const Format *, U, void *, U *)(holder, 0, &f, 1, &sink, &cookie));
    f.aspect = 4;
    CHECK(32, !CALL(holder, 3, void *, const Format *, U, void *, U *)(holder, 0, &f, 1 | 4, &sink, &second) && second != cookie);
    CHECK(33, !CALL(holder, 6, void *, U, U)(holder, 0, 0, 0) && changes == 2 && aspect == 4);
    // The second one asked for a single notice.
    CHECK(34, !CALL(holder, 6, void *, U, U)(holder, 0, 0, 0) && changes == 3 && aspect == 1);
    CHECK(35, !CALL(holder, 2)(holder) && references == 1);

    U status;
    W *name;
    CHECK(40, OleRegGetMiscStatus(other, 1, &status) == 0x80040154 && !status);
    set(CLASS, L"Test object");
    CHECK(41, OleRegEnumVerbs(class_id, &list) == 0x80040180);
    CHECK(42, !OleRegGetMiscStatus(class_id, 1, &status) && !status);
    set(CLASS L"\\MiscStatus", L"32");
    set(CLASS L"\\MiscStatus\\1", L"131473");
    CHECK(43, !OleRegGetMiscStatus(class_id, 1, &status) && status == 131473);
    CHECK(44, !OleRegGetMiscStatus(class_id, 4, &status) && status == 32);
    set(CLASS L"\\AuxUserType\\2", L"Short");
    CHECK(45, !OleRegGetUserType(class_id, 2, &name) && name[0] == 'S' && name[5] == 0);
    CoTaskMemFree(name);
    CHECK(46, !OleRegGetUserType(class_id, 3, &name) && name[0] == 'T' && name[11] == 0);
    CoTaskMemFree(name);
    set(CLASS L"\\Verb\\0", L"&Edit,8,2");
    set(CLASS L"\\Verb\\-1", L"Show");
    Verb verbs[3];
    CHECK(47, !OleRegEnumVerbs(class_id, &list) && CALL(list, 3, U, void *, U *)(list, 3, verbs, &n) == 1 && n == 2);
    CHECK(48, verbs[0].verb == -1 && verbs[0].name[3] == 'w' && !verbs[0].flags);
    CHECK(49, !verbs[1].verb && verbs[1].name[4] == 't' && !verbs[1].name[5] && verbs[1].flags == 8 && verbs[1].attributes == 2);
    CoTaskMemFree(verbs[0].name);
    CoTaskMemFree(verbs[1].name);
    CHECK(50, !CALL(list, 2)(list));
    U found[4];
    CHECK(51, CoGetTreatAsClass(class_id, found) == 1 && same(found, class_id));
    set(CLASS L"\\TreatAs", L"{5A1E57ED-0002-4000-8000-0123456789AB}");
    CHECK(52, !CoGetTreatAsClass(class_id, found) && same(found, other));
    OleUninitialize();
    ExitProcess(0);
}
