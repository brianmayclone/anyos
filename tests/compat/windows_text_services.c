// SPDX-License-Identifier: MIT
// Text Services Framework: thread manager, documents and their focus, contexts
// with the store of the program, compartments with a sink, languages.
#include <stdint.h>
#include <stddef.h>
typedef uint32_t U;
typedef uintptr_t H;
#define CALL __stdcall
#define API(type) __declspec(dllimport) type CALL
API(U) TF_CreateThreadMgr(void ***);
API(U) TF_GetThreadMgr(void ***);
API(U) CoInitializeEx(void *, U);
API(U) CoCreateInstance(const void *, void *, U, const void *, void ***);
API(H) CreateWindowExW(U, const uint16_t *, const uint16_t *, U, int, int, int, int, H, H, H, void *);
API(int) DestroyWindow(H);
API(H) SetFocus(H);
API(void) ExitProcess(U);
API(void) CoTaskMemFree(void *);
API(H) GetKeyboardLayout(U);
#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)
typedef U(CALL *F1)(void *);
typedef U(CALL *F2)(void *, void *);
typedef U(CALL *F4)(void *, H, void *, void *);
typedef U(CALL *FN)(void *, U, void *, U *);
#define ONE(o, n) ((F1)(((void **)*(o))[n]))(o)
#define TWO(o, n, a) ((F2)(((void **)*(o))[n]))(o, a)
static const U manager_class[4] = {0x529a9e6b, 0x4f236587, 0x7d9c9eab, 0x503c3e68};
static const U manager_id[4] = {0xaa80e801, 0x11d22021, 0x6000e093, 0x6eb867b0};
typedef U(CALL *F3)(void *, U, const void *);
typedef U(CALL *FM)(void *, U, U, void *, void *, void *);
#define ASK(o, id, out) ((U(CALL *)(void *, const void *, void *))(((void **)*(o))[0]))(o, id, out)
static const U unknown_id[4] = {0, 0, 0xc0, 0x46000000}, source_id[4] = {0x4ea48a35, 0x446f60ae, 0xa8e6d68f, 0xf75924d8},
    group_id[4] = {0x7dcf57ac, 0x438b18ad, 0x9b974d82, 0x7c4bb7ff}, store_id[4] = {0x28888fe3, 0x483ac2a0, 0xb18ceaa3, 0x3dff51ce},
    edit_sink_id[4] = {0x8127d409, 0x4683ccd3, 0x3db47a96, 0xf72b485b}, cell_sink_id[4] = {0x743abd5f, 0x48dff26d, 0x8423c58c, 0x649b4192},
    profiles_class[4] = {0x33c53a50, 0x4884f456, 0xfd8549b0, 0xedcf3e64}, profiles_id[4] = {0x1f02b6c5, 0x4ee67842, 0x249a0b8a, 0xca953a18},
    key_a[4] = {1, 2, 3, 4}, key_b[4] = {1, 2, 3, 5};
typedef struct { uint16_t type, reserved[3]; union { int number; void *object; uint64_t bits; void *both[2]; }; } Value;
_Static_assert(sizeof(Value) == 16 + 8 * (sizeof(void *) == 8), "VARIANT");
static int equal(const U *a, const U *b) { return a[0] == b[0] && a[1] == b[1] && a[2] == b[2] && a[3] == b[3]; }

// One object of the program for each role: it counts references and calls.
typedef struct { void **v; U refs, calls; const U *id; void **cell; U inner; } Mine;
static U CALL mine_ask(Mine *o, const U *id, void **out) {
    *out = equal(id, unknown_id) || equal(id, o->id) ? o : 0;
    if (!*out) return 0x80004002u;
    ++o->refs;
    return 0;
}
static U CALL mine_hold(Mine *o) { return ++o->refs; }
static U CALL mine_drop(Mine *o) { return --o->refs; }
static U CALL mine_change(Mine *o, const U *key) { // ITfCompartmentEventSink
    Value v = {.type = 3};
    if (equal(key, key_a)) ++o->calls;
    o->inner = ((F3)(((void **)*o->cell)[3]))(o->cell, 1, &v);
    return 0;
}
// A reference that asks the compartment back, as if another part of the
// program ran there. It would wait forever if msctf held a lock.
static U CALL mine_look(Mine *o) {
    static int inside;
    if (!inside && o->cell) {
        Value v = {0};
        inside = 1;
        if (TWO(o->cell, 4, &v) == 0 && v.type == 13) --o->refs;
        ++o->inner;
        inside = 0;
    }
    return ++o->refs;
}
static U CALL mine_no(Mine *o) { (void)o; ExitProcess(9); return 0; }
static U CALL mine_status(Mine *o, U *status) { ++o->calls; status[0] = 0; status[1] = 4; return 0; }

static void contexts(void **m) {
    void *store_table[] = {mine_ask, mine_hold, mine_drop, mine_no, mine_no, mine_no, mine_status}, *sink_table[] = {mine_ask, mine_hold, mine_drop, mine_no};
    Mine store = {store_table, 1, 0, store_id, 0, 0}, sink = {sink_table, 1, 0, edit_sink_id, 0, 0};
    void **d = 0, **c = 0, **c2 = 0, **c3 = 0, **got = 0, **source = 0, **other = 0, **list = 0, **item[3];
    U cookie = 0, n = 0, status[2] = {1, 1};
    CHECK(TWO(m, 5, &d) == 0);
    FM make = (FM)(((void **)*d)[3]);
    CHECK(make(d, 1, 0, &store, &c, &cookie) == 0 && c && store.refs == 2);
    CHECK(make(d, 1, 0, 0, &c2, &cookie) == 0 && make(d, 1, 0, 0, &c3, &cookie) == 0 && c2 != c3);
    CHECK(TWO(d, 4, 0) == 0x80070057u && TWO(d, 4, &store) == 0x80070057u);       // Push
    CHECK(TWO(d, 4, c) == 0 && TWO(d, 4, c) == 0x80070057u && TWO(d, 4, c2) == 0 && TWO(d, 4, c3) == 0x80040501u);
    CHECK(TWO(d, 6, &got) == 0 && got == c2 && ONE(got, 2));                     // GetTop
    CHECK(TWO(d, 7, &got) == 0 && got == c && ONE(got, 2));                      // GetBase
    CHECK(TWO(d, 8, &list) == 0 && ((FN)(((void **)*list)[4]))(list, 3, item, &n) == 1 && n == 2 && item[0] == c2 && item[1] == c);
    CHECK(ONE(item[0], 2) && ONE(item[1], 2) && ONE(list, 2) == 0);
    CHECK(TWO(c, 16, &other) == 0 && other == d && ONE(other, 2) == 2);          // GetDocumentMgr, c3 holds d
    CHECK(TWO(c, 11, status) == 0 && store.calls == 1 && !status[0] && status[1] == 4);
    CHECK(TWO(c2, 11, status) == 0 && !status[1]);
    CHECK(ASK(c, source_id, &source) == 0 && ASK(source, unknown_id, &got) == 0 && got == c && ONE(got, 2));
    typedef U(CALL * Advise)(void *, const void *, void *, U *);
    CHECK(((Advise)(((void **)*source)[3]))(source, cell_sink_id, &sink, &cookie) == 0x80070057u && sink.refs == 1);
    CHECK(((Advise)(((void **)*source)[3]))(source, edit_sink_id, &sink, &cookie) == 0 && sink.refs == 2);
    CHECK(((U(CALL *)(void *, U))(((void **)*source)[4]))(source, cookie) == 0 && sink.refs == 1);
    CHECK(((U(CALL *)(void *, U))(((void **)*source)[4]))(source, cookie) == 0x80040200u);
    CHECK(((Advise)(((void **)*source)[3]))(source, edit_sink_id, &sink, &cookie) == 0 && ONE(source, 2));
    U(CALL * pop)(void *, U) = (U(CALL *)(void *, U))(((void **)*d)[5]);
    CHECK(pop(d, 2) == 0x80070057u && pop(d, 0) == 0 && pop(d, 0) == 0x80004005u && store.refs == 2);
    CHECK(TWO(c2, 16, &other) == 1 && !other && ONE(c2, 2) == 0);
    CHECK(pop(d, 1) == 0 && store.refs == 1 && TWO(d, 6, &got) == 0 && !got);
    CHECK(ONE(c, 2) == 0 && sink.refs == 1);
    CHECK(TWO(d, 4, c3) == 0 && ONE(c3, 2) == 1 && ONE(d, 2) == 0);              // the document releases what is pushed
}
static void compartments(void **m) {
    void *table[] = {mine_ask, mine_hold, mine_drop, mine_change};
    Mine sink = {table, 1, 0, cell_sink_id, 0, 0};
    void **g = 0, **global = 0, **a = 0, **b = 0, **again = 0, **back = 0, **source = 0;
    Value v = {0}, w = {0};
    U cookie = 0;
    CHECK(ASK(m, group_id, &g) == 0 && ASK(g, manager_id, &back) == 0 && back == m && ONE(back, 2));
    typedef U(CALL * Get)(void *, const void *, void *);
#define CELL(o, key, out) ((Get)(((void **)*(o))[3]))(o, key, out)
    CHECK(CELL(g, key_a, &a) == 0 && CELL(g, key_b, &b) == 0 && a != b && CELL(g, key_a, &again) == 0 && again == a && ONE(again, 2));
    CHECK(TWO(m, 13, &global) == 0 && CELL(global, key_a, &again) == 0 && again != a);
    CHECK(TWO(a, 4, &v) == 1 && !v.type);                                        // GetValue without a value
    sink.cell = a;
    CHECK(ASK(a, source_id, &source) == 0);
    CHECK(((U(CALL *)(void *, const void *, void *, U *))(((void **)*source)[3]))(source, cell_sink_id, &sink, &cookie) == 0);
#define SET(o, value) ((F3)(((void **)*(o))[3]))(o, 1, value)
    v.type = 3; v.number = 7;
    CHECK(SET(a, &v) == 0 && sink.calls == 1 && sink.inner == 0x8000ffffu);
    CHECK(TWO(a, 4, &w) == 0 && w.type == 3 && w.number == 7 && TWO(b, 4, &w) == 1 && TWO(again, 4, &w) == 1);
    v.type = 5;
    CHECK(SET(a, &v) == 0x80070057u && SET(a, 0) == 0x80070057u && sink.calls == 1);
    v.type = 13; v.object = &sink;
    CHECK(SET(a, &v) == 0 && sink.refs == 3 && sink.calls == 2 && TWO(a, 4, &w) == 0 && w.object == &sink && sink.refs == 4);
    --sink.refs;
    table[1] = mine_look, table[3] = mine_drop; // the change is not of interest here
    sink.inner = 0;
    CHECK(TWO(a, 4, &w) == 0 && w.object == &sink && sink.inner == 1);
    --sink.refs;
    U before = sink.refs;
    v.type = 3;
    ++sink.refs; // for mine_drop as OnChange
    CHECK(SET(a, &v) == 0 && sink.inner == 2 && sink.refs == before - 1);
    CHECK(((U(CALL *)(void *, U, const void *))(((void **)*g)[4]))(g, 1, key_a) == 0);
    CHECK(((U(CALL *)(void *, U, const void *))(((void **)*g)[4]))(g, 1, key_a) == 0x80040200u);
    CHECK(ONE(source, 2) == 1 && ONE(a, 2) == 0 && sink.refs == 1);
    ONE(again, 2); ONE(b, 2); ONE(g, 2);
}
static void languages(void) {
    void **p = 0, **list = 0, **item = 0;
    uint16_t language = 0, *all = 0;
    U n = 0, found = 0;
    CHECK(CoCreateInstance(profiles_class, 0, 1, manager_id, &p) == 0x80004002u && !p);
    CHECK(CoCreateInstance(profiles_class, 0, 1, profiles_id, &p) == 0 && p);
    CHECK(TWO(p, 13, &language) == 0 && language == (uint16_t)GetKeyboardLayout(0)); // GetCurrentLanguage
    CHECK(((U(CALL *)(void *, uint16_t))(((void **)*p)[14]))(p, language) == 0);     // ChangeCurrentLanguage
    CHECK(((U(CALL *)(void *, void *, U *))(((void **)*p)[15]))(p, &all, &n) == 0 && n && all);
    for (U i = 0; i < n; ++i) found += all[i] == language;
    CHECK(found == 1);
    CoTaskMemFree(all);
    CHECK(((U(CALL *)(void *, uint16_t, void *))(((void **)*p)[16]))(p, language, &list) == 0);
    CHECK(((FN)(((void **)*list)[4]))(list, 1, &item, &n) == 1 && !n && ONE(list, 2) == 0);
    ONE(p, 2);
}
void mainCRTStartup(void) {
    void **m = 0, **again = 0, **a = 0, **b = 0, **got = 0, **list = 0, **item[3];
    U id = 0, id2 = 0, n = 0;
    CHECK(TF_GetThreadMgr(&m) == 1 && !m);
    CHECK(TF_CreateThreadMgr(0) == 0x80070057u);
    CHECK(TF_CreateThreadMgr(&m) == 0 && m);
    CHECK(TF_GetThreadMgr(&again) == 0 && again == m && ONE(again, 2) == 1);
    CHECK(CoInitializeEx(0, 2) == 0);
    CHECK(CoCreateInstance(manager_class, 0, 1, manager_id, &again) == 0 && again == m && ONE(again, 2) == 1);
    CHECK(ONE(m, 4) == 0x8000ffffu);                                             // Deactivate without Activate
    CHECK(TWO(m, 3, &id) == 0 && id && TWO(m, 3, &id2) == 0 && id == id2);       // Activate
    CHECK(ONE(m, 4) == 0 && ONE(m, 4) == 0 && ONE(m, 4) == 0x8000ffffu);
    CHECK(TWO(m, 7, &got) == 1 && !got);                                         // GetFocus
    CHECK(TWO(m, 5, &a) == 0 && a && TWO(m, 5, &b) == 0 && b && a != b);         // CreateDocumentMgr
    CHECK(TWO(m, 6, &list) == 0 && ((FN)(((void **)*list)[4]))(list, 3, item, &n) == 1 && n == 2);
    CHECK(ONE(item[0], 2) && ONE(item[1], 2) && ONE(list, 2) == 0);
    CHECK(TWO(m, 8, a) == 0 && TWO(m, 7, &got) == 0 && got == a && ONE(got, 2) == 1); // SetFocus
    CHECK(TWO(m, 8, 0) == 0 && TWO(m, 7, &got) == 1 && !got);
    CHECK(TWO(a, 6, &got) == 0 && !got && TWO(a, 8, &list) == 0);                // GetTop, EnumContexts
    CHECK(((FN)(((void **)*list)[4]))(list, 1, item, &n) == 1 && n == 0 && ONE(list, 2) == 0);
    contexts(m);
    compartments(m);
    languages();
    H h = CreateWindowExW(0, L"Static", L"Text", 0x10cf0000, 50, 50, 200, 100, 0, 0, 0, 0);
    CHECK(h);
    F4 associate = (F4)(((void **)*m)[9]);
    CHECK(associate(m, 0x1234, a, &got) == 0x80070057u);
    CHECK(associate(m, h, a, &got) == 0 && !got);
    CHECK(associate(m, h, b, &got) == 0 && got == a && ONE(got, 2) == 1);
    SetFocus(h);
    int focused = 0;
    CHECK(TWO(m, 10, &focused) == 0);                                            // IsThreadFocus
    CHECK(!focused || (TWO(m, 7, &got) == 0 && got == b && ONE(got, 2) == 1));
    CHECK(TWO(m, 8, a) == 0 && TWO(m, 7, &got) == 0 && got == a && ONE(got, 2) == 1);
    CHECK(ONE(a, 2) == 0 && TWO(m, 7, &got) == 1 && !got);                       // focus keeps nothing alive
    CHECK(ONE(m, 2) == 0 && ONE(b, 2) == 0);                                     // manager first
    CHECK(TF_GetThreadMgr(&m) == 1 && !m);
    DestroyWindow(h);
    ExitProcess(0);
}
