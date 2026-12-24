// SPDX-License-Identifier: MIT
// The global interface table hands objects to other threads of the process.
#include <stdint.h>
#define I __declspec(dllimport)
typedef uint32_t U;
typedef uintptr_t H;
I U CoInitializeEx(void *, U);
I void CoUninitialize(void);
I U CoCreateInstance(const U *, void *, U, const U *, void **);
I U CoCreateFreeThreadedMarshaler(void *, void **);
I U CreateStreamOnHGlobal(void *, int, void **);
I H CreateThread(void *, uintptr_t, U (*)(void *), void *, U, U *);
I U WaitForSingleObject(H, U);
I int GetExitCodeThread(H, U *);
I int CloseHandle(H);
I __declspec(noreturn) void ExitProcess(U);
#define CHECK(n, x) do { if (!(x)) ExitProcess(n); } while (0)

static const U unknown[] = {0, 0, 0xc0, 0x46000000}, table_class[] = {0x323, 0, 0xc0, 0x46000000},
               table_iid[] = {0x146, 0, 0xc0, 0x46000000}, marshal_iid[] = {3, 0, 0xc0, 0x46000000},
               own_iid[] = {0x11111111, 2, 3, 4}, stream_iid[] = {12, 0, 0xc0, 0x46000000};
typedef struct { void **vt; int refs; void *marshal; } Thing;
static int same(const U *a, const U *b) { return a[0] == b[0] && a[1] == b[1] && a[2] == b[2] && a[3] == b[3]; }
static U add(Thing *t) { return ++t->refs; }
static U release(Thing *t) { return --t->refs; }
static U query(Thing *t, const U *iid, void **out) {
    if (same(iid, marshal_iid) && t->marshal) {
        void **inner = t->marshal;
        return ((U(*)(void *, const U *, void **))(*(void ***)inner)[0])(inner, iid, out);
    }
    *out = 0;
    if (!same(iid, unknown) && !same(iid, own_iid)) return 0x80004002;
    *out = t;
    ++t->refs;
    return 0;
}
static void *methods[] = {query, add, release};
typedef struct {
    struct {
        U (*query)(void *, const U *, void **);
        U (*add)(void *);
        U (*release)(void *);
        U (*put)(void *, void *, const U *, U *);
        U (*revoke)(void *, U);
        U (*get)(void *, U, const U *, void **);
    } *vt;
} Table;
static Table *table;
static U cookie;
static void *stream;
static U reader(void *mode) {
    if (!CoInitializeEx(0, (U)(uintptr_t)mode)) {
        void *out = 0;
        if (stream) {
            U size = 0, hr = table->vt->get(table, cookie, stream_iid, &out);
            char byte = 0;
            typedef U (*Read)(void *, void *, U, U *);
            if (!hr && (out != stream || (*(Read **)out)[3](out, &byte, 1, &size) || byte != 'x')) hr = 3;
            CoUninitialize();
            return hr;
        }
        U hr = table->vt->get(table, cookie, own_iid, &out);
        if (out) release(out);
        CoUninitialize();
        return hr;
    }
    return 1;
}
static U from_thread(U mode) {
    U code = 2;
    H thread = CreateThread(0, 0, reader, (void *)(uintptr_t)mode, 0, 0);
    WaitForSingleObject(thread, 10000);
    GetExitCodeThread(thread, &code);
    CloseHandle(thread);
    return code;
}

void mainCRTStartup(void) {
    enum { STA = 2, MTA = 0 };
    const U WRONG_THREAD = 0x8001010e;
    void *out;
    CHECK(1, !CoInitializeEx(0, STA) && !CoCreateInstance(table_class, 0, 1, table_iid, (void **)&table));
    CHECK(2, !CoCreateInstance(table_class, 0, 1, unknown, &out) && out == table);
    Thing plain = {methods, 1, 0}, agile = {methods, 1, 0};
    U other = 0;
    CHECK(3, !table->vt->put(table, &plain, own_iid, &cookie) && cookie && plain.refs == 2);
    CHECK(4, !table->vt->get(table, cookie, own_iid, &out) && out == &plain && plain.refs == 3 && release(out) == 2);
    CHECK(5, table->vt->get(table, cookie, table_iid, &out) == 0x80004002 && !out && plain.refs == 2);
    // The object of an STA is not called directly from another thread.
    CHECK(6, from_thread(MTA) == WRONG_THREAD && from_thread(STA) == WRONG_THREAD && plain.refs == 2);
    CHECK(7, !CoCreateFreeThreadedMarshaler(&agile, &agile.marshal));
    CHECK(8, !table->vt->put(table, &agile, own_iid, &other) && other != cookie && agile.refs == 2);
    U first = cookie;
    cookie = other;
    CHECK(9, !from_thread(MTA) && !from_thread(STA) && agile.refs == 2);
    CHECK(10, !table->vt->revoke(table, first) && plain.refs == 1 && table->vt->revoke(table, first) == 0x80070057);
    CHECK(11, table->vt->get(table, first, own_iid, &out) == 0x80070057 && !out);
    CHECK(12, table->vt->put(table, &plain, marshal_iid, &first) == 0x80004002 && !first && plain.refs == 1);
    CHECK(13, !table->vt->revoke(table, cookie) && agile.refs == 1);
    // Streams in memory can be read by any thread.
    typedef U (*Write)(void *, const void *, U, U *);
    typedef U (*Seek)(void *, int64_t, U, uint64_t *);
    CHECK(14, !CreateStreamOnHGlobal(0, 1, &out) && !(*(Write **)out)[4](out, "x", 1, 0) && !(*(Seek **)out)[5](out, 0, 0, 0));
    CHECK(15, !table->vt->put(table, out, stream_iid, &cookie));
    stream = out;
    CHECK(16, !from_thread(MTA));
    ExitProcess(0);
}
