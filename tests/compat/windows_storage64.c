// SPDX-License-Identifier: MIT
// PE32+: structured storage. Leaves C:\test64.stg for an independent look.
#include <stddef.h>
#include <stdint.h>
typedef uint32_t U;
typedef uint16_t W;
typedef uint64_t Q;
typedef struct Stream Stream;
typedef struct Storage Storage;
typedef struct Bytes Bytes;
typedef struct Enum Enum;
typedef struct { W *name; U type; Q size, modified, created, accessed; U mode, locks; U clsid[4]; U state, reserved; } Stat;
struct Stream { const struct {
    U (*query)(Stream *, const void *, void **), (*add)(Stream *), (*release)(Stream *);
    U (*read)(Stream *, void *, U, U *), (*write)(Stream *, const void *, U, U *);
    U (*seek)(Stream *, int64_t, U, Q *), (*resize)(Stream *, Q), (*copy)(Stream *, Stream *, Q, Q *, Q *);
    U (*commit)(Stream *, U), (*revert)(Stream *), (*lock)(Stream *, Q, Q, U), (*unlock)(Stream *, Q, Q, U);
    U (*stat)(Stream *, Stat *, U), (*clone)(Stream *, Stream **);
} *v; };
struct Storage { const struct {
    U (*query)(Storage *, const void *, void **), (*add)(Storage *), (*release)(Storage *);
    U (*create)(Storage *, const W *, U, U, U, Stream **), (*open)(Storage *, const W *, void *, U, U, Stream **);
    U (*create_storage)(Storage *, const W *, U, U, U, Storage **);
    U (*open_storage)(Storage *, const W *, Storage *, U, W **, U, Storage **);
    U (*copy)(Storage *, U, const void *, W **, Storage *), (*move)(Storage *, const W *, Storage *, const W *, U);
    U (*commit)(Storage *, U), (*revert)(Storage *), (*elements)(Storage *, U, void *, U, Enum **);
    U (*destroy)(Storage *, const W *), (*rename)(Storage *, const W *, const W *);
    U (*times)(Storage *, const W *, const Q *, const Q *, const Q *), (*set_class)(Storage *, const void *);
    U (*set_state)(Storage *, U, U), (*stat)(Storage *, Stat *, U);
} *v; };
struct Enum { const struct {
    void *query, *add; U (*release)(Enum *), (*next)(Enum *, U, Stat *, U *), (*skip)(Enum *, U), (*reset)(Enum *);
    U (*clone)(Enum *, Enum **);
} *v; };
struct Bytes { const struct { void *query, *add; U (*release)(Bytes *); } *v; };
#define API __declspec(dllimport)
API __declspec(noreturn) void ExitProcess(U);
API U StgCreateDocfile(const W *, U, U, Storage **);
API U StgOpenStorage(const W *, Storage *, U, W **, U, Storage **);
API U StgCreateStorageEx(const W *, U, U, U, const void *, void *, const void *, void **);
API U StgOpenStorageEx(const W *, U, U, U, void *, void *, const void *, void **);
API U StgCreateDocfileOnILockBytes(Bytes *, U, U, Storage **);
API U StgOpenStorageOnILockBytes(Bytes *, Storage *, U, W **, U, Storage **);
API U CreateILockBytesOnHGlobal(void *, int, Bytes **);
API U GetHGlobalFromILockBytes(Bytes *, void **);
API U WriteFmtUserTypeStg(Storage *, W, const W *);
API U ReadFmtUserTypeStg(Storage *, W *, W **);
API U SetConvertStg(Storage *, int);
API U GetConvertStg(Storage *);
API U WriteClassStg(Storage *, const void *);
API U ReadClassStg(Storage *, void *);
API void CoTaskMemFree(void *);
API size_t GlobalSize(void *);
API U GetFileAttributesW(const W *);
API int DeleteFileW(const W *);

enum { EX = 0x10, RW = 2, CREATE = 0x1000, TRANSACTED = 0x10000, DELETE = 0x4000000 };
static const W path[] = L"C:\\test64.stg", second[] = L"C:\\test64-2.stg";
static const U storage_id[4] = {0xb, 0, 0xc0, 0x46000000};
static U line;
#define OK(x) do { line = __LINE__; U hr_ = (x); if (hr_) ExitProcess(line); } while (0)
#define IS(x, code) do { line = __LINE__; if ((x) != (code)) ExitProcess(line); } while (0)

static int same(const W *a, const W *b) {
    while (*a && *a == *b) ++a, ++b;
    return *a == *b;
}
static uint8_t data[300000], back[300000];
static void put(Storage *s, const W *name, U n, U seed) {
    Stream *t = NULL;
    U done = 0;
    for (U i = 0; i < n; ++i) data[i] = (uint8_t)(seed + i * 7 + (i >> 8));
    OK(s->v->create(s, name, CREATE | RW | EX, 0, 0, &t));
    OK(t->v->write(t, data, n, &done));
    IS(done, n);
    t->v->release(t);
}
static void check(Storage *s, const W *name, U n, U seed) {
    Stream *t = NULL;
    U done = 0;
    OK(s->v->open(s, name, NULL, EX, 0, &t));
    OK(t->v->read(t, back, sizeof back, &done));
    IS(done, n);
    for (U i = 0; i < n; ++i) if (back[i] != (uint8_t)(seed + i * 7 + (i >> 8))) ExitProcess(3);
    IS(t->v->write(t, back, 1, &done), 0x80030005);
    t->v->release(t);
}
static U count(Storage *s) {
    Enum *e = NULL;
    Stat one;
    U n = 0, got;
    OK(s->v->elements(s, 0, NULL, 0, &e));
    while (!e->v->next(e, 1, &one, &got)) {
        ++n;
        CoTaskMemFree(one.name);
    }
    OK(e->v->reset(e));
    IS(e->v->skip(e, n + 1), 1);
    e->v->release(e);
    return n;
}
static void fill(Storage *s) {
    Storage *child = NULL, *deep = NULL;
    static const U id[4] = {1, 2, 3, 4};
    put(s, L"Klein", 100, 1);
    put(s, L"WordDocument", 300000, 2);
    put(s, L"Rand", 4096, 3);
    put(s, L"Leer", 0, 0);
    OK(s->v->create_storage(s, L"Objekte äöü", CREATE | RW | EX, 0, 0, &child));
    OK(WriteClassStg(child, id));
    OK(child->v->set_state(child, 5, 7));
    put(child, L"Klein", 4095, 9);
    OK(child->v->create_storage(child, L"Tief", RW | EX | TRANSACTED, 0, 0, &deep));
    put(deep, L"Verloren", 10, 1);
    OK(deep->v->revert(deep));
    put(deep, L"Bleibt", 10, 4);
    OK(deep->v->commit(deep, 0));
    put(deep, L"Danach", 10, 1);
    deep->v->release(deep);
    child->v->release(child);
}
static void verify(Storage *s) {
    Storage *child = NULL, *deep = NULL;
    U id[4] = {0};
    Stat stat;
    check(s, L"klein", 100, 1);
    check(s, L"WordDocument", 300000, 2);
    check(s, L"Rand", 4096, 3);
    check(s, L"Leer", 0, 0);
    IS(count(s), 5);
    OK(s->v->open_storage(s, L"OBJEKTE ÄÖÜ", NULL, EX, NULL, 0, &child));
    OK(ReadClassStg(child, id));
    IS(id[3], 4);
    OK(child->v->stat(child, &stat, 0));
    if (!same(stat.name, L"Objekte äöü") || stat.type != 1 || stat.state != 5 || !stat.modified) ExitProcess(4);
    CoTaskMemFree(stat.name);
    check(child, L"Klein", 4095, 9);
    OK(child->v->open_storage(child, L"Tief", NULL, EX, NULL, 0, &deep));
    check(deep, L"Bleibt", 10, 4);
    IS(count(deep), 1);
    deep->v->release(deep);
    child->v->release(child);
}
static void files(void) {
    Storage *s = NULL, *other = NULL;
    Stream *t = NULL;
    Stat stat;
    U done;
    // A new file, transacted: nothing is kept without Commit.
    OK(StgCreateDocfile(path, CREATE | RW | EX | TRANSACTED, 0, &s));
    IS(StgOpenStorage(path, NULL, RW | EX, NULL, 0, &other), 0x80030020);
    put(s, L"Weg", 5000, 1);
    s->v->release(s);
    OK(StgOpenStorage(path, NULL, RW | EX | TRANSACTED, NULL, 0, &s));
    IS(count(s), 0);
    fill(s);
    verify(s);
    OK(s->v->commit(s, 0));
    put(s, L"Klein", 7, 7); // Not committed.
    OK(s->v->destroy(s, L"WordDocument"));
    s->v->release(s);
    OK(StgOpenStorage(path, NULL, EX, NULL, 0, &s));
    verify(s);
    OK(s->v->stat(s, &stat, 0));
    if (!same(stat.name, path)) ExitProcess(5);
    CoTaskMemFree(stat.name);
    IS(s->v->create(s, L"Neu", CREATE | RW | EX, 0, 0, &t), 0x80030005);
    // Copy to a second file with large sectors, then change that directly.
    U options[4] = {1, 4096};
    OK(StgCreateStorageEx(second, CREATE | RW | EX, 5, 0, options, NULL, storage_id, (void **)&other));
    OK(s->v->copy(s, 0, NULL, NULL, other));
    verify(other);
    other->v->release(other);
    s->v->release(s);
    // A short look at a file that somebody holds for writing
    OK(StgOpenStorage(path, NULL, RW | 0x20 | TRANSACTED, NULL, 0, &s));
    IS(StgOpenStorage(path, NULL, 0x20, NULL, 0, &other), 0x80030020);
    OK(StgOpenStorage(path, NULL, 0x40000, NULL, 0, &other));
    verify(other);
    other->v->release(other);
    s->v->release(s);
    IS(StgOpenStorage(path, NULL, 0x40000 | RW, NULL, 0, &s), 0x800300ff);
    IS(StgCreateDocfile(second, RW | EX, 0, &s), 0x80030050);
    OK(StgOpenStorageEx(second, RW | EX, 0, 0, NULL, NULL, storage_id, (void **)&s));
    verify(s);
    IS(s->v->rename(s, L"Klein", L"Rand"), 0x80030005);
    OK(s->v->rename(s, L"Klein", L"Umbenannt"));
    OK(s->v->open(s, L"Umbenannt", NULL, RW | EX, 0, &t));
    IS(s->v->destroy(s, L"Umbenannt"), 0);
    IS(t->v->write(t, "x", 1, &done), 0x80030102); // STG_E_REVERTED
    t->v->release(t);
    OK(s->v->move(s, L"Rand", s, L"Verschoben", 0));
    check(s, L"Verschoben", 4096, 3);
    IS(s->v->open(s, L"Rand", NULL, EX, 0, &t), 0x80030002);
    s->v->release(s);
    OK(StgOpenStorage(second, NULL, EX, NULL, 0, &s));
    IS(count(s), 4);
    check(s, L"Verschoben", 4096, 3);
    s->v->release(s);
    if (!DeleteFileW(second)) ExitProcess(6);
    // A temporary file that goes with its last reference.
    OK(StgCreateDocfile(NULL, CREATE | RW | EX | TRANSACTED | DELETE, 0, &s));
    OK(s->v->stat(s, &stat, 0));
    fill(s);
    OK(s->v->commit(s, 0));
    verify(s);
    s->v->release(s);
    IS(GetFileAttributesW(stat.name), 0xffffffff);
    CoTaskMemFree(stat.name);
}
static void streams(Storage *s) {
    Stream *t = NULL, *u = NULL;
    Q at = 0;
    U done;
    Stat stat;
    OK(s->v->create(s, L"Strom", RW | EX, 0, 0, &t));
    IS(s->v->create(s, L"Strom", RW | EX, 0, 0, &u), 0x80030050);
    IS(s->v->open(s, L"Strom", NULL, RW | EX, 0, &u), 0x80030005);
    IS(s->v->create(s, L"Falsch", RW, 0, 0, &u), 0x800300ff);
    IS(s->v->create(s, L"a/b", RW | EX, 0, 0, &u), 0x800300fc);
    OK(t->v->seek(t, 5000, 0, &at));
    OK(t->v->write(t, "Ende", 4, &done));
    OK(t->v->clone(t, &u));
    OK(u->v->seek(u, -4, 1, &at));
    IS(at, 5000);
    OK(u->v->read(u, back, 100, &done));
    IS(done, 4);
    IS(back[3], 'e');
    OK(u->v->resize(u, 10));
    OK(t->v->stat(t, &stat, 1));
    if (stat.size != 10 || stat.type != 2 || stat.name || stat.mode != (RW | EX)) ExitProcess(7);
    IS(t->v->seek(t, -11, 2, NULL), 0x80030001);
    u->v->release(u);
    t->v->release(t);
}
static void memory(void) {
    Bytes *b = NULL;
    Storage *s = NULL;
    void *h = NULL;
    W format = 0, *name = NULL;
    OK(CreateILockBytesOnHGlobal(NULL, 1, &b));
    IS(StgOpenStorageOnILockBytes(b, NULL, RW | EX, NULL, 0, &s), 0x800300fb);
    OK(StgCreateDocfileOnILockBytes(b, CREATE | RW | EX, 0, &s));
    fill(s);
    streams(s);
    OK(WriteFmtUserTypeStg(s, 13, L"Übungsdokument"));
    OK(SetConvertStg(s, 1));
    OK(GetConvertStg(s));
    OK(SetConvertStg(s, 0));
    IS(GetConvertStg(s), 1);
    OK(s->v->commit(s, 0));
    s->v->release(s);
    OK(GetHGlobalFromILockBytes(b, &h));
    if (GlobalSize(h) < 300000) ExitProcess(8);
    OK(StgOpenStorageOnILockBytes(b, NULL, EX, NULL, 0, &s));
    check(s, L"WordDocument", 300000, 2);
    OK(ReadFmtUserTypeStg(s, &format, &name));
    if (format != 13 || !same(name, L"Übungsdokument")) ExitProcess(9);
    CoTaskMemFree(name);
    s->v->release(s);
    b->v->release(b);
}
void mainCRTStartup(void) {
    files();
    memory();
    ExitProcess(0);
}
